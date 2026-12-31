use std::time::Duration;

use axum::body::Bytes;
use matrix_sdk::Room;
use reqwest::{Client, StatusCode, redirect::Policy};
use ruma::api::client::account::request_openid_token::v3::Request;
use serde::{Deserialize, Serialize};
use url::Url;
use zeroize::Zeroizing;

const MAX_BODY: usize = 64 * 1024;

#[derive(Deserialize)]
pub(crate) struct Grant {
    pub(crate) url: String,
    pub(crate) jwt: Zeroizing<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AuthError {
    OpenId,
    Forbidden,
    Sfu,
    Connection,
    Certificate { host: String, expired: bool },
    Transport,
}

#[derive(Serialize)]
struct Payload<'a> {
    room: &'a str,
    device_id: &'a str,
    openid_token: OpenId<'a>,
}

#[derive(Serialize)]
struct OpenId<'a> {
    access_token: Zeroizing<String>,
    token_type: &'static str,
    matrix_server_name: &'a str,
    expires_in: u64,
}

fn clean_url(url: &Url) -> bool {
    url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}

fn endpoint(service: &Url) -> Result<Url, AuthError> {
    #[cfg(any(test, all(feature = "desktop-tests", debug_assertions)))]
    if matches!(
        service.as_str(),
        "http://localhost:18709/" | "http://localhost:18719/"
    ) {
        return service.join("/sfu/get").map_err(|_| AuthError::Transport);
    }
    if !clean_url(service) || service.scheme() != "https" {
        return Err(AuthError::Transport);
    }
    let mut url = service.clone();
    url.path_segments_mut()
        .map_err(|_| AuthError::Transport)?
        .pop_if_empty()
        .extend(["sfu", "get"]);
    Ok(url)
}

fn append(body: &mut Vec<u8>, chunk: &[u8]) -> Result<(), AuthError> {
    if chunk.len() > MAX_BODY.saturating_sub(body.len()) {
        return Err(AuthError::Sfu);
    }
    body.extend_from_slice(chunk);
    Ok(())
}

fn parse_grant(body: &[u8]) -> Result<Grant, AuthError> {
    let mut grant: Grant = serde_json::from_slice(body).map_err(|_| AuthError::Sfu)?;
    if grant.jwt.is_empty()
        || grant
            .jwt
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(AuthError::Sfu);
    }
    #[cfg(any(test, all(feature = "desktop-tests", debug_assertions)))]
    if matches!(
        grant.url.as_str(),
        "ws://localhost:18710"
            | "ws://localhost:18710/"
            | "ws://localhost:18720"
            | "ws://localhost:18720/"
    ) {
        return Ok(grant);
    }
    let url = Url::parse(&grant.url).map_err(|_| AuthError::Sfu)?;
    if !clean_url(&url) || url.scheme() != "wss" {
        return Err(AuthError::Sfu);
    }
    grant.url = url.to_string();
    Ok(grant)
}

async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response, AuthError> {
    request
        .send()
        .await
        .map_err(|error| connection_error(error.url(), &error))
}

fn connection_error(url: Option<&Url>, error: &(dyn std::error::Error + 'static)) -> AuthError {
    use rustls::CertificateError;

    // Only the host is safe to display. Never keep the request or the underlying error.
    let Some(host) = url.and_then(Url::host_str) else {
        return AuthError::Connection;
    };
    let mut cause = Some(error);
    while let Some(err) = cause {
        if let Some(rustls::Error::InvalidCertificate(reason)) = err.downcast_ref() {
            let expired = match reason {
                CertificateError::Expired | CertificateError::ExpiredContext { .. } => true,
                // rustls-platform-verifier 0.7 on Apple appends the OSStatus (errSecCertificateExpired).
                CertificateError::Other(other) => other.0.to_string().ends_with(": -67818"),
                _ => false,
            };
            return AuthError::Certificate {
                host: host.to_owned(),
                expired,
            };
        }
        // io::Error::source skips the wrapped TLS error itself.
        cause = match err.downcast_ref::<std::io::Error>() {
            Some(io) => io.get_ref().map(|inner| inner as &dyn std::error::Error),
            None => err.source(),
        };
    }
    AuthError::Connection
}

// Only a locally announced service or an approved, verified federated service may receive OpenID.
pub(super) async fn authorize(room: &Room, service: &Url) -> Result<Grant, AuthError> {
    let endpoint = endpoint(service)?;
    #[cfg(all(feature = "desktop-tests", debug_assertions))]
    if endpoint.scheme() != "https"
        && !matches!(
            room.client().homeserver().as_str(),
            "http://127.0.0.1:18708/" | "http://127.0.0.1:18718/"
        )
    {
        return Err(AuthError::Transport);
    }
    #[cfg(all(feature = "desktop-tests", debug_assertions))]
    let endpoint_scheme_is_secure = endpoint.scheme() == "https";
    let http = Client::builder()
        .redirect(Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| AuthError::Transport)?;
    let client = room.client();
    let device = client.device_id().ok_or(AuthError::OpenId)?;
    let token = client
        .send(Request::new(room.own_user_id().to_owned()))
        .await
        .map_err(|_| AuthError::OpenId)?;
    let access_token = Zeroizing::new(token.access_token);
    if access_token.trim().is_empty()
        || token.expires_in.as_secs() == 0
        || !matches!(token.token_type, ruma::authentication::TokenType::Bearer)
    {
        return Err(AuthError::OpenId);
    }
    let payload = Payload {
        room: room.room_id().as_str(),
        device_id: device.as_str(),
        openid_token: OpenId {
            access_token,
            token_type: "Bearer",
            matrix_server_name: token.matrix_server_name.as_str(),
            expires_in: token.expires_in.as_secs(),
        },
    };
    let mut request = Zeroizing::new(Vec::new());
    serde_json::to_writer(&mut *request, &payload).map_err(|_| AuthError::OpenId)?;
    drop(payload);
    let mut response = send(
        http.post(endpoint)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(Bytes::from_owner(request)),
    )
    .await?;
    match response.status() {
        StatusCode::UNAUTHORIZED => return Err(AuthError::OpenId),
        StatusCode::FORBIDDEN => return Err(AuthError::Forbidden),
        status if !status.is_success() => return Err(AuthError::Sfu),
        _ => {}
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BODY as u64)
    {
        return Err(AuthError::Sfu);
    }
    let mut body = Zeroizing::new(Vec::with_capacity(MAX_BODY));
    while let Some(chunk) = response.chunk().await.map_err(|_| AuthError::Connection)? {
        append(&mut body, &chunk)?;
    }
    let grant = parse_grant(&body)?;
    #[cfg(all(feature = "desktop-tests", debug_assertions))]
    if grant.url.starts_with("ws:") && endpoint_scheme_is_secure {
        return Err(AuthError::Transport);
    }
    Ok(grant)
}

#[cfg(all(feature = "desktop-tests", debug_assertions, native_calls))]
fn federation_lab() -> bool {
    std::env::args()
        .skip(1)
        .take(2)
        .eq(["--matrixrtc-window-test", "--native-federated"])
}

#[cfg(native_calls)]
pub(super) async fn advertised(
    server: &ruma::ServerName,
) -> Result<Vec<ruma::api::client::rtc::RtcTransport>, AuthError> {
    let url = Url::parse(&format!("https://{server}/.well-known/matrix/client"))
        .map_err(|_| AuthError::Transport)?;
    if !clean_url(&url)
        || url.domain().is_none_or(|name| !name.contains('.'))
        || url.port().is_some()
    {
        return Err(AuthError::Transport);
    }
    #[cfg(all(feature = "desktop-tests", debug_assertions))]
    let url = if federation_lab() {
        let port = match server.as_str() {
            "alice.test" => 18708,
            "bob.test" => 18718,
            _ => return Err(AuthError::Transport),
        };
        Url::parse(&format!(
            "http://127.0.0.1:{port}/.well-known/matrix/client"
        ))
        .unwrap()
    } else {
        url
    };
    let mut response = send(
        Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| AuthError::Transport)?
            .get(url),
    )
    .await?;
    if !response.status().is_success() {
        return Err(AuthError::Transport);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| AuthError::Connection)? {
        append(&mut body, &chunk).map_err(|_| AuthError::Transport)?;
    }
    advertised_services(&body)
}

#[cfg(native_calls)]
fn advertised_services(
    body: &[u8],
) -> Result<Vec<ruma::api::client::rtc::RtcTransport>, AuthError> {
    let config: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| AuthError::Transport)?;
    let list = config
        .get("m.rtc_foci")
        .unwrap_or(&config["org.matrix.msc4143.rtc_foci"]);
    Ok(list
        .as_array()
        .ok_or(AuthError::Transport)?
        .iter()
        .filter_map(|v| serde_json::from_value(v.clone()).ok())
        .collect())
}

#[cfg(native_calls)]
pub(super) async fn verify_federated(
    server: &ruma::ServerName,
    service: &Url,
) -> Result<(), AuthError> {
    validate_domain(server, service)?;
    super::select_service(&advertised(server).await?, Some(service))?;
    Ok(())
}

#[cfg(native_calls)]
pub(super) fn validate_domain(server: &ruma::ServerName, service: &Url) -> Result<(), AuthError> {
    endpoint(service)?;
    #[cfg(all(feature = "desktop-tests", debug_assertions))]
    if federation_lab()
        && matches!(
            (server.as_str(), service.as_str()),
            ("alice.test", "http://localhost:18709/") | ("bob.test", "http://localhost:18719/")
        )
    {
        return Ok(());
    }
    if service.port().is_some()
        || service
            .domain()
            .is_none_or(|d| !d.ends_with(&format!(".{server}")) && d != server.as_str())
    {
        return Err(AuthError::Transport);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(native_calls)]
    #[test]
    fn federated_focus_must_match_domain_and_exact_advertised_path() {
        let server = ruma::server_name!("example.org");
        for bad in [
            "https://notexample.org",
            "http://rtc.example.org",
            "https://rtc.example.org.evil.test",
            "https://rtc.example.org:8448",
            "https://user@rtc.example.org",
        ] {
            assert!(validate_domain(server, &Url::parse(bad).unwrap()).is_err());
        }
        let list=advertised_services(br#"{"org.matrix.msc4143.rtc_foci":[{"type":"livekit","livekit_service_url":"https://rtc.example.org/livekit/jwt"}]}"#).unwrap();
        let url = super::super::select_service(&list, None).unwrap();
        validate_domain(server, &url).unwrap();
        assert_eq!(
            endpoint(&url).unwrap().as_str(),
            "https://rtc.example.org/livekit/jwt/sfu/get"
        );
        assert!(super::super::select_service(&list, Some(&url.join("/other").unwrap())).is_err());
    }

    #[test]
    fn certificate_errors_only_expose_the_host() {
        use rustls::CertificateError as Cert;
        let url = Url::parse("https://rtc.example.org/private?token=hidden").unwrap();
        let apple = |message: &'static str| {
            Cert::Other(rustls::OtherError(std::sync::Arc::new(
                std::io::Error::other(message),
            )))
        };
        for (reason, expired) in [
            (Cert::Expired, true),
            (apple("fixture: -67818"), true),
            (apple("fixture: -67819"), false),
            (Cert::UnknownIssuer, false),
        ] {
            let error = std::io::Error::other(rustls::Error::InvalidCertificate(reason));
            assert_eq!(
                connection_error(Some(&url), &error),
                AuthError::Certificate {
                    host: "rtc.example.org".into(),
                    expired,
                }
            );
        }
        assert_eq!(
            connection_error(Some(&url), &std::io::Error::other("fixture: -67818")),
            AuthError::Connection
        );
    }

    #[tokio::test]
    async fn failed_tls_handshake_is_not_a_transport_mismatch() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}/sfu/get", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            socket.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
        });
        let http = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let error = send(http.post(url)).await.unwrap_err();
        tokio::time::timeout(Duration::from_secs(3), server)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(error, AuthError::Connection);
    }

    #[test]
    fn service_requires_tls_and_no_credentials() {
        for url in [
            "http://localhost:18708",
            "http://localhost:18709/path",
            "http://127.0.0.1:18709",
            "https://user@example.org/",
            "https://example.org/?query",
            "https://example.org/#fragment",
        ] {
            assert_eq!(
                endpoint(&Url::parse(url).unwrap()),
                Err(AuthError::Transport)
            );
        }
        for (base, expected) in [
            ("http://localhost:18709", "http://localhost:18709/sfu/get"),
            (
                "https://example.org/rtc/",
                "https://example.org/rtc/sfu/get",
            ),
        ] {
            assert_eq!(
                endpoint(&Url::parse(base).unwrap()).unwrap().as_str(),
                expected
            );
        }
    }

    #[test]
    fn reject_invalid_grants() {
        for data in [
            r#"{}"#,
            r#"{"url":"wss://example.org","jwt":""}"#,
            r#"{"url":"wss://example.org","jwt":"a b"}"#,
            r#"{"url":"ws://localhost:18711","jwt":"x"}"#,
            r#"{"url":"ws://localhost:18710/path","jwt":"x"}"#,
            r#"{"url":"wss://user@example.org","jwt":"x"}"#,
            r#"{"url":"wss://example.org/?query","jwt":"x"}"#,
        ] {
            assert!(matches!(parse_grant(data.as_bytes()), Err(AuthError::Sfu)));
        }
        assert!(parse_grant(br#"{"url":"wss://example.org","jwt":"x"}"#).is_ok());
        assert!(parse_grant(br#"{"url":"ws://localhost:18710","jwt":"x"}"#).is_ok());
    }

    #[test]
    fn limit_applies_across_chunks_without_length_header() {
        let mut body = vec![0; MAX_BODY - 1];
        append(&mut body, &[1]).unwrap();
        assert_eq!(append(&mut body, &[2]), Err(AuthError::Sfu));
        assert_eq!(body.len(), MAX_BODY);
    }
}
