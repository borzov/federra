use super::*;
use matrix_sdk::{
    config::RequestConfig,
    ruma::api::client::{
        account::deactivate::v3::Request,
        uiaa::{AuthData, AuthType, MatrixUserIdentifier, Password, UserIdentifier},
    },
};

#[derive(uniffi::Object)]
pub struct DeletionChallenge {
    session: Arc<Session>,
    challenge: String,
}

impl Session {
    fn deactivate(&self, auth: Option<AuthData>) -> Result<Option<String>, ChatError> {
        let profile = self.store.saved()?.ok_or(ChatError::Storage)?;
        if Some(&profile.session.meta) != self.client.session_meta() {
            return Err(ChatError::Storage);
        }
        let confirming = auth.is_some();
        let mut request = Request::new();
        request.erase = true;
        request.auth = auth;
        let result = self.runtime.block_on(async {
            self.client
                .send(request)
                .with_request_config(RequestConfig::default().disable_retry())
                .await
        });
        if let Err(error) = result {
            let info = error.as_uiaa_response().ok_or(ChatError::Deactivation)?;
            if confirming {
                return Err(ChatError::DevicePassword);
            }
            if !info
                .flows
                .iter()
                .any(|flow| flow.stages == [AuthType::Password])
            {
                return Err(ChatError::UnsupportedAuth);
            }
            return info
                .session
                .clone()
                .filter(|s| !s.is_empty())
                .map(Some)
                .ok_or(ChatError::Deactivation);
        }
        self.stop_sending();
        if self.store.forget_profile(Some(profile.folder)).is_err() {
            let _ = self
                .runtime
                .block_on(self.owned_records().persist_revocation());
            return Err(ChatError::DeactivationCleanup);
        }
        let _ = self.runtime.block_on(self.client.pause());
        Ok(None)
    }
}

#[uniffi::export]
impl Session {
    /// The server may accept this first request. Always ask for confirmation first.
    pub fn delete_account(self: Arc<Self>) -> Result<Option<Arc<DeletionChallenge>>, ChatError> {
        Ok(self.deactivate(None)?.map(|challenge| {
            Arc::new(DeletionChallenge {
                session: self,
                challenge,
            })
        }))
    }
}

#[uniffi::export]
impl DeletionChallenge {
    pub fn confirm(&self, password: String) -> Result<(), ChatError> {
        if password.is_empty() {
            return Err(ChatError::DevicePassword);
        }
        let user = self.session.client.user_id().ok_or(ChatError::Login)?;
        let mut auth = Password::new(
            UserIdentifier::Matrix(MatrixUserIdentifier::new(user.to_string())),
            password,
        );
        auth.session = Some(self.challenge.clone());
        self.session.deactivate(Some(AuthData::Password(auth)))?;
        Ok(())
    }
}
