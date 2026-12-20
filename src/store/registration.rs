use super::*;
use matrix_sdk::ruma::api::client::{
    account::register::v3::Request,
    uiaa::{AuthData, AuthType, Dummy, RegistrationToken},
};

impl Credential<'_> {
    pub(super) async fn login(
        self,
        client: &Client,
        target: &LoginTarget,
    ) -> Result<(), ChatError> {
        let auth = client.matrix_auth();
        let name = target.user.localpart();
        let (login, error) = match self {
            Self::Register(password, token) => {
                return register(client, name, password, token).await;
            }
            Self::Password(password) => (auth.login_username(name, password), ChatError::Login),
            Self::Token(token) => (auth.login_token(token), ChatError::Sso),
        };
        login
            .request_refresh_token()
            .initial_device_display_name("Federra")
            .send()
            .await
            .map_err(|_| error)?;
        Ok(())
    }
}

async fn register(
    client: &Client,
    name: &str,
    password: &str,
    token: &str,
) -> Result<(), ChatError> {
    let mut request = Request::new();
    request.username = Some(name.to_owned());
    request.password = Some(password.to_owned());
    request.initial_device_display_name = Some("Federra".into());
    request.refresh_token = true;
    let mut session = None;
    let mut attempted = Vec::new();
    loop {
        let error = match client.matrix_auth().register(request.clone()).await {
            Ok(_) if client.user_id().is_some() => return Ok(()),
            Ok(_) => return Err(ChatError::Registration),
            Err(error) => error,
        };
        let Some(info) = error.as_uiaa_response() else {
            return Err(match error.client_api_error_kind() {
                Some(ErrorKind::UserInUse) => ChatError::NameTaken,
                Some(ErrorKind::InvalidUsername | ErrorKind::WeakPassword) => {
                    ChatError::RegistrationInput
                }
                Some(ErrorKind::Forbidden) => ChatError::RegistrationUnsupported,
                _ => ChatError::Registration,
            });
        };
        let current = info.session.clone().ok_or(ChatError::Registration)?;
        if session.as_ref().is_some_and(|s| s != &current) || info.auth_error.is_some() {
            return Err(if attempted.contains(&AuthType::RegistrationToken) {
                ChatError::RegistrationToken
            } else {
                ChatError::Registration
            });
        }
        session = Some(current);
        // Never accept terms or third-party challenges on behalf of the user.
        let stage = info
            .flows
            .iter()
            .filter(|flow| {
                flow.stages
                    .iter()
                    .all(|s| matches!(s, AuthType::Dummy | AuthType::RegistrationToken))
            })
            .min_by_key(|flow| flow.stages.contains(&AuthType::RegistrationToken))
            .and_then(|flow| flow.stages.iter().find(|s| !info.completed.contains(s)))
            .ok_or(ChatError::RegistrationUnsupported)?;
        if attempted.contains(stage) {
            return Err(ChatError::Registration);
        }
        attempted.push(stage.clone());
        request.auth = Some(match stage {
            AuthType::Dummy => {
                let mut auth = Dummy::new();
                auth.session = session.clone();
                AuthData::Dummy(auth)
            }
            AuthType::RegistrationToken => {
                if token.is_empty() {
                    return Err(ChatError::RegistrationToken);
                }
                let mut auth = RegistrationToken::new(token.to_owned());
                auth.session = session.clone();
                AuthData::RegistrationToken(auth)
            }
            _ => return Err(ChatError::RegistrationUnsupported),
        });
    }
}
