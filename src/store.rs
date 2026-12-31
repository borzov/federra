//! One active device at a time. Only the OS credential store receives the serialized session.
#[cfg(feature = "desktop")]
pub(crate) use accounts::erase_local_profiles;
#[cfg(all(feature = "desktop", test))]
pub(crate) use accounts::erase_profiles;
mod accounts;
mod deactivation;
pub use accounts::{AccountSummary, LocalAccount, saved_accounts, select_account};
pub use deactivation::DeletionChallenge;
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
use zeroize::Zeroizing;

pub(crate) fn generate_db_passphrase() -> Result<Zeroizing<String>, ChatError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| ChatError::Storage)?;
    let mut hex = Zeroizing::new(String::with_capacity(64));
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut *hex, "{b:02x}");
    }
    Ok(hex)
}

enum Credential<'a> {
    Password(&'a str),
    Register(&'a str, &'a str),
    Token(&'a str),
}

#[derive(Serialize, Deserialize)]
struct Saved {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    alias: String,
    homeserver: String,
    session: MatrixSession,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    oauth_client_id: Option<ClientId>,
    folder: Uuid,
    passphrase: Zeroizing<String>,
}

impl std::fmt::Debug for Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Saved")
            .field("homeserver", &self.homeserver)
            .field("folder", &self.folder)
            .field("passphrase", &"[REDACTED]")
            .finish()
    }
}

fn read(entry: &Entry) -> Result<Option<Saved>, ChatError> {
    match entry.get_password() {
        Ok(value) => {
            let value = Zeroizing::new(value);
            serde_json::from_str(&value)
                .map(Some)
                .map_err(|_| ChatError::Storage)
        }
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(ChatError::Storage),
    }
}

impl Saved {
    fn save(&self, entry: &Entry) -> Result<(), ChatError> {
        let value = Zeroizing::new(serde_json::to_string(self).map_err(|_| ChatError::Storage)?);
        entry.set_password(&value).map_err(|_| ChatError::Storage)
    }

    async fn restore(self, store: &Store) -> Result<Client, ChatError> {
        self.open_session(store, None).await
    }

    async fn open_session(
        mut self,
        store: &Store,
        credential: Option<Credential<'_>>,
    ) -> Result<Client, ChatError> {
        let path = store.root.join(self.folder.to_string());
        if store
            .bind_revocation_marker(self.folder)
            .try_exists()
            .map_err(|_| ChatError::Storage)?
        {
            return Err(ChatError::Revoked);
        }
        // Never silently generate replacement keys for an existing Matrix device.
        for file in ["matrix-sdk-crypto.sqlite3", "matrix-sdk-state.sqlite3"] {
            if !fs::metadata(path.join(file)).is_ok_and(|f| f.is_file() && f.len() > 0) {
                return Err(ChatError::Storage);
            }
        }
        private_dir(&path).map_err(|_| ChatError::Storage)?;
        let client = server::session_builder(&self.homeserver, store.danger)?
            .sqlite_store(path, Some(&self.passphrase))
            .build()
            .await
            .map_err(|_| ChatError::Storage)?;
        let records = private::Records {
            client: &client,
            store,
        };
        if records.read_flag(sync::REVOKED).await? {
            // Release SQLite handles before the locked device can be forgotten on Windows.
            let _ = client.pause().await;
            return Err(ChatError::Revoked);
        }
        let marker = store
            .bind_revocation_marker(self.folder)
            .with_file_name("reauth");
        let on_disk = marker.try_exists().map_err(|_| ChatError::Storage)?;
        if on_disk || records.read_flag(sync::REAUTH).await? {
            let Some(credential) = credential else {
                let _ = client.pause().await;
                return Err(ChatError::Reauthenticate);
            };
            // A normal SDK login would initialize crypto before checking the returned device.
            use matrix_sdk::ruma::api::client::{
                session::login::v3,
                uiaa::{MatrixUserIdentifier, UserIdentifier},
            };
            let meta = &self.session.meta;
            let info = match credential {
                Credential::Password(password) => v3::LoginInfo::Password(v3::Password::new(
                    UserIdentifier::Matrix(MatrixUserIdentifier::new(
                        meta.user_id.localpart().to_owned(),
                    )),
                    password.to_owned(),
                )),
                Credential::Token(token) => v3::LoginInfo::Token(v3::Token::new(token.to_owned())),
                Credential::Register(..) => return Err(ChatError::Existing),
            };
            let mut request = v3::Request::new(info);
            request.device_id = Some(meta.device_id.clone());
            request.refresh_token = true;
            let response = client.send(request).await.map_err(|_| ChatError::Login)?;
            if response.user_id != meta.user_id || response.device_id != meta.device_id {
                // Revoke only the unexpected login, without attaching it to this device's store.
                let other = server::session_builder(&self.homeserver, store.danger)?
                    .build()
                    .await
                    .map_err(|_| ChatError::Orphaned)?;
                other
                    .restore_session(MatrixSession::from(&response))
                    .await
                    .map_err(|_| ChatError::Orphaned)?;
                other.logout().await.map_err(|_| ChatError::Orphaned)?;
                return Err(ChatError::AccountMismatch);
            }
            self.session.tokens.access_token = response.access_token;
            self.session.tokens.refresh_token = response.refresh_token;
            store.save(&self)?;
            records.remove(sync::REAUTH).await?;
            if on_disk {
                fs::remove_file(marker).map_err(|_| ChatError::Storage)?;
            }
        } else if credential.is_some() {
            return Err(ChatError::Existing);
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
    pub(crate) danger: crate::security::DangerZoneSettings,
    root: PathBuf,
    pub(crate) entry: Arc<std::sync::Mutex<Entry>>,
    pub(crate) record_lock: Arc<tokio::sync::Mutex<()>>,
    pub(crate) cipher: Arc<tokio::sync::OnceCell<matrix_sdk_store_encryption::StoreCipher>>,
    retired: std::sync::OnceLock<Uuid>,
    pub(crate) revocation_marker: std::sync::OnceLock<PathBuf>,
    slot: Uuid,
    accounts: Arc<accounts::AccountManager>,
    _lock: File,
}

pub fn private_dir(path: &std::path::Path) -> std::io::Result<()> {
    fs::create_dir_all(path)?;
    if !path.symlink_metadata()?.is_dir() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        let system =
            PathBuf::from(std::env::var_os("SystemRoot").ok_or(std::io::ErrorKind::NotFound)?)
                .join("System32");
        let account = Command::new(system.join("whoami.exe"))
            .creation_flags(0x08000000)
            .args(["/user", "/fo", "csv", "/nh"])
            .output()?;
        let output = String::from_utf8_lossy(&account.stdout);
        let sid = output
            .trim()
            .rsplit(',')
            .next()
            .unwrap_or("")
            .trim_matches('"');
        if !account.status.success()
            || !sid.starts_with("S-1-")
            || !Command::new(system.join("icacls.exe"))
                .creation_flags(0x08000000)
                .arg(path)
                .args(["/inheritance:r", "/grant:r", &format!("*{sid}:(OI)(CI)F")])
                .output()?
                .status
                .success()
        {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

static CLEANUP_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn cleanup_pending() -> bool {
    CLEANUP_PENDING.load(std::sync::atomic::Ordering::Relaxed)
}

fn note_cleanup_error(result: std::io::Result<()>) {
    if result.is_err() {
        CLEANUP_PENDING.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

fn clean_profile(root: &std::path::Path, owned: impl Fn(Uuid) -> bool) -> std::io::Result<()> {
    let media = root.join("playback");
    if media.try_exists()? {
        private_dir(&media)?;
        for item in fs::read_dir(media)? {
            let item = item?;
            if item.file_name().to_string_lossy().starts_with("clip-")
                && item.file_type()?.is_file()
            {
                note_cleanup_error(fs::remove_file(item.path()));
            }
        }
    }
    for item in fs::read_dir(root)? {
        let item = item?;
        if !item.file_type()?.is_dir() {
            continue;
        }
        let name = item.file_name();
        let name = name.to_string_lossy();
        let retired = name
            .strip_prefix("retired-")
            .is_some_and(|id| Uuid::parse_str(id).is_ok());
        if retired {
            note_cleanup_error(fs::remove_dir_all(item.path()));
        } else if let Ok(folder) = Uuid::parse_str(&name)
            && item.path().join(".federra-retired").is_file()
            && !owned(folder)
        {
            note_cleanup_error(retire_profile(&item.path(), folder));
        }
    }
    Ok(())
}

impl Session {
    #[cfg(feature = "desktop")]
    pub fn playback_file(&self, suffix: &str) -> Result<tempfile::NamedTempFile, ChatError> {
        let dir = self.store.root.join("playback");
        private_dir(&dir).map_err(|_| ChatError::Storage)?;
        tempfile::Builder::new()
            .prefix("clip-")
            .suffix(suffix)
            .tempfile_in(dir)
            .map_err(|_| ChatError::Attachment)
    }
}

fn retire_profile(original: &std::path::Path, folder: Uuid) -> std::io::Result<()> {
    if !original.try_exists()? {
        return Ok(());
    }
    let retired = original.with_file_name(format!("retired-{folder}"));
    let rename = if retired.try_exists()? {
        Err(std::io::ErrorKind::AlreadyExists.into())
    } else {
        fs::rename(original, &retired)
    };
    if let Err(error) = rename {
        // Recursive deletion could remove the retry marker before hitting a locked file.
        File::create_new(original.join(".federra-retired"))?;
        return Err(error);
    }
    fs::remove_dir_all(retired)
}

impl Drop for Store {
    fn drop(&mut self) {
        if let Some(folder) = self.retired.get() {
            // The token and passphrase are already gone. Only this device directory is ours.
            let original = self.root.join(folder.to_string());
            note_cleanup_error(retire_profile(&original, *folder));
        }
    }
}

pub(crate) fn record_password_from(
    entry: &Arc<std::sync::Mutex<Entry>>,
) -> Result<Zeroizing<String>, ChatError> {
    let saved = {
        let guard = entry.lock().map_err(|_| ChatError::Storage)?;
        read(&guard)?
    };
    #[cfg(test)]
    if saved.is_none() {
        return Ok(Zeroizing::new("synthetic-session-only".into()));
    }
    Ok(saved.ok_or(ChatError::Storage)?.passphrase)
}

impl Store {
    pub(crate) fn record_password(&self) -> Result<Zeroizing<String>, ChatError> {
        record_password_from(&self.entry)
    }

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

    #[cfg(any(
        test,
        all(target_os = "macos", feature = "desktop-tests", debug_assertions)
    ))]
    pub(crate) fn lock(root: PathBuf, entry: Entry) -> Result<Self, ChatError> {
        Self::lock_with(root, || Ok((Uuid::nil(), entry)))
    }

    fn lock_with(
        root: PathBuf,
        current: impl FnOnce() -> Result<(Uuid, Entry), ChatError>,
    ) -> Result<Self, ChatError> {
        private_dir(&root).map_err(|_| ChatError::Storage)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("device.lock"))
            .map_err(|_| ChatError::Storage)?;
        lock.try_lock().map_err(|_| ChatError::InUse)?;
        clean_profile(&root, |id| accounts::owns_folder(id).unwrap_or(true))
            .map_err(|_| ChatError::Storage)?;
        let (slot, entry) = current()?;
        Ok(Self {
            // Keep the policy snapshot with the client, including background accounts.
            danger: crate::security::load_danger_zone_from(
                &root.join(crate::security::CONFIG_FILE),
            ),
            root,
            entry: Arc::new(std::sync::Mutex::new(entry)),
            record_lock: Default::default(),
            cipher: Default::default(),
            retired: Default::default(),
            revocation_marker: Default::default(),
            slot,
            accounts: Default::default(),
            _lock: lock,
        })
    }

    fn bind_revocation_marker(&self, folder: Uuid) -> &std::path::Path {
        self.revocation_marker
            .get_or_init(|| self.root.join(folder.to_string()).join("revoked"))
    }

    pub(crate) fn forget(&self) -> Result<(), ChatError> {
        self.forget_profile(None)
    }

    fn forget_profile(&self, expected: Option<Uuid>) -> Result<(), ChatError> {
        let entry = self.entry.lock().map_err(|_| ChatError::Storage)?;
        let saved = read(&entry).ok().flatten();
        if expected.is_some() && saved.as_ref().map(|s| s.folder) != expected {
            return Err(ChatError::Storage);
        }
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
        if let Some(saved) = self.saved()? {
            if saved.session.meta.user_id != target.user
                || saved.homeserver != target.server()
                || saved.oauth_client_id.is_some()
                || matches!(credential, Credential::Register(..))
            {
                return Err(ChatError::Existing);
            }
            return saved.open_session(self, Some(credential)).await;
        }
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
        private_dir(&path).map_err(|_| ChatError::Storage)?;
        let passphrase = generate_db_passphrase()?;
        let client = server::session_builder(&target.server(), self.danger)?
            .sqlite_store(path, Some(passphrase.as_str()))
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
    passphrase: Zeroizing<String>,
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
            alias: String::new(),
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
        store.bind_revocation_marker(self.folder);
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
        Some(Profile::Locked(device)) => Err(if device.reauth {
            ChatError::Reauthenticate
        } else {
            ChatError::Revoked
        }),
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
    reauth: bool,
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
    let runtime = shared_runtime()?;
    #[cfg(any(feature = "desktop", test))]
    let label = format!(
        "{} · {}",
        saved.session.meta.user_id, saved.session.meta.device_id
    );
    let client = match runtime.block_on(saved.restore(&store)) {
        #[cfg(any(feature = "desktop", test))]
        Err(reason @ (ChatError::Revoked | ChatError::Reauthenticate)) => {
            return Ok(Some(Profile::Locked(Arc::new(LockedDevice {
                reauth: matches!(reason, ChatError::Reauthenticate),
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

/// Keep the locked device separate when starting a new sign-in.
#[uniffi::export]
pub fn park_revoked_account() -> Result<(), ChatError> {
    let store = Store::open()?;
    let saved = store.saved()?.ok_or(ChatError::Storage)?;
    match shared_runtime()?.block_on(saved.restore(&store)) {
        Err(ChatError::Revoked) => store.handle_expired(&accounts::index()?, false).map(|_| ()),
        _ => Err(ChatError::Existing),
    }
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
        let runtime = shared_runtime().unwrap();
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
            alias: String::new(),
            session: client.matrix_auth().session().unwrap(),
            oauth_client_id: None,
            homeserver: server.uri(),
            folder: Uuid::new_v4(),
            passphrase: generate_db_passphrase().unwrap(),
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
    fn security_changes_apply_only_to_new_clients() {
        use crate::security::{DangerOption, update_danger_zone_at};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("security.json");
        let open = || {
            let entry =
                Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
            Store::lock(dir.path().into(), entry).unwrap()
        };
        let strict = open();
        let relaxed =
            update_danger_zone_at(&path, DangerOption::AllowUnverifiedDevices, true).unwrap();
        assert!(!strict.danger.allow_unverified_devices);
        drop(strict);
        let active = open();
        assert_eq!(active.danger, relaxed);
        update_danger_zone_at(&path, DangerOption::AllowUnverifiedDevices, false).unwrap();
        assert!(active.danger.allow_unverified_devices);
        drop(active);
        assert!(!open().danger.allow_unverified_devices);
    }

    #[test]
    fn restart_reuses_device_and_rooms() {
        let runtime = shared_runtime().unwrap();
        let (dir, folder, store) = runtime.block_on(async {
            let server = MatrixMockServer::new().await;
            server.mock_versions().ok().mount().await;
            server.mock_login().ok().expect(1).mount().await;
            let dir = tempfile::tempdir().unwrap();
            let folder = Uuid::new_v4();
            let passphrase = generate_db_passphrase().unwrap();
            let entry =
                Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
            let client = backup::client_builder()
                .homeserver_url(server.uri())
                .sqlite_store(
                    dir.path().join(folder.to_string()),
                    Some(passphrase.as_str()),
                )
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
                alias: String::new(),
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
            client.pause().await.unwrap();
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
            let records = private::Records {
                client: &reopened,
                store: &store,
            };
            // Legacy plaintext REVOKED flag migrates seamlessly into encrypted Records.
            reopened
                .state_store()
                .set_custom_value(sync::REVOKED, vec![1])
                .await
                .unwrap();
            assert!(records.read_flag(sync::REVOKED).await.unwrap());
            let raw_revoked = reopened
                .state_store()
                .get_custom_value(sync::REVOKED)
                .await
                .unwrap()
                .unwrap();
            assert!(raw_revoked.starts_with(b"FDR1:"));
            records.write_flag(sync::REVOKED).await.unwrap();
            assert!(records.read_flag(sync::REVOKED).await.unwrap());
            let marker = b"synthetic-private-record-018";
            records.write(b"synthetic", marker).await.unwrap();
            assert_eq!(records.read(b"synthetic").await.unwrap().unwrap(), marker);
            // Wait for SQLite to release byte-range locks before reading files on Windows.
            reopened.pause().await.unwrap();
            drop(reopened);
            for item in fs::read_dir(dir.path().join(folder.to_string())).unwrap() {
                let item = item.unwrap();
                if item.file_type().unwrap().is_file() {
                    let Some(bytes) = crate::tests::read_profile_file(&item.path()) else {
                        continue;
                    };
                    for sample in [
                        marker.as_slice(),
                        "Офлайн".as_bytes(),
                        "Черновик".as_bytes(),
                    ] {
                        assert!(
                            !bytes.windows(sample.len()).any(|s| s == sample),
                            "plaintext fixture in profile"
                        );
                    }
                }
            }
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
        assert_profile_removed(dir.path(), folder);
    }
}

#[cfg(test)]
fn assert_profile_removed(root: &std::path::Path, folder: Uuid) {
    let original = root.join(folder.to_string());
    let retired = root.join(format!("retired-{folder}"));
    // SQLite can release its last Windows handle after pause. Only retry marked profiles.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while cfg!(windows)
        && (original.join(".federra-retired").is_file() || retired.is_dir())
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(20));
        clean_profile(root, |id| id != folder).unwrap();
    }
    assert!(!original.try_exists().unwrap() && !retired.try_exists().unwrap());
}

#[test]
fn blocked_retirement_keeps_its_marker_until_cleanup_can_finish() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let folder = Uuid::new_v4();
    let original = root.join(folder.to_string());
    let retired = root.join(format!("retired-{folder}"));
    fs::create_dir(&original).unwrap();
    fs::write(original.join("matrix-sdk-state.sqlite3"), b"fixture").unwrap();
    fs::write(&retired, b"obstruction").unwrap();
    assert!(retire_profile(&original, folder).is_err());
    assert_eq!(fs::read(&retired).unwrap(), b"obstruction");
    assert!(original.join(".federra-retired").is_file());
    fs::remove_file(&retired).unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let locked = File::options()
            .read(true)
            .share_mode(0)
            .open(original.join("matrix-sdk-state.sqlite3"))
            .unwrap();
        assert!(retire_profile(&original, folder).is_err());
        assert!(retired.is_dir() || original.join(".federra-retired").is_file());
        drop(locked);
    }
    clean_profile(root, |_| false).unwrap();
    assert!(!original.exists() && !retired.exists());
}

#[test]
fn cleanup_only_owned_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let own = root.join(format!("retired-{}", Uuid::new_v4()));
    fs::create_dir(&own).unwrap();
    fs::create_dir(root.join("retired-other")).unwrap();
    let other = root.join(Uuid::new_v4().to_string());
    fs::create_dir(&other).unwrap();
    let stalled = root.join(Uuid::new_v4().to_string());
    fs::create_dir(&stalled).unwrap();
    fs::write(stalled.join(".federra-retired"), b"").unwrap();
    let media = root.join("playback");
    fs::create_dir(&media).unwrap();
    fs::write(media.join("clip-opaque.mp4"), b"private-marker-183").unwrap();
    fs::write(media.join("unrelated"), b"keep").unwrap();
    fs::write(other.join(".federra-retired"), b"").unwrap();
    clean_profile(root, |id| root.join(id.to_string()) == other).unwrap();
    assert!(!stalled.exists());
    assert!(!own.exists() && other.exists() && root.join("retired-other").exists());
    assert!(media.join("unrelated").exists() && !media.join("clip-opaque.mp4").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&media).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}

#[test]
fn db_passphrase_uses_256_bit_csprng_and_saved_debug_redacts_secrets() {
    let a = generate_db_passphrase().unwrap();
    let b = generate_db_passphrase().unwrap();
    assert_eq!(a.len(), 64);
    assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(a.as_str(), b.as_str());
    let saved = Saved {
        alias: String::new(),
        homeserver: "https://matrix.example.org".into(),
        session: MatrixSession {
            meta: matrix_sdk::SessionMeta {
                user_id: UserId::parse("@alice:example.org").unwrap(),
                device_id: "DEVICEID".into(),
            },
            tokens: matrix_sdk::SessionTokens {
                access_token: "syt_super_secret_token".into(),
                refresh_token: Some("syr_super_secret_refresh".into()),
            },
        },
        oauth_client_id: None,
        folder: Uuid::new_v4(),
        passphrase: a.clone(),
    };
    let debug = format!("{saved:?}");
    assert!(!debug.contains(a.as_str()));
    assert!(!debug.contains("syt_super_secret_token"));
    assert!(!debug.contains("syr_super_secret_refresh"));
    assert!(debug.contains("[REDACTED]"));
}
