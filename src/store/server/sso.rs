use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(300);

#[derive(uniffi::Object)]
pub struct SsoLogin {
    target: Arc<LoginTarget>,
    start: String,
    redirect: Url,
    state: String,
    pub(super) deadline: Instant,
    used: AtomicBool,
}

impl SsoLogin {
    async fn new(target: Arc<LoginTarget>, redirect: Url) -> Result<Self, ChatError> {
        if !target.sso {
            return Err(ChatError::Sso);
        }
        let state = Uuid::new_v4().to_string();
        let mut callback = redirect.clone();
        callback.query_pairs_mut().append_pair("state", &state);
        let client = session_builder(target.url.as_str())?
            .build()
            .await
            .map_err(|_| ChatError::Discovery)?;
        let start = client
            .matrix_auth()
            .get_sso_login_url(callback.as_str(), None)
            .await
            .map_err(|_| ChatError::Sso)?;
        Ok(Self {
            target,
            start,
            redirect,
            state,
            deadline: Instant::now() + LIMIT,
            used: AtomicBool::new(false),
        })
    }

    pub(super) fn token(&self, mut callback: Url) -> Result<String, ChatError> {
        let mut state = None;
        let mut token = None;
        for (key, value) in callback.query_pairs() {
            match key.as_ref() {
                "state" if state.is_none() => state = Some(value.into_owned()),
                "loginToken" if token.is_none() => token = Some(value.into_owned()),
                _ => return Err(ChatError::Sso),
            }
        }
        callback.set_query(None);
        let token = token
            .filter(|v| !v.trim().is_empty())
            .ok_or(ChatError::Sso)?;
        if callback != self.redirect
            || state.as_ref() != Some(&self.state)
            || Instant::now() >= self.deadline
            || self.used.swap(true, Ordering::AcqRel)
        {
            return Err(ChatError::Sso);
        }
        Ok(token)
    }
}

#[uniffi::export]
impl LoginTarget {
    pub fn begin_sso(self: Arc<Self>) -> Result<Arc<SsoLogin>, ChatError> {
        let redirect =
            Url::parse("org.element-native.sso://login/complete").map_err(|_| ChatError::Sso)?;
        Runtime::new()
            .map_err(|_| ChatError::Network)?
            .block_on(SsoLogin::new(self, redirect))
            .map(Arc::new)
    }
}

#[uniffi::export]
impl SsoLogin {
    pub fn browser_url(&self) -> String {
        self.start.clone()
    }

    pub fn finish(&self, callback: String) -> Result<Arc<Session>, ChatError> {
        let token = self.token(Url::parse(&callback).map_err(|_| ChatError::Sso)?)?;
        self.target.authenticate(Credential::Token(&token))
    }
}

#[cfg(feature = "desktop")]
use matrix_sdk::utils::local_server::{
    LocalServerBuilder, LocalServerRedirectHandle, LocalServerResponse, LocalServerShutdownHandle,
};

#[cfg(feature = "desktop")]
enum BrowserLogin {
    Sso(SsoLogin),
    Oidc {
        target: Arc<LoginTarget>,
        pending: Box<PendingDevice>,
        store: Store,
        url: Url,
        redirect: Url,
    },
}

#[cfg(feature = "desktop")]
pub struct DesktopSso {
    login: BrowserLogin,
    handle: LocalServerRedirectHandle,
    runtime: Runtime,
    deadline: std::time::SystemTime,
}

#[cfg(feature = "desktop")]
impl DesktopSso {
    pub fn start(target: Arc<LoginTarget>) -> Result<Self, ChatError> {
        Self::listen(target, None)
    }

    pub fn oidc(target: Arc<LoginTarget>) -> Result<Self, ChatError> {
        Self::oidc_with_store(target, Store::open()?)
    }

    pub(super) fn oidc_with_store(
        target: Arc<LoginTarget>,
        store: Store,
    ) -> Result<Self, ChatError> {
        if !target.oidc_available() {
            return Err(ChatError::Sso);
        }
        Self::listen(target, Some(store))
    }

    fn listen(target: Arc<LoginTarget>, store: Option<Store>) -> Result<Self, ChatError> {
        let runtime = Runtime::new().map_err(|_| ChatError::Network)?;
        let (redirect, handle) = runtime
            .block_on(
                LocalServerBuilder::new()
                    .response(LocalServerResponse::PlainText(
                        crate::tr(
                            "Вернитесь в Federra для завершения входа.",
                            "Return to Federra to complete sign-in.",
                        )
                        .into(),
                    ))
                    .spawn(),
            )
            .map_err(|_| ChatError::Sso)?;
        let login = if let Some(store) = store {
            use matrix_sdk::{
                authentication::oauth::registration::{
                    ApplicationType, ClientMetadata, Localized, OAuthGrantType,
                },
                ruma::serde::Raw,
            };
            let pending = Box::new(runtime.block_on(store.prepare(&target))?);
            let mut metadata = ClientMetadata::new(
                ApplicationType::Native,
                vec![OAuthGrantType::AuthorizationCode {
                    redirect_uris: vec![redirect.clone()],
                }],
                Localized::new(
                    Url::parse("https://github.com/borzov/federra").unwrap(),
                    None,
                ),
            );
            metadata.client_name = Some(Localized::new("Federra".to_owned(), None));
            let registration = Raw::new(&metadata).map_err(|_| ChatError::Sso)?;
            let url = runtime
                .block_on(async {
                    pending
                        .client
                        .oauth()
                        .login(redirect.clone(), None, Some(registration.into()), None)
                        .build()
                        .await
                })
                .map_err(|_| ChatError::Sso)?
                .url;
            BrowserLogin::Oidc {
                target,
                pending,
                store,
                url,
                redirect,
            }
        } else {
            BrowserLogin::Sso(runtime.block_on(SsoLogin::new(target, redirect))?)
        };
        Ok(Self {
            login,
            handle,
            runtime,
            deadline: std::time::SystemTime::now() + LIMIT,
        })
    }

    pub fn browser_url(&self) -> &str {
        match &self.login {
            BrowserLogin::Sso(login) => &login.start,
            BrowserLogin::Oidc { url, .. } => url.as_str(),
        }
    }

    pub fn deadline(&self) -> std::time::SystemTime {
        self.deadline
    }

    pub fn cancel_handle(&self) -> LocalServerShutdownHandle {
        self.handle.shutdown_handle()
    }

    pub fn wait(
        self,
    ) -> Result<impl FnOnce() -> Result<Arc<Session>, ChatError> + Send, ChatError> {
        let query = self
            .runtime
            .block_on(async { tokio::time::timeout(LIMIT, async { self.handle.await }).await })
            .map_err(|_| ChatError::Sso)?
            .ok_or(ChatError::Sso)?;
        let runtime = self.runtime;
        Ok(move || {
            if std::time::SystemTime::now() >= self.deadline {
                return Err(ChatError::Sso);
            }
            match self.login {
                BrowserLogin::Sso(login) => {
                    let mut callback = login.redirect.clone();
                    callback.set_query(Some(query.as_ref()));
                    let token = login.token(callback)?;
                    login.target.authenticate(Credential::Token(&token))
                }
                BrowserLogin::Oidc {
                    target,
                    pending,
                    store,
                    mut redirect,
                    ..
                } => {
                    redirect.set_query(Some(query.as_ref()));
                    let client = runtime.block_on(async {
                        let oauth = pending.client.oauth();
                        if oauth.finish_login(redirect.into()).await.is_err() {
                            // The token exchange can succeed before whoami or device setup fails.
                            if pending.client.session_tokens().is_some() {
                                oauth.logout().await.map_err(|_| ChatError::Orphaned)?;
                            }
                            return Err(ChatError::Sso);
                        }
                        pending.finish(&store, &target).await
                    })?;
                    Ok(Arc::new(Session {
                        drafts: Default::default(),
                        feed: Default::default(),
                        client,
                        runtime,
                        store,
                    }))
                }
            }
        })
    }
}
