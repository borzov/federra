use super::*;
use serde_json::json;

#[test]
fn registration_only_uses_offered_stages_and_saves_the_new_device() {
    Runtime::new().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        server.mock_get_login_types().ok().mount().await;
        let target = target(&server, "@example:localhost").await;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let mut challenge = json!({
            "session":"challenge",
            "flows":[{"stages":["m.login.registration_token","m.login.dummy"]}]
        });
        let credentials = json!({"username":"example","password":"fixture","refresh_token":true});
        server
            .mock_register()
            .body_matches_partial_json(credentials)
            .respond_with_code_and_json(401, challenge.clone())
            .mock_once()
            .mount()
            .await;
        challenge["completed"] = json!(["m.login.registration_token"]);
        let token = json!({"auth":{
            "type":"m.login.registration_token","session":"challenge","token":"invite"
        }});
        server
            .mock_register()
            .body_matches_partial_json(token)
            .respond_with_code_and_json(401, challenge)
            .mock_once()
            .mount()
            .await;
        let dummy = json!({"auth":{"type":"m.login.dummy","session":"challenge"}});
        let success =
            json!({"user_id":"@example:localhost","device_id":"TEST","access_token":"fixture"});
        server
            .mock_register()
            .body_matches_partial_json(dummy)
            .ok_json(success)
            .expect(1)
            .mount()
            .await;
        let client = store
            .sign_in(&target, Credential::Register("fixture", "invite"))
            .await
            .unwrap();
        assert_eq!(client.device_id().unwrap().as_str(), "TEST");
        let saved = store.saved().unwrap().unwrap();
        assert_eq!(saved.session.meta.device_id.as_str(), "TEST");
        server.verify_and_reset().await;
    });
}

#[test]
fn registration_never_accepts_terms_and_does_not_save_partial_accounts() {
    Runtime::new().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        server.mock_get_login_types().ok().mount().await;
        let target = target(&server, "@example:localhost").await;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        server
            .mock_register()
            .respond_with_code_and_json(
                401,
                json!({
                    "session":"challenge","flows":[{"stages":["m.login.terms","m.login.dummy"]}]
                }),
            )
            .expect(1)
            .mount()
            .await;
        assert!(matches!(
            store
                .sign_in(&target, Credential::Register("fixture", ""))
                .await,
            Err(ChatError::RegistrationUnsupported)
        ));
        assert!(store.saved().unwrap().is_none());
        server.verify_and_reset().await;
    });
}

#[test]
fn existing_name_and_missing_token_never_create_a_session() {
    Runtime::new().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        server.mock_get_login_types().ok().mount().await;
        let target = target(&server, "@example:localhost").await;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        server
            .mock_register()
            .respond_with_code_and_json(
                400,
                json!({
                    "errcode":"M_USER_IN_USE","error":"unavailable"
                }),
            )
            .mock_once()
            .mount()
            .await;
        server
            .mock_register()
            .respond_with_code_and_json(
                401,
                json!({
                    "session":"required","flows":[{"stages":["m.login.registration_token"]}]
                }),
            )
            .expect(1)
            .mount()
            .await;
        assert!(matches!(
            store
                .sign_in(&target, Credential::Register("fixture", ""))
                .await,
            Err(ChatError::NameTaken)
        ));
        assert!(matches!(
            store
                .sign_in(&target, Credential::Register("fixture", ""))
                .await,
            Err(ChatError::RegistrationToken)
        ));
        assert!(store.saved().unwrap().is_none());
        server.verify_and_reset().await;
    });
}
