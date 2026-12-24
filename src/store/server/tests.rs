use super::*;
use matrix_sdk::test_utils::{
    mocks::{LoginResponseTemplate200, MatrixMockServer},
    wiremock::{
        Mock, ResponseTemplate,
        matchers::{method, path_regex},
    },
};

#[test]
fn accepts_https_base_urls_and_rejects_ambiguous_destinations() {
    for (input, expected) in [
        (" matrix.example.org ", "https://matrix.example.org/"),
        (
            "https://CHAT.example.org:8448/matrix",
            "https://chat.example.org:8448/matrix",
        ),
        ("HTTPS://EXAMPLE.ORG", "https://example.org/"),
        ("[::1]:8448", "https://[::1]:8448/"),
    ] {
        assert_eq!(parse_server(input).unwrap().as_str(), expected);
    }
    for input in [
        "",
        "http://example.org",
        "http:/example.org",
        "https:/example.org",
        "server:/path",
        "server:0",
        "file:///tmp",
        "https:///missing",
        "https://u:p@server",
        "https://@server",
        "https://a?token=x",
        "https://a#b",
        "https://a\\b",
        "a b",
        "a:99999",
        "https://a/../b",
        "https://a\nb",
        "//evil",
        "https://a/%2e%2e",
    ] {
        assert!(parse_server(input).is_err(), "accepted {input:?}");
    }
}

#[test]
fn discovery_rejects_bad_input_before_network_access() {
    assert!(matches!(
        discover_login("alice".into(), String::new()),
        Err(ChatError::Credentials)
    ));
    assert!(matches!(
        discover_login("@alice:example.org".into(), "http://localhost".into()),
        Err(ChatError::ServerAddress)
    ));
}

#[test]
fn session_builder_enforces_https_only_unless_danger_zone_allows_http() {
    let strict = crate::security::DangerZoneSettings::default();
    assert!(matches!(
        session_builder_with("http://127.0.0.1:8008", strict),
        Err(ChatError::ServerAddress)
    ));
    assert!(session_builder_with("https://matrix.example.org", strict).is_ok());

    let relaxed = crate::security::DangerZoneSettings {
        allow_insecure_http: true,
        ..strict
    };
    assert!(session_builder_with("http://127.0.0.1:8008", relaxed).is_ok());
    for local in ["http://[::1]:8008", "http://localhost:8008"] {
        assert!(session_builder_with(local, relaxed).is_ok());
    }
    for remote in [
        "http://matrix.example.org",
        "http://localhost.example.org",
        "http://192.168.1.1",
        "http://[::]",
    ] {
        assert!(matches!(
            session_builder_with(remote, relaxed),
            Err(ChatError::ServerAddress)
        ));
    }
    assert!(parse_server_with("http://127.0.0.1:8008", true).is_err());
    assert_eq!(
        parse_server_with("http://127.0.0.1:8008", false)
            .unwrap()
            .as_str(),
        "http://127.0.0.1:8008/"
    );
}

fn store(dir: &tempfile::TempDir) -> Store {
    let entry = Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    Store::lock(dir.path().into(), entry).unwrap()
}

async fn target(server: &MatrixMockServer, account: &str) -> LoginTarget {
    server.mock_versions().ok().mount().await;
    let client = Client::builder()
        .homeserver_url(server.uri())
        .build()
        .await
        .unwrap();
    probe(UserId::parse(account).unwrap(), client)
        .await
        .unwrap()
}

#[test]
fn discovery_never_posts_a_password_to_an_sso_only_server() {
    Runtime::new().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        server
            .mock_get_login_types()
            .ok_json(serde_json::json!({"flows":[{"type":"m.login.sso"}]}))
            .expect(1)
            .mount()
            .await;
        server.mock_login().ok().expect(0).mount().await;
        let target = target(&server, "@example:localhost").await;
        assert!(!target.password_available());
        assert!(target.sso_available());
        assert!(matches!(
            target.sign_in("fixture".into()),
            Err(ChatError::PasswordUnsupported)
        ));
        server.verify_and_reset().await;
    });
}

#[test]
fn password_login_stays_on_probed_server_and_restores_it() {
    Runtime::new().unwrap().block_on(async {
        let chosen = MatrixMockServer::new().await;
        let other = MatrixMockServer::new().await;
        chosen.mock_get_login_types().ok().expect(1).mount().await;
        other.mock_login().ok().expect(0).mount().await;
        let target = target(&chosen, "@example:localhost").await;
        assert!(target.password_available());
        chosen
            .mock_login()
            .body_matches_partial_json(serde_json::json!({
                "identifier":{"type":"m.id.user","user":"example"},"password":"fixture","refresh_token":true
            }))
            .ok_with(LoginResponseTemplate200::with_default_fields().well_known(other.uri(), None))
            .expect(1)
            .mount()
            .await;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let client = store
            .sign_in(&target, Credential::Password("fixture"))
            .await
            .unwrap();
        assert_eq!(client.homeserver().as_str(), target.server());
        drop(client);
        let saved = store.saved().unwrap().unwrap();
        assert_eq!(saved.homeserver, target.server());
        let client = saved.restore(&store).await.unwrap();
        assert_eq!(client.homeserver().as_str(), target.server());
        chosen.verify_and_reset().await;
        other.verify_and_reset().await;
    });
}

#[test]
fn login_redirect_cannot_forward_the_password() {
    Runtime::new().unwrap().block_on(async {
        let chosen = MatrixMockServer::new().await;
        let other = MatrixMockServer::new().await;
        chosen.mock_get_login_types().ok().mount().await;
        other.mock_login().ok().expect(0).mount().await;
        Mock::given(method("POST"))
            .and(path_regex(r"/login$"))
            .respond_with(ResponseTemplate::new(307).insert_header(
                "Location",
                format!("{}/_matrix/client/v3/login", other.uri()),
            ))
            .expect(1)
            .mount(chosen.server())
            .await;
        let target = target(&chosen, "@example:localhost").await;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        assert!(matches!(
            store
                .sign_in(&target, Credential::Password("fixture"))
                .await,
            Err(ChatError::Login)
        ));
        assert!(store.saved().unwrap().is_none());
        chosen.verify_and_reset().await;
        other.verify_and_reset().await;
    });
}

#[test]
fn unexpected_account_is_logged_out_and_never_saved() {
    Runtime::new().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        server.mock_get_login_types().ok().mount().await;
        server.mock_login().ok().expect(1).mount().await;
        server.mock_logout().ok().expect(1).mount().await;
        let target = target(&server, "@different:localhost").await;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        assert!(matches!(
            store
                .sign_in(&target, Credential::Password("fixture"))
                .await,
            Err(ChatError::AccountMismatch)
        ));
        assert!(store.saved().unwrap().is_none());
        server.verify_and_reset().await;
    });
}

fn redirect(start: &str) -> Url {
    let url = Url::parse(start).unwrap();
    assert!(url.path().ends_with("/login/sso/redirect"));
    let value = url
        .query_pairs()
        .find(|(k, _)| k == "redirectUrl")
        .unwrap()
        .1;
    Url::parse(&value).unwrap()
}

async fn sso_target(server: &MatrixMockServer) -> Arc<LoginTarget> {
    server
        .mock_get_login_types()
        .ok_json(serde_json::json!({"flows":[
        {"type":"m.login.password"},{"type":"m.login.sso"}]}))
        .mount()
        .await;
    let target = target(server, "@example:localhost").await;
    assert!(target.sso_available() && target.password_available());
    Arc::new(target)
}

#[test]
fn sso_binds_callback_once_and_restores_the_selected_device() {
    let rt = Runtime::new().unwrap();
    let server = rt.block_on(MatrixMockServer::new());
    let target = rt.block_on(sso_target(&server));
    let login = target.clone().begin_sso().unwrap();
    let mut callback = redirect(&login.browser_url());
    assert_eq!(callback.scheme(), "org.element-native.sso");
    assert!(login.token(callback.clone()).is_err());
    callback
        .query_pairs_mut()
        .append_pair("loginToken", "test+token");
    let mut wrong = callback.clone();
    wrong.set_path("/other");
    assert!(login.token(wrong).is_err());
    let mut duplicate = callback.clone();
    duplicate
        .query_pairs_mut()
        .append_pair("loginToken", "different");
    assert!(login.token(duplicate).is_err());
    let mut other = target.clone().begin_sso().unwrap();
    assert!(other.token(callback.clone()).is_err());
    let mut expired = redirect(&other.browser_url());
    expired
        .query_pairs_mut()
        .append_pair("loginToken", "expired");
    Arc::get_mut(&mut other).unwrap().deadline = std::time::Instant::now();
    assert!(other.token(expired).is_err());
    let token = login.token(callback.clone()).unwrap();
    assert!(login.token(callback).is_err());
    rt.block_on(async {
        server
            .mock_login()
            .body_matches_partial_json(serde_json::json!({
                "type":"m.login.token","token":"test+token","refresh_token":true
            }))
            .ok()
            .expect(1)
            .mount()
            .await;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let client = store
            .sign_in(&target, Credential::Token(&token))
            .await
            .unwrap();
        let id = client.device_id().unwrap().to_owned();
        drop(client);
        let restored = store
            .saved()
            .unwrap()
            .unwrap()
            .restore(&store)
            .await
            .unwrap();
        assert_eq!(restored.device_id(), Some(id.as_ref()));
        server.verify_and_reset().await;
    });
}

#[cfg(feature = "desktop")]
#[test]
fn desktop_sso_accepts_loopback_and_cancel_stops_waiting() {
    let rt = Runtime::new().unwrap();
    let server = rt.block_on(MatrixMockServer::new());
    let target = rt.block_on(sso_target(&server));
    let first = DesktopSso::start(target.clone()).unwrap();
    first.cancel_handle().shutdown();
    assert!(first.wait().is_err());
    let second = DesktopSso::start(target).unwrap();
    let mut url = redirect(second.browser_url());
    assert!(matches!(url.host_str(), Some("127.0.0.1" | "[::1]")));
    url.query_pairs_mut().append_pair("loginToken", "test");
    rt.block_on(async {
        let response = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(url)
            .send()
            .await
            .unwrap();
        assert!(response.status().is_success());
    });
    assert!(second.wait().is_ok());
}

mod rotation;

mod deactivation;
mod registration;

#[cfg(feature = "desktop")]
#[test]
fn oidc_only_discovery_and_cancel_leave_no_profile() {
    let rt = Runtime::new().unwrap();
    let server = rt.block_on(MatrixMockServer::new());
    let target = rt.block_on(async {
        server.oauth().mock_server_metadata().ok().mount().await;
        server.oauth().mock_registration().ok().mount().await;
        Arc::new(target(&server, "@example:localhost").await)
    });
    assert!(target.oidc_available() && !target.password_available());
    let dir = tempfile::tempdir().unwrap();
    let flow = DesktopSso::oidc_with_store(target, store(&dir)).unwrap();
    let url = Url::parse(flow.browser_url()).unwrap();
    assert!(
        url.query_pairs()
            .any(|(k, v)| k == "code_challenge_method" && v == "S256")
    );
    flow.cancel_handle().shutdown();
    assert!(flow.wait().is_err());
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
}

#[cfg(feature = "desktop")]
#[test]
fn oidc_callback_rotation_restart_and_revocation() {
    let rt = Runtime::new().unwrap();
    let server = rt.block_on(MatrixMockServer::new());
    let target = rt.block_on(async {
        let oauth = server.oauth();
        oauth.mock_server_metadata().ok().mount().await;
        oauth.mock_registration().ok().mount().await;
        oauth
            .mock_token()
            .ok_with_tokens("unconfirmed", "unconfirmed-refresh")
            .mock_once()
            .mount()
            .await;
        server
            .mock_who_am_i()
            .expect_access_token("unconfirmed")
            .respond_with_code_and_json(
                403,
                serde_json::json!({"errcode":"M_FORBIDDEN","error":"denied"}),
            )
            .mount()
            .await;
        oauth
            .mock_token()
            .ok_with_tokens("initial", "first")
            .mock_once()
            .mount()
            .await;
        server
            .mock_who_am_i()
            .expect_access_token("initial")
            .ok_with_user_id(matrix_sdk::ruma::user_id!("@example:localhost"))
            .mount()
            .await;
        Arc::new(target(&server, "@example:localhost").await)
    });
    let dir = tempfile::tempdir().unwrap();
    let login = |valid: bool| {
        let flow = DesktopSso::oidc_with_store(target.clone(), store(&dir)).unwrap();
        let url = Url::parse(flow.browser_url()).unwrap();
        let field = |key: &str| {
            url.query_pairs()
                .find(|(k, _)| k == key)
                .unwrap()
                .1
                .into_owned()
        };
        let mut callback = Url::parse(&field("redirect_uri")).unwrap();
        let state = if valid {
            field("state")
        } else {
            "wrong".into()
        };
        callback
            .query_pairs_mut()
            .append_pair("state", &state)
            .append_pair("code", "fixture");
        rt.block_on(async {
            reqwest::Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .get(callback)
                .send()
                .await
                .unwrap()
        });
        flow.wait().unwrap()()
    };
    assert!(matches!(login(false), Err(ChatError::Sso)));
    // No revocation endpoint is mounted. A token issued before whoami failed needs a warning.
    assert!(matches!(login(true), Err(ChatError::Orphaned)));
    let session = login(true).unwrap();
    session.runtime.block_on(async {
        server
            .oauth()
            .mock_token()
            .ok_with_tokens("rotated", "second")
            .mock_once()
            .mount()
            .await;
        session.client.refresh_access_token().await.unwrap();
        let saved = session.store.saved().unwrap().unwrap();
        assert!(saved.oauth_client_id.is_some());
        assert!(saved.session.tokens.refresh_token.as_deref() == Some("second"));
        let restored = saved.restore(&session.store).await.unwrap();
        assert!(restored.oauth().full_session().is_some());
        assert!(restored.access_token().as_deref() == Some("rotated"));
        server
            .mock_sync()
            .expect_access_token("rotated")
            .error_unknown_token(false)
            .mount()
            .await;
        server.oauth().mock_token().invalid_grant().mount().await;
        let feed = sync::SyncFeed::start(restored);
        assert_eq!(
            tokio::time::timeout(std::time::Duration::from_secs(8), feed.next())
                .await
                .unwrap(),
            Some(Connection::Expired)
        );
    });
}
