//! Resolve and display the destination before accepting a password.
use super::*;
mod sso;
use matrix_sdk::{
    reqwest::{self, Url},
    ruma::{OwnedUserId, api::client::session::get_login_types::v3::LoginType},
};
#[cfg(feature = "desktop")]
pub use sso::DesktopSso;
pub use sso::SsoLogin;

#[derive(uniffi::Object)]
pub struct LoginTarget {
    pub(super) user: OwnedUserId,
    url: Url,
    password: bool,
    sso: bool,
    #[cfg(feature = "desktop")]
    oidc: bool,
}

#[cfg(test)]
fn parse_server(input: &str) -> Result<Url, ChatError> {
    parse_server_with(input, crate::security::load_danger_zone().https_only())
}

pub(super) fn parse_server_with(input: &str, https_only: bool) -> Result<Url, ChatError> {
    let input = input.trim();
    let (scheme, address) = match input.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => ("https", rest),
        Some((scheme, rest)) if !https_only && scheme.eq_ignore_ascii_case("http") => {
            ("http", rest)
        }
        Some(_) => return Err(ChatError::ServerAddress),
        None => ("https", input),
    };
    let authority = address.split_once('/').map_or(address, |(host, _)| host);
    if authority.is_empty()
        || authority.ends_with(':')
        || address.contains(['@', '?', '#', '\\', '%'])
        || address.chars().any(|c| c.is_control() || c.is_whitespace())
        || address.contains("://")
        || address.split('/').any(|s| matches!(s, "." | ".."))
    {
        return Err(ChatError::ServerAddress);
    }
    let url = Url::parse(&format!("{scheme}://{address}")).map_err(|_| ChatError::ServerAddress)?;
    if url.port() == Some(0) || !url.has_host() {
        return Err(ChatError::ServerAddress);
    }
    if scheme == "http"
        && !match url.host() {
            Some(url::Host::Ipv4(addr)) => addr.is_loopback(),
            Some(url::Host::Ipv6(addr)) => addr.is_loopback(),
            Some(url::Host::Domain("localhost")) => true,
            _ => false,
        }
    {
        return Err(ChatError::ServerAddress);
    }
    Ok(url)
}

fn transport(server: Option<&Url>) -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder();
    // Discovery and HTTPS profiles stay HTTPS-only even with the dev switch on.
    if server.is_some_and(|url| url.scheme() == "http") {
        builder
            .no_proxy()
            .resolve("localhost", ([127, 0, 0, 1], 0).into())
            .redirect(reqwest::redirect::Policy::none())
    } else {
        builder.https_only(true)
    }
}

#[uniffi::export]
pub fn discover_login(account: String, server: String) -> Result<Arc<LoginTarget>, ChatError> {
    let user = UserId::parse(account.trim()).map_err(|_| ChatError::Credentials)?;
    let https_only = crate::security::load_danger_zone().https_only();
    let explicit = if server.trim().is_empty() {
        None
    } else {
        Some(parse_server_with(&server, https_only)?)
    };
    shared_runtime()?.block_on(async {
        let https_only = explicit.as_ref().is_none_or(|url| url.scheme() == "https");
        let http = transport(explicit.as_ref())
            .build()
            .map_err(|_| ChatError::Network)?;
        let builder = Client::builder().http_client(http);
        let client = match explicit {
            Some(url) => builder.homeserver_url(url),
            None => builder.server_name(user.server_name()),
        }
        .build()
        .await
        .map_err(|_| ChatError::Discovery)?;
        let url = client.homeserver();
        if parse_server_with(url.as_str(), https_only)? != url {
            return Err(ChatError::ServerAddress);
        }
        probe(user, client).await.map(Arc::new)
    })
}

async fn probe(user: OwnedUserId, client: Client) -> Result<LoginTarget, ChatError> {
    let auth = client.matrix_auth();
    let login_types = auth.get_login_types();
    #[cfg(feature = "desktop")]
    let (login_types, oidc) = tokio::join!(login_types, async {
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            client.oauth().server_metadata(),
        )
        .await
        .is_ok_and(|result| result.is_ok_and(|m| m.registration_endpoint.is_some()))
    });
    #[cfg(not(feature = "desktop"))]
    let (login_types, oidc) = (login_types.await, false);
    let flows = match login_types {
        Ok(response) => response.flows,
        Err(_) if oidc => Vec::new(),
        Err(_) => return Err(ChatError::Discovery),
    };
    Ok(LoginTarget {
        #[cfg(feature = "desktop")]
        oidc,
        user,
        url: client.homeserver(),
        sso: flows.iter().any(|flow| matches!(flow, LoginType::Sso(_))),
        password: flows
            .iter()
            .any(|flow| matches!(flow, LoginType::Password(_))),
    })
}

pub(super) fn session_builder(
    url: &str,
    danger: crate::security::DangerZoneSettings,
) -> Result<matrix_sdk::ClientBuilder, ChatError> {
    #[cfg(test)]
    let mut danger = danger;
    #[cfg(test)]
    if url.starts_with("http://127.0.0.1:") {
        danger.allow_insecure_http = true;
    }
    session_builder_with(url, danger)
}

pub(super) fn session_builder_with(
    url: &str,
    danger: crate::security::DangerZoneSettings,
) -> Result<matrix_sdk::ClientBuilder, ChatError> {
    let parsed = parse_server_with(url, danger.https_only())?;
    // A 307/308 can otherwise resend the login body to another origin.
    let http = transport(Some(&parsed))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| ChatError::Network)?;
    Ok(backup::client_builder_with(danger)
        .handle_refresh_tokens()
        .http_client(http)
        .homeserver_url(parsed)
        .respect_login_well_known(false))
}

#[uniffi::export]
impl LoginTarget {
    pub fn account(&self) -> String {
        self.user.to_string()
    }
    pub fn server(&self) -> String {
        self.url.to_string()
    }
    pub fn sso_available(&self) -> bool {
        self.sso
    }
    pub fn password_available(&self) -> bool {
        self.password
    }

    pub fn register(&self, password: String, token: String) -> Result<Arc<Session>, ChatError> {
        if !self.password {
            return Err(ChatError::PasswordUnsupported);
        }
        if password.is_empty() {
            return Err(ChatError::RegistrationInput);
        }
        self.authenticate(Credential::Register(&password, token.trim()))
    }

    pub fn sign_in(&self, password: String) -> Result<Arc<Session>, ChatError> {
        if !self.password {
            return Err(ChatError::PasswordUnsupported);
        }
        if password.is_empty() {
            return Err(ChatError::Credentials);
        }
        self.authenticate(Credential::Password(&password))
    }
}

impl LoginTarget {
    #[cfg(feature = "desktop")]
    pub fn oidc_available(&self) -> bool {
        self.oidc
    }

    fn authenticate(&self, credential: Credential<'_>) -> Result<Arc<Session>, ChatError> {
        let store = Store::open()?;
        let runtime = shared_runtime()?;
        let client = runtime.block_on(store.sign_in(self, credential))?;
        Ok(Arc::new(Session {
            drafts: Default::default(),
            feed: Default::default(),
            client,
            runtime,
            store,
        }))
    }
}

#[cfg(test)]
mod tests;
