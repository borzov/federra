use super::*;

fn fixture() -> (tempfile::TempDir, MatrixMockServer, Arc<Session>) {
    let runtime = shared_runtime().unwrap();
    let (server, client) = runtime.block_on(async {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        (server, client)
    });
    let dir = tempfile::tempdir().unwrap();
    let entry =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    let store = store::Store::lock(dir.path().into(), entry).unwrap();
    (
        dir,
        server,
        Arc::new(Session {
            client,
            runtime,
            store,
            drafts: Default::default(),
            feed: Default::default(),
        }),
    )
}

#[test]
fn current_device_is_identified_by_id_and_cannot_be_revoked() {
    let (_dir, server, session) = fixture();
    let current = session.client.device_id().unwrap().as_str();
    session.runtime.block_on(async {
        server
            .mock_devices()
            .ok_json(json!({"devices":[
                {"device_id":"old","display_name":"Mac","last_seen_ts":100},
                {"device_id":"recent","display_name":"Mac","last_seen_ts":200},
                {"device_id":current,"display_name":"Mac"},
                {"device_id":"unknown","display_name":"  "}
            ]}))
            .expect(1)
            .mount()
            .await;
        server.mock_delete_devices().ok().expect(0).mount().await;
    });
    let devices = session.devices().unwrap();
    assert_eq!(
        devices.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
        [current, "recent", "old", "unknown"]
    );
    assert!(devices[0].current);
    assert!(devices.iter().skip(1).all(|d| !d.current));
    assert_eq!(devices[3].name, crate::tr::unnamed_device());
    assert!(matches!(
        session.clone().revoke_device(current.into()),
        Err(ChatError::CurrentDevice)
    ));
    assert!(session.clone().revoke_device(String::new()).is_err());
    assert!(matches!(
        session.verify_device(current.into(), CheckMode::ShowQr),
        Err(ChatError::CurrentDevice)
    ));
    assert!(
        session
            .verify_device(String::new(), CheckMode::ScanQr)
            .is_err()
    );
    session.runtime.block_on(server.verify_and_reset());
}

#[test]
fn challenge_is_bound_to_one_device_and_session() {
    let (_dir, server, session) = fixture();
    session.runtime.block_on(async {
        server.mock_delete_devices().body_matches_partial_json(json!({"devices":["OTHER"]}))
            .respond_with_code_and_json(401,json!({"flows":[{"stages":["m.login.password"]}],"session":"challenge"}))
            .up_to_n_times(1).expect(1).mount().await;
        server.mock_delete_devices().body_matches_partial_json(json!({"auth":{"password":"wrong"}}))
            .respond_with_code_and_json(401,json!({"flows":[{"stages":["m.login.password"]}],
                "session":"challenge","errcode":"M_FORBIDDEN","error":"bad password"}))
            .expect(1).mount().await;
        server.mock_delete_devices().body_matches_partial_json(json!({
            "devices":["OTHER"],"auth":{"type":"m.login.password","session":"challenge",
            "identifier":{"type":"m.id.user","user":session.client.user_id().unwrap()},"password":"fixture"}
        })).ok().expect(1).mount().await;
    });
    let challenge = session
        .clone()
        .revoke_device("OTHER".into())
        .unwrap()
        .unwrap();
    assert!(challenge.confirm(String::new()).is_err());
    assert!(matches!(
        challenge.confirm("wrong".into()),
        Err(ChatError::DevicePassword)
    ));
    challenge.confirm("fixture".into()).unwrap();
    session.runtime.block_on(server.verify_and_reset());
}

#[test]
fn server_refusal_and_unsupported_auth_are_not_success() {
    let (_dir, server, session) = fixture();
    session.runtime.block_on(async {
        server
            .mock_delete_devices()
            .respond_with_code_and_json(403, json!({"errcode":"M_FORBIDDEN","error":"denied"}))
            .up_to_n_times(1)
            .mount()
            .await;
        server
            .mock_delete_devices()
            .respond_with_code_and_json(
                401,
                json!({"flows":[{"stages":["m.login.sso"]}],"session":"challenge"}),
            )
            .expect(1)
            .mount()
            .await;
    });
    assert!(matches!(
        session.clone().revoke_device("OTHER".into()),
        Err(ChatError::Revoke)
    ));
    assert!(matches!(
        session.clone().revoke_device("OTHER".into()),
        Err(ChatError::UnsupportedAuth)
    ));
    session.runtime.block_on(server.verify_and_reset());
}

#[test]
fn existing_or_unreadable_secret_storage_blocks_new_backup() {
    use matrix_sdk::ruma::events::GlobalAccountDataEventType::SecretStorageDefaultKey;
    for denied in [false, true] {
        let (_dir, server, session) = fixture();
        session.runtime.block_on(async {
            session
                .client
                .encryption()
                .wait_for_e2ee_initialization_tasks()
                .await;
            let user = session.client.user_id().unwrap();
            let get = server.mock_get_global_account_data(user, &SecretStorageDefaultKey);
            let response = if denied {
                get.respond_with_code_and_json(
                    403,
                    json!({"errcode":"M_FORBIDDEN","error":"denied"}),
                )
            } else {
                get.ok_json(json!({"key":"existing"}))
            };
            // The SDK may also read account data during background initialization.
            response.expect(1..).mount().await;
            server
                .mock_set_global_account_data(user, &SecretStorageDefaultKey)
                .ok()
                .expect(0)
                .mount()
                .await;
        });
        let result = session.clone().prepare_backup();
        assert!(matches!(
            (denied, result),
            (false, Err(ChatError::BackupExists)) | (true, Err(ChatError::Network))
        ));
        session.runtime.block_on(server.verify_and_reset());
    }
}

#[test]
fn existing_room_backup_without_secret_storage_cannot_be_replaced() {
    use matrix_sdk::ruma::events::GlobalAccountDataEventType::SecretStorageDefaultKey;
    let (_dir, server, session) = fixture();
    session.runtime.block_on(async {
        session
            .client
            .encryption()
            .wait_for_e2ee_initialization_tasks()
            .await;
        server
            .mock_get_global_account_data(
                session.client.user_id().unwrap(),
                &SecretStorageDefaultKey,
            )
            .respond_with_code_and_json(404, json!({"errcode":"M_NOT_FOUND","error":"missing"}))
            .expect(1..)
            .mount()
            .await;
        server
            .mock_room_keys_version()
            .exists()
            .expect(1..)
            .mount()
            .await;
        server
            .mock_add_room_keys_version()
            .ok()
            .expect(0)
            .mount()
            .await;
    });
    assert!(session.backup_exists().unwrap());
    assert!(matches!(
        session.clone().prepare_backup(),
        Err(ChatError::BackupExists)
    ));
    session.runtime.block_on(server.verify_and_reset());
}

#[test]
fn interrupted_backup_prompts_for_saved_key_even_before_publication() {
    use matrix_sdk::ruma::events::GlobalAccountDataEventType::SecretStorageDefaultKey;
    let (_dir, server, session) = fixture();
    session.runtime.block_on(async {
        session
            .client
            .encryption()
            .wait_for_e2ee_initialization_tasks()
            .await;
        server
            .mock_get_global_account_data(
                session.client.user_id().unwrap(),
                &SecretStorageDefaultKey,
            )
            .respond_with_code_and_json(404, json!({"errcode":"M_NOT_FOUND","error":"missing"}))
            .mount()
            .await;
        server.mock_room_keys_version().none().mount().await;
        for event in ["m.key_backup", "m.org.matrix.custom.backup_disabled"] {
            server
                .mock_set_global_account_data(session.client.user_id().unwrap(), &event.into())
                .ok()
                .mount()
                .await;
        }
        server
            .mock_add_room_keys_version()
            .respond_with_code_and_json(403, json!({"errcode":"M_FORBIDDEN","error":"denied"}))
            .expect(1)
            .mount()
            .await;
    });
    assert!(!session.backup_exists().unwrap());
    let draft = session.clone().prepare_backup().unwrap();
    assert!(matches!(
        session.runtime.block_on(draft.start()),
        Err(ChatError::BackupSetup)
    ));
    drop(draft);
    assert!(session.needs_recovery().unwrap());
    assert!(matches!(
        session.backup_exists(),
        Err(ChatError::BackupPending)
    ));
    assert!(matches!(
        session.wait_for_backup(),
        Err(ChatError::BackupPending)
    ));
    assert!(matches!(
        session.clone().prepare_backup(),
        Err(ChatError::BackupPending)
    ));
    session.runtime.block_on(server.verify_and_reset());
}
