use super::*;

async fn renewable(server: &MatrixMockServer, store: &Store) -> Client {
    server.mock_get_login_types().ok().mount().await;
    server
        .mock_login()
        .ok_with(LoginResponseTemplate200::with_default_fields().refresh_token("first"))
        .expect(1)
        .mount()
        .await;
    let target = target(server, "@example:localhost").await;
    store
        .sign_in(&target, Credential::Password("fixture"))
        .await
        .unwrap()
}

#[test]
fn refresh_retries_the_request_and_persists_rotation_across_restart() {
    Runtime::new().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let client = renewable(&server, &store).await;
        let id = client.device_id().unwrap().to_owned();
        server
            .mock_who_am_i()
            .error_unknown_token(false)
            .mock_once()
            .mount()
            .await;
        server
            .mock_refresh(Some("first"))
            .ok_json(serde_json::json!({
                "access_token":"second-access","refresh_token":"second"
            }))
            .mock_once()
            .mount()
            .await;
        server
            .mock_who_am_i()
            .expect_access_token("second-access")
            .ok()
            .expect(1)
            .mount()
            .await;
        assert!(client.whoami().await.is_ok());
        drop(client);
        let saved = store.saved().unwrap().unwrap();
        assert!(saved.session.tokens.refresh_token.as_deref() == Some("second"));
        let client = saved.restore(&store).await.unwrap();
        assert_eq!(client.device_id(), Some(id.as_ref()));
        assert!(client.access_token().as_deref() == Some("second-access"));
        server
            .mock_refresh(Some("second"))
            .ok_json(serde_json::json!({"access_token":"third-access"}))
            .mock_once()
            .mount()
            .await;
        store
            .entry
            .lock()
            .unwrap()
            .get_credential()
            .downcast_ref::<keyring::mock::MockCredential>()
            .unwrap()
            .set_error(keyring::Error::Invalid("fixture".into(), "locked".into()));
        client.refresh_access_token().await.unwrap();
        tokio::time::timeout(Duration::from_secs(4), async {
            while store.saved().unwrap().unwrap().session.tokens.access_token != "third-access" {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("retry after keyring becomes available");
        let saved = store.saved().unwrap().unwrap();
        assert!(saved.session.tokens.refresh_token.as_deref() == Some("second"));
        store.forget().unwrap();
        server
            .mock_refresh(Some("second"))
            .ok_json(serde_json::json!({"access_token":"late"}))
            .mount()
            .await;
        client.refresh_access_token().await.unwrap();
        assert!(store.saved().unwrap().is_none());
        server.verify_and_reset().await;
    });
}

#[test]
fn revocation_survives_a_keychain_failure_and_offline_restart() {
    Runtime::new().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let client = renewable(&server, &store).await;
        let session = Session {
            runtime: tokio::runtime::Handle::current(),
            client,
            drafts: Default::default(),
            feed: Default::default(),
            store,
        };
        let records = session.owned_records();
        session
            .store
            .entry
            .lock()
            .unwrap()
            .get_credential()
            .downcast_ref::<keyring::mock::MockCredential>()
            .unwrap()
            .set_error(keyring::Error::Invalid("fixture".into(), "locked".into()));
        records.persist_revocation().await.unwrap();
        assert!(
            session
                .client
                .state_store()
                .get_custom_value(sync::REVOKED)
                .await
                .unwrap()
                .is_none()
        );
        let serialized = session.store.entry.lock().unwrap().get_password().unwrap();
        drop(records);
        drop(session);
        drop(server);
        let entry = Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        entry.set_password(&serialized).unwrap();
        let reopened = Store::lock(dir.path().into(), entry).unwrap();
        let saved = reopened.saved().unwrap().unwrap();
        assert!(matches!(
            saved.restore(&reopened).await,
            Err(ChatError::Revoked)
        ));
    });
}

#[test]
fn refresh_failure_can_recover_but_revocation_locks_history() {
    Runtime::new().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let client = renewable(&server, &store).await;
        server
            .mock_sync()
            .error_unknown_token(false)
            .up_to_n_times(2)
            .mount()
            .await;
        server
            .mock_refresh(Some("first"))
            .respond_with_code_and_json(
                403,
                serde_json::json!({"errcode":"M_FORBIDDEN","error":"unavailable"}),
            )
            .mock_once()
            .mount()
            .await;
        server
            .mock_refresh(Some("first"))
            .ok_json(serde_json::json!({"access_token":"new","refresh_token":"rotated"}))
            .mock_once()
            .mount()
            .await;
        server
            .mock_sync()
            .expect_access_token("new")
            .ok_json(serde_json::json!({"next_batch":"ok"}))
            .mock_once()
            .mount()
            .await;
        server
            .mock_sync()
            .expect_access_token("new")
            .error_unknown_token(false)
            .mock_once()
            .mount()
            .await;
        server
            .mock_refresh(Some("rotated"))
            .error_unknown_token(false)
            .mock_once()
            .mount()
            .await;
        let feed = sync::SyncFeed::start(client.clone());
        // Bound the entire mock sync and storage sequence, including slow Windows CI.
        tokio::time::timeout(Duration::from_secs(30), async {
            assert_eq!(feed.next().await, Some(Connection::Offline));
            assert!(
                client
                    .state_store()
                    .get_custom_value(sync::REVOKED)
                    .await
                    .unwrap()
                    .is_none()
            );
            feed.retry();
            assert_eq!(feed.next().await, Some(Connection::Online));
            assert_eq!(feed.next().await, Some(Connection::Expired));
            assert_eq!(feed.next().await, None);
        })
        .await
        .expect("sync did not complete recovery and revocation within 30 seconds");
        drop(client);
        let saved = store.saved().unwrap().unwrap();
        assert!(matches!(
            saved.restore(&store).await,
            Err(ChatError::Revoked)
        ));
        server.verify_and_reset().await;
    });
}

#[test]
fn logout_discards_local_session_only_after_refresh_rejection_is_confirmed() {
    let runtime = shared_runtime().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let server = runtime.block_on(MatrixMockServer::new());
    let client = runtime.block_on(renewable(&server, &store));
    runtime.block_on(async {
        server
            .mock_logout()
            .error_unknown_token(false)
            .expect(2)
            .mount()
            .await;
        server
            .mock_refresh(Some("first"))
            .respond_with_code_and_json(
                403,
                serde_json::json!({"errcode":"M_FORBIDDEN","error":"unavailable"}),
            )
            .mock_once()
            .mount()
            .await;
        server
            .mock_refresh(Some("first"))
            .error_unknown_token(false)
            .mock_once()
            .mount()
            .await;
    });
    let session = Session {
        drafts: Default::default(),
        feed: Default::default(),
        client,
        runtime,
        store,
    };
    assert!(matches!(session.logout(), Err(ChatError::Network)));
    assert!(session.store.saved().unwrap().is_some());
    session.logout().unwrap();
    assert!(session.store.saved().unwrap().is_none());
    session.runtime.block_on(server.verify_and_reset());
}

#[test]
fn soft_logout_resumes_only_the_same_device() {
    Runtime::new().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let client = renewable(&server, &store).await;
        let saved = store.saved().unwrap().unwrap();
        server.verify_and_reset().await;
        server.mock_get_login_types().ok().mount().await;
        server
            .mock_logout()
            .expect_access_token("other")
            .ok()
            .expect(1)
            .mount()
            .await;
        let folder = saved.folder;
        let device = saved.session.meta.device_id.clone();
        let records = private::Records {
            client: &client,
            store: &store,
        };
        records.write_flag(sync::REAUTH).await.unwrap();
        drop(client);
        assert!(matches!(
            saved.restore(&store).await,
            Err(ChatError::Reauthenticate)
        ));
        let target = target(&server, "@example:localhost").await;
        server
            .mock_login()
            .ok_json(serde_json::json!({
                "user_id":"@example:localhost", "device_id":"WRONG", "access_token":"other"
            }))
            .mock_once()
            .mount()
            .await;
        assert!(matches!(
            store
                .sign_in(&target, Credential::Password("fixture"))
                .await,
            Err(ChatError::AccountMismatch)
        ));
        assert!(matches!(
            store.saved().unwrap().unwrap().restore(&store).await,
            Err(ChatError::Reauthenticate)
        ));
        server
            .mock_login()
            .body_matches_partial_json(serde_json::json!({"device_id":device}))
            .ok_with(LoginResponseTemplate200::with_default_fields().refresh_token("replacement"))
            .mock_once()
            .mount()
            .await;
        let restored = store
            .sign_in(&target, Credential::Password("fixture"))
            .await
            .unwrap();
        assert_eq!(restored.device_id(), Some(device.as_ref()));
        drop(restored);
        let saved = store.saved().unwrap().unwrap();
        assert_eq!(saved.folder, folder);
        assert_eq!(
            saved.session.tokens.refresh_token.as_deref(),
            Some("replacement")
        );
        assert!(saved.restore(&store).await.is_ok());
    });
}
