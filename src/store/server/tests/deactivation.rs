use super::*;
use matrix_sdk::test_utils::wiremock::matchers::body_json;
use serde_json::json;

fn fixture(dir: &tempfile::TempDir) -> (MatrixMockServer, Arc<Session>) {
    let runtime = shared_runtime().unwrap();
    let store = store(dir);
    let (server, client) = runtime.block_on(async {
        let server = MatrixMockServer::new().await;
        server.mock_get_login_types().ok().mount().await;
        server.mock_login().ok().mount().await;
        let target = target(&server, "@example:localhost").await;
        let client = store
            .sign_in(&target, Credential::Password("fixture"))
            .await
            .unwrap();
        (server, client)
    });
    (
        server,
        Arc::new(Session {
            drafts: Default::default(),
            feed: Default::default(),
            runtime,
            client,
            store,
        }),
    )
}

fn deactivate(body: serde_json::Value, code: u16, response: serde_json::Value) -> Mock {
    Mock::given(method("POST"))
        .and(path_regex(r"^/_matrix/client/(r0|v3)/account/deactivate$"))
        .and(body_json(body))
        .respond_with(ResponseTemplate::new(code).set_body_json(response))
        .expect(1)
}

#[test]
fn deactivation_requires_confirmation_and_preserves_session_until_success() {
    let dir = tempfile::tempdir().unwrap();
    let (server, session) = fixture(&dir);
    let parked = Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    let mut profile = session.store.saved().unwrap().unwrap();
    let active = profile.folder;
    profile.folder = Uuid::new_v4();
    profile.session.meta.user_id = UserId::parse("@parked:localhost").unwrap();
    let folder = dir.path().join(profile.folder.to_string());
    fs::create_dir(&folder).unwrap();
    profile.save(&parked).unwrap();
    let challenge = json!({"session":"challenge","flows":[{"stages":["m.login.password"]}]});
    let password = |secret: &str| {
        json!({"erase":true,"auth":{
            "type":"m.login.password","session":"challenge","password":secret,
            "identifier":{"type":"m.id.user","user":"@example:localhost"}
        }})
    };
    session.runtime.block_on(async {
        deactivate(json!({"erase":true}), 401, challenge.clone())
            .expect(2)
            .mount(server.server())
            .await;
        deactivate(password("wrong"), 401, challenge)
            .mount(server.server())
            .await;
        deactivate(
            password("refused"),
            403,
            json!({"errcode":"M_FORBIDDEN","error":"denied"}),
        )
        .mount(server.server())
        .await;
        deactivate(
            password("correct"),
            200,
            json!({"id_server_unbind_result":"success"}),
        )
        .mount(server.server())
        .await;
    });
    let begin = || session.clone().delete_account().unwrap().unwrap();
    drop(begin());
    assert!(session.store.saved().unwrap().is_some());
    let confirm = begin();
    for secret in ["", "wrong"] {
        assert!(matches!(
            confirm.confirm(secret.into()),
            Err(ChatError::DevicePassword)
        ));
        assert!(session.client.send_queue().is_enabled());
        assert!(session.store.saved().unwrap().is_some());
    }
    assert!(matches!(
        confirm.confirm("refused".into()),
        Err(ChatError::Deactivation)
    ));
    assert!(
        session.store.saved().unwrap().is_some() && dir.path().join(active.to_string()).exists()
    );
    assert_eq!(read(&parked).unwrap().unwrap().folder, profile.folder);
    confirm.confirm("correct".into()).unwrap();
    assert!(!session.client.send_queue().is_enabled());
    assert!(session.store.saved().unwrap().is_none());
    session.runtime.block_on(server.verify_and_reset());
    drop(confirm);
    drop(session);
    assert_profile_removed(dir.path(), active);
    assert!(folder.exists());
    assert_eq!(read(&parked).unwrap().unwrap().folder, profile.folder);
}

#[test]
fn deactivation_never_retries_uncertain_results_or_bypasses_unsupported_auth() {
    let dir = tempfile::tempdir().unwrap();
    let (server, session) = fixture(&dir);
    for (code, response) in [
        (403, json!({"errcode":"M_FORBIDDEN","error":"denied"})),
        (503, json!({"errcode":"M_UNKNOWN","error":"offline"})),
        (
            401,
            json!({"session":"s","flows":[{"stages":["m.login.sso"]}]}),
        ),
        (401, json!({"flows":[{"stages":["m.login.password"]}]})),
        (200, json!({"id_server_unbind_result":"no-support"})),
    ] {
        session
            .runtime
            .block_on(deactivate(json!({"erase":true}), code, response).mount(server.server()));
        let result = session.clone().delete_account();
        if code == 200 {
            assert!(matches!(result, Ok(None)));
        } else {
            assert!(matches!(
                result,
                Err(ChatError::Deactivation | ChatError::UnsupportedAuth)
            ));
        }
        assert_eq!(session.store.saved().unwrap().is_some(), code != 200);
        assert_eq!(session.client.send_queue().is_enabled(), code != 200);
        session.runtime.block_on(server.verify_and_reset());
    }
}

#[test]
fn deactivation_rejects_a_replaced_profile_before_sending_or_removing_keys() {
    let dir = tempfile::tempdir().unwrap();
    let (server, session) = fixture(&dir);
    let mut profile = session.store.saved().unwrap().unwrap();
    let original = profile.folder;
    profile.folder = Uuid::new_v4();
    profile.session.meta.user_id = UserId::parse("@another:localhost").unwrap();
    session.store.save(&profile).unwrap();
    session.runtime.block_on(
        Mock::given(path_regex("/account/deactivate$"))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(server.server()),
    );
    assert!(matches!(
        session.clone().delete_account(),
        Err(ChatError::Storage)
    ));
    assert!(session.store.forget_profile(Some(original)).is_err());
    assert_eq!(
        session.store.saved().unwrap().unwrap().folder,
        profile.folder
    );
    session.runtime.block_on(server.verify_and_reset());
}

#[test]
fn deactivation_distinguishes_confirmed_deletion_from_local_cleanup_failure() {
    let dir = tempfile::tempdir().unwrap();
    let (server, session) = fixture(&dir);
    let entry = session.store.entry.clone();
    session.runtime.block_on(
        Mock::given(method("POST"))
            .and(path_regex("/account/deactivate$"))
            .respond_with(move |_: &matrix_sdk::test_utils::wiremock::Request| {
                entry
                    .lock()
                    .unwrap()
                    .get_credential()
                    .downcast_ref::<keyring::mock::MockCredential>()
                    .unwrap()
                    .set_error(keyring::Error::NoEntry);
                ResponseTemplate::new(200)
                    .set_body_json(json!({"id_server_unbind_result":"success"}))
            })
            .expect(1)
            .mount(server.server()),
    );
    assert!(matches!(
        session.clone().delete_account(),
        Err(ChatError::DeactivationCleanup)
    ));
    assert!(!session.client.send_queue().is_enabled());
    assert!(session.store.saved().unwrap().is_some());
    assert!(
        session
            .runtime
            .block_on(session.records().read_flag(sync::REVOKED))
            .unwrap()
    );
    session.runtime.block_on(server.verify_and_reset());
}
