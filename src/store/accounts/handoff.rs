//! Exercise the real slot index and SQLite clients without touching the OS keychain.
use super::*;
use keyring::{credential::CredentialApi, mock::MockCredential};
use std::cell::OnceCell;

thread_local! {
    static KEYCHAIN:OnceCell<std::cell::RefCell<std::collections::HashMap<String,Arc<MockCredential>>>>=const {OnceCell::new()};
}

struct Shared(Arc<MockCredential>);
impl CredentialApi for Shared {
    fn get_secret(&self) -> keyring::Result<Vec<u8>> {
        self.0.get_secret()
    }
    fn set_secret(&self, value: &[u8]) -> keyring::Result<()> {
        self.0.set_secret(value)
    }
    fn delete_credential(&self) -> keyring::Result<()> {
        self.0.delete_credential()
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

pub(super) fn mock(name: &str) -> Option<Entry> {
    KEYCHAIN.with(|cell| {
        let record = cell
            .get()?
            .borrow_mut()
            .entry(name.into())
            .or_default()
            .clone();
        Some(Entry::new_with_credential(Box::new(Shared(record))))
    })
}

#[test]
#[ignore = "requires isolated Synapse users"]
fn shared_room() {
    KEYCHAIN.with(|cell| assert!(cell.set(Default::default()).is_ok()));
    let temp = tempfile::tempdir().unwrap();
    let open = || Store::lock_with(temp.path().into(), current).unwrap();
    let runtime = shared_runtime().unwrap();
    let port = std::env::var("ELEMENT_TEST_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let login = |user: &str| {
        let store = open();
        let folder = Uuid::new_v4();
        let passphrase = generate_db_passphrase().unwrap();
        let homeserver = format!("http://127.0.0.1:{port}");
        let client = runtime.block_on(async {
            let client = server::session_builder(&homeserver, store.danger)
                .unwrap()
                .sqlite_store(
                    temp.path().join(folder.to_string()),
                    Some(passphrase.as_str()),
                )
                .build()
                .await
                .unwrap();
            client
                .matrix_auth()
                .login_username(user, &std::env::var("ELEMENT_TEST_PASSWORD").unwrap())
                .send()
                .await
                .unwrap();
            client
        });
        store
            .save(&Saved {
                session: client.matrix_auth().session().unwrap(),
                homeserver,
                folder,
                alias: String::new(),
                passphrase,
                oauth_client_id: None,
            })
            .unwrap();
        store.bind_revocation_marker(folder);
        Arc::new(Session {
            store,
            client,
            runtime: runtime.clone(),
            drafts: Default::default(),
            feed: Default::default(),
        })
    };
    let sync = |s: &Session| {
        runtime
            .block_on(s.client.sync_once(Default::default()))
            .unwrap();
    };
    let a = login("mira");
    sync(&a);
    a.set_delivery(Delivery::Off).unwrap();
    let a_id = a.account_slot();
    a.pause_account().unwrap();
    drop(a);
    let b = login("iris");
    sync(&b);
    let b_id = b.account_slot();
    b.set_delivery(Delivery::Off).unwrap();
    assert!(b.store.notice_profiles().unwrap().is_empty());
    let a = b.open_account(a_id.clone()).unwrap();
    assert!(Arc::ptr_eq(&a, &b.open_account(a_id.clone()).unwrap()));
    b.rename_account(a_id.clone(), "Home".into()).unwrap();
    b.reorder_accounts(b_id.clone(), a_id.clone()).unwrap();
    let room = b
        .start_chat("@mira:localhost".into(), Some("shared".into()))
        .unwrap();
    sync(&b);
    sync(&a);
    a.respond_to_invite(room.clone(), true).unwrap();
    sync(&a);
    sync(&b);
    for (s, text) in [(&b, "iris"), (&a, "mira")] {
        assert!(
            s.cached_chats()
                .unwrap()
                .iter()
                .any(|r| r.id == room && r.encrypted && !r.invited)
        );
        s.save_draft(room.clone(), text.into(), None).unwrap();
    }
    let marker = a.store.revocation_marker.get().unwrap();
    fs::write(marker, b"revoked").unwrap();
    assert!(matches!(
        a.activate_account(b.clone()),
        Err(ChatError::Revoked)
    ));
    assert_eq!(current().unwrap().0.to_string(), b_id);
    fs::remove_file(marker).unwrap();
    let old = b.sync_feed();
    a.activate_account(b.clone()).unwrap();
    assert_eq!(a.saved_drafts().unwrap()[0].text, "mira");
    assert!(b.open_account(a_id.clone()).is_err());
    let back = a.open_account(b_id.clone()).unwrap();
    assert!(Arc::ptr_eq(&b, &back));
    back.activate_account(a.clone()).unwrap();
    assert!(!Arc::ptr_eq(&old, &b.sync_feed()));
    assert_eq!(back.saved_drafts().unwrap()[0].text, "iris");
    drop((old, back, b, a));
    let b = restore_device(open()).unwrap().unwrap();
    let rows = b.account_profiles().unwrap();
    assert_eq!(rows[0].name, "Home");
    assert_eq!(b.account_slot(), b_id);
    assert_eq!(b.saved_drafts().unwrap()[0].text, "iris");
    b.logout_parked(a_id).unwrap();
    assert_eq!(b.account_profiles().unwrap().len(), 1);
    assert_eq!(b.account_slot(), b_id);
}
