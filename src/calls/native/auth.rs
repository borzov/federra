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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthError {
    OpenId,
    Forbidden,
    Sfu,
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
    if service.as_str() == "http://localhost:18709/" {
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
        "ws://localhost:18710" | "ws://localhost:18710/"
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

// The caller must verify the service against the local homeserver before entry.
pub(super) async fn authorize(room: &Room, service: &Url) -> Result<Grant, AuthError> {
    let endpoint = endpoint(service)?;
    #[cfg(all(feature = "desktop-tests", debug_assertions))]
    if endpoint.scheme() != "https"
        && room.client().homeserver().as_str() != "http://127.0.0.1:18708/"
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
    let mut response = http
        .post(endpoint)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(Bytes::from_owner(request))
        .send()
        .await
        .map_err(|_| AuthError::Transport)?;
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
    while let Some(chunk) = response.chunk().await.map_err(|_| AuthError::Transport)? {
        append(&mut body, &chunk)?;
    }
    let grant = parse_grant(&body)?;
    #[cfg(all(feature = "desktop-tests", debug_assertions))]
    if grant.url.starts_with("ws:") && endpoint_scheme_is_secure {
        return Err(AuthError::Transport);
    }
    Ok(grant)
}

#[cfg(test)]
mod tests {
    use super::*;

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
