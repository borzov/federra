//! One active device at a time. Only the OS credential store receives the serialized session.
mod accounts;
pub use accounts::{LocalAccount, saved_accounts, select_account};
mod refresh;
mod registration;
mod server;
#[cfg(feature = "desktop")]
pub use server::DesktopSso;
pub use server::SsoLogin;

use super::*;
use keyring::Entry;
use matrix_sdk::authentication::{
    matrix::MatrixSession,
    oauth::{ClientId, OAuthSession, UserSession},
};
use serde::{Deserialize, Serialize};
pub use server::{LoginTarget, discover_login};
use std::fs::{self, File};
use std::path::PathBuf;
use uuid::Uuid;

enum Credential<'a> {
    Password(&'a str),
    Register(&'a str, &'a str),
    Token(&'a str),
}

#[derive(Serialize, Deserialize)]
struct Saved {
    homeserver: String,
    session: MatrixSession,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    oauth_client_id: Option<ClientId>,
    folder: Uuid,
    passphrase: String,
}

fn read(entry: &Entry) -> Result<Option<Saved>, ChatError> {
    match entry.get_password() {
        Ok(value) => serde_json::from_str(&value)
            .map(Some)
            .map_err(|_| ChatError::Storage),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(ChatError::Storage),
    }
}

impl Saved {
    fn save(&self, entry: &Entry) -> Result<(), ChatError> {
        let value = serde_json::to_string(self).map_err(|_| ChatError::Storage)?;
        entry.set_password(&value).map_err(|_| ChatError::Storage)
    }

    async fn restore(self, store: &Store) -> Result<Client, ChatError> {
        let path = store.root.join(self.folder.to_string());
        // Never silently generate replacement keys for an existing Matrix device.
        for file in ["matrix-sdk-crypto.sqlite3", "matrix-sdk-state.sqlite3"] {
            if !fs::metadata(path.join(file)).is_ok_and(|f| f.is_file() && f.len() > 0) {
                return Err(ChatError::Storage);
            }
        }
        let client = server::session_builder(&self.homeserver)?
            .sqlite_store(path, Some(&self.passphrase))
            .build()
            .await
            .map_err(|_| ChatError::Storage)?;
        if client
            .state_store()
            .get_custom_value(sync::REVOKED)
            .await
            .map_err(|_| ChatError::Storage)?
            .is_some()
        {
            return Err(ChatError::Revoked);
        }
        store.track_tokens(&client, self.folder)?;
        let session = match self.oauth_client_id {
            Some(client_id) => matrix_sdk::AuthSession::from(OAuthSession {
                client_id,
                user: UserSession {
                    meta: self.session.meta,
                    tokens: self.session.tokens,
                },
            }),
            None => self.session.into(),
        };
        client
            .restore_session(session)
            .await
            .map_err(|_| ChatError::Storage)?;
        Ok(client)
    }
}

/// Keep the exclusive lock until both client and runtime have shut down.
pub(crate) struct Store {
    root: PathBuf,
    entry: Arc<std::sync::Mutex<Entry>>,
    retired: std::sync::OnceLock<Uuid>,
    slot: Uuid,
    _lock: File,
}

impl Drop for Store {
    fn drop(&mut self) {
        if let Some(folder) = self.retired.get() {
            // The token and passphrase are already gone. Only this device directory is ours.
            let _ = fs::remove_dir_all(self.root.join(folder.to_string()));
        }
    }
}

impl Store {
    fn open() -> Result<Self, ChatError> {
        if !cfg!(any(
            target_os = "ios",
            target_os = "macos",
            target_os = "windows"
        )) {
            return Err(ChatError::Storage);
        }
        let root = dirs::data_local_dir()
            .ok_or(ChatError::Storage)?
            .join("ElementNative");
        Self::lock_with(root, accounts::current)
    }

    #[cfg(test)]
    pub(crate) fn lock(root: PathBuf, entry: Entry) -> Result<Self, ChatError> {
        Self::lock_with(root, || Ok((Uuid::nil(), entry)))
    }

    fn lock_with(
        root: PathBuf,
        current: impl FnOnce() -> Result<(Uuid, Entry), ChatError>,
    ) -> Result<Self, ChatError> {
        fs::create_dir_all(&root).map_err(|_| ChatError::Storage)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("device.lock"))
            .map_err(|_| ChatError::Storage)?;
        lock.try_lock().map_err(|_| ChatError::InUse)?;
        let (slot, entry) = current()?;
        Ok(Self {
            root,
            entry: Arc::new(std::sync::Mutex::new(entry)),
            retired: Default::default(),
            slot,
            _lock: lock,
        })
    }

    pub(crate) fn forget(&self) -> Result<(), ChatError> {
        let entry = self.entry.lock().map_err(|_| ChatError::Storage)?;
        let saved = read(&entry).ok().flatten();
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {
                if let Some(saved) = saved {
                    let _ = self.retired.set(saved.folder);
                }
                Ok(())
            }
            Err(_) => Err(ChatError::Storage),
        }
    }

    async fn sign_in(
        &self,
        target: &LoginTarget,
        credential: Credential<'_>,
    ) -> Result<Client, ChatError> {
        let pending = self.prepare(target).await?;
        credential.login(&pending.client, target).await?;
        pending.finish(self, target).await
    }

    async fn prepare(&self, target: &LoginTarget) -> Result<PendingDevice, ChatError> {
        if self.saved()?.is_some() {
            return Err(ChatError::Existing);
        }
        let folder = Uuid::new_v4();
        let path = self.root.join(folder.to_string());
        fs::create_dir(&path).map_err(|_| ChatError::Storage)?;
        let cleanup = UnclaimedFolder(Some(path.clone()));
        let passphrase = Uuid::new_v4().to_string();
        let client = server::session_builder(&target.server())?
            .sqlite_store(path, Some(&passphrase))
            .build()
            .await
            .map_err(|_| ChatError::Network)?;
        self.track_tokens(&client, folder)?;
        Ok(PendingDevice {
            client,
            folder,
            passphrase,
            cleanup,
        })
    }
}

// Cancellation can drop a browser login before the session reaches the keychain.
struct UnclaimedFolder(Option<PathBuf>);
impl Drop for UnclaimedFolder {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

struct PendingDevice {
    client: Client,
    folder: Uuid,
    passphrase: String,
    cleanup: UnclaimedFolder,
}

impl PendingDevice {
    async fn finish(mut self, store: &Store, target: &LoginTarget) -> Result<Client, ChatError> {
        let client = self.client;
        if client.user_id() != Some(target.user.as_ref()) {
            client.logout().await.map_err(|_| ChatError::Orphaned)?;
            return Err(ChatError::AccountMismatch);
        }
        let (session, oauth_client_id) = match client.session().ok_or(ChatError::Login)? {
            matrix_sdk::AuthSession::Matrix(session) => (session, None),
            matrix_sdk::AuthSession::OAuth(session) => (
                MatrixSession {
                    meta: session.user.meta,
                    tokens: session.user.tokens,
                },
                Some(session.client_id),
            ),
            _ => return Err(ChatError::Login),
        };
        let saved = Saved {
            homeserver: client.homeserver().to_string(),
            session,
            oauth_client_id,
            folder: self.folder,
            passphrase: self.passphrase,
        };
        if let Err(error) = store.save(&saved) {
            client.logout().await.map_err(|_| ChatError::Orphaned)?;
            return Err(error);
        }
        self.cleanup.0 = None;
        Ok(client)
    }
}

/// Discover the homeserver and persist a new device without retaining the password.
///
/// ```
/// assert!(element_native::login("alice".into(), String::new()).is_err());
/// ```
#[uniffi::export]
pub fn login(account: String, password: String) -> Result<Arc<Session>, ChatError> {
    if password.is_empty() {
        return Err(ChatError::Credentials);
    }
    discover_login(account, String::new())?.sign_in(password)
}

/// Resume the same Matrix device, including its SDK encryption store.
#[uniffi::export]
pub fn resume_session() -> Result<Option<Arc<Session>>, ChatError> {
    restore_device(Store::open()?)
}

fn restore_device(store: Store) -> Result<Option<Arc<Session>>, ChatError> {
    match load_profile(store)? {
        Some(Profile::Active(session)) => Ok(Some(session)),
        #[cfg(any(feature = "desktop", test))]
        Some(Profile::Locked(_)) => Err(ChatError::Revoked),
        None => Ok(None),
    }
}

pub enum Profile {
    Active(Arc<Session>),
    #[cfg(any(feature = "desktop", test))]
    Locked(Arc<LockedDevice>),
}

// Keep the process lock through the user's decision, including after a restart.
#[cfg(any(feature = "desktop", test))]
pub struct LockedDevice {
    store: Store,
    pub label: String,
}

#[cfg(feature = "desktop")]
pub fn desktop_profile() -> Result<Option<Profile>, ChatError> {
    load_profile(Store::open()?)
}

fn load_profile(store: Store) -> Result<Option<Profile>, ChatError> {
    let Some(saved) = store.saved()? else {
        return Ok(None);
    };
    let runtime = Runtime::new().map_err(|_| ChatError::Network)?;
    #[cfg(any(feature = "desktop", test))]
    let label = format!(
        "{} · {}",
        saved.session.meta.user_id, saved.session.meta.device_id
    );
    let client = match runtime.block_on(saved.restore(&store)) {
        #[cfg(any(feature = "desktop", test))]
        Err(ChatError::Revoked) => {
            return Ok(Some(Profile::Locked(Arc::new(LockedDevice {
                store,
                label,
            }))));
        }
        result => result?,
    };
    Ok(Some(Profile::Active(Arc::new(Session {
        drafts: Default::default(),
        feed: Default::default(),
        client,
        runtime,
        store,
    }))))
}

/// Local-only escape hatch for a missing store. Requires confirmation in the UI.
#[uniffi::export]
pub fn forget_local_device() -> Result<(), ChatError> {
    Store::open()?.forget()
}
#[cfg(test)]
mod tests {
    use super::*;
    use matrix_sdk::test_utils::mocks::MatrixMockServer;

    #[test]
    fn unreadable_credentials_cannot_be_overwritten_as_a_new_login() {
        let entry = Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        assert!(read(&entry).unwrap().is_none());
        entry.set_password("incomplete").unwrap();
        assert!(read(&entry).is_err());
    }

    #[test]
    fn failed_logout_keeps_the_device_until_server_confirms() {
        let runtime = Runtime::new().unwrap();
        let (server, client) = runtime.block_on(async {
            let server = MatrixMockServer::new().await;
            let client = server.client_builder().build().await;
            server
                .mock_logout()
                .respond_with_code_and_json(
                    403,
                    serde_json::json!({"errcode":"M_FORBIDDEN","error":"denied"}),
                )
                .expect(1)
                .mount()
                .await;
            (server, client)
        });
        let dir = tempfile::tempdir().unwrap();
        let entry = Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        Saved {
            session: client.matrix_auth().session().unwrap(),
            oauth_client_id: None,
            homeserver: server.uri(),
            folder: Uuid::new_v4(),
            passphrase: Uuid::new_v4().to_string(),
        }
        .save(&entry)
        .unwrap();
        let store = Store::lock(dir.path().into(), entry).unwrap();
        let session = Session {
            drafts: Default::default(),
            feed: Default::default(),
            runtime,
            client,
            store,
        };
        assert!(session.logout().is_err());
        assert!(session.client.send_queue().is_enabled());
        assert!(session.store.saved().unwrap().is_some());
        session.runtime.block_on(async {
            server.verify_and_reset().await;
            server.mock_logout().ok().expect(1).mount().await;
        });
        let feed = session.sync_feed();
        session.logout().unwrap();
        assert!(!session.client.send_queue().is_enabled());
        session.runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(2), async {
                while feed.next().await.is_some() {}
            })
            .await
            .expect("logout must terminate the sync feed");
        });
        assert!(session.store.saved().unwrap().is_none());
    }

    #[test]
    fn restart_reuses_device_and_rooms() {
        let runtime = Runtime::new().unwrap();
        let (dir, folder, store) = runtime.block_on(async {
            let server = MatrixMockServer::new().await;
            server.mock_versions().ok().mount().await;
            server.mock_login().ok().expect(1).mount().await;
            let dir = tempfile::tempdir().unwrap();
            let folder = Uuid::new_v4();
            let passphrase = Uuid::new_v4().to_string();
            let entry =
                Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
            let client = backup::client_builder()
                .homeserver_url(server.uri())
                .sqlite_store(dir.path().join(folder.to_string()), Some(&passphrase))
                .build()
                .await
                .unwrap();
            client
                .matrix_auth()
                .login_username("alice", "fixture")
                .send()
                .await
                .unwrap();
            let id = server
                .sync_default_joined_room(&client)
                .await
                .room_id()
                .to_owned();
            server
                .mock_sync()
                .ok_json(serde_json::json!({
                    "next_batch":"history","rooms":{"join":{(id.as_str()):{
                        "timeline":{"events":[{"event_id":"$stored","sender":"@bob:localhost",
                        "origin_server_ts":123,"type":"m.room.message",
                        "content":{"body":"Офлайн","msgtype":"m.text"}}]}
                    }}}
                }))
                .expect(1)
                .mount()
                .await;
            client
                .sync_once(SyncSettings::new().timeout(Duration::ZERO))
                .await
                .unwrap();
            let session = client.matrix_auth().session().unwrap();
            let saved = Saved {
                session,
                oauth_client_id: None,
                folder,
                passphrase,
                homeserver: server.uri(),
            };
            // Keep the previous credential schema independent of the current serializer.
            let previous = serde_json::json!({
                "session": saved.session,
                "folder": saved.folder,
                "passphrase": saved.passphrase,
                "homeserver": saved.homeserver,
            });
            entry.set_password(&previous.to_string()).unwrap();
            let draft = matrix_sdk::ComposerDraft {
                plain_text: "Черновик".into(),
                html_text: None,
                draft_type: matrix_sdk::ComposerDraftType::NewMessage,
                attachments: vec![],
            };
            client
                .get_room(&id)
                .unwrap()
                .save_composer_draft(draft, None)
                .await
                .unwrap();
            drop(client);
            drop(server);
            let restored = read(&entry).unwrap().expect("missing saved device");
            assert!(restored.session == saved.session);
            assert_eq!(restored.folder, folder);
            let store = Store::lock(dir.path().into(), entry).unwrap();
            let reopened = restored.restore(&store).await.unwrap();
            assert!(reopened.matrix_auth().session().as_ref() == Some(&saved.session));
            let room = reopened.get_room(&id).unwrap();
            let draft = room.load_composer_draft(None).await.unwrap().unwrap();
            assert_eq!(draft.plain_text, "Черновик");
            drop(room);
            let history = timeline::read(
                &reopened,
                id.as_str(),
                timeline::PAGE,
                false,
                None,
                &mut Default::default(),
            )
            .await
            .unwrap();
            assert_eq!(history.posts.last().unwrap().body, "Офлайн");
            reopened
                .state_store()
                .set_custom_value(sync::REVOKED, vec![1])
                .await
                .unwrap();
            drop(reopened);
            assert!(matches!(
                saved.restore(&store).await,
                Err(ChatError::Revoked)
            ));
            assert!(matches!(
                Store::lock(
                    dir.path().into(),
                    Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()))
                ),
                Err(ChatError::InUse)
            ));
            (dir, folder, store)
        });
        // Match Session drop order so Windows releases SQLite handles before cleanup.
        drop(runtime);
        let Some(Profile::Locked(device)) = load_profile(store).unwrap() else {
            panic!("revoked profile must stay locked")
        };
        assert!(!device.label.is_empty());
        assert_eq!(device.store.saved().unwrap().unwrap().folder, folder);
        #[cfg(feature = "desktop")]
        {
            let index =
                Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
            let saved = device.store.handle_expired(&index, false).unwrap();
            assert_eq!(saved.slot, Uuid::nil().to_string());
            assert_eq!(device.store.saved().unwrap().unwrap().folder, folder);
            assert!(dir.path().join(folder.to_string()).exists());
            assert!(matches!(
                device.store.handle_expired(&index, true),
                Err(ChatError::Existing)
            ));
            index.delete_credential().unwrap();
            device.store.handle_expired(&index, true).unwrap();
        }
        #[cfg(not(feature = "desktop"))]
        device.store.forget().unwrap();
        assert!(device.store.saved().unwrap().is_none());
        drop(device);
        assert!(!dir.path().join(folder.to_string()).exists());
    }
}
