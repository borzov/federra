//! Management of sessions belonging to the signed-in Matrix user.
use super::*;
use matrix_sdk::ruma::{
    OwnedDeviceId,
    api::client::uiaa::{AuthData, AuthType, MatrixUserIdentifier, Password, UserIdentifier},
};

#[derive(Clone, uniffi::Record)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub current: bool,
    pub verified: bool,
    pub last_seen: Option<u64>,
    pub ip: Option<String>,
}

fn device_name(name: Option<&str>) -> String {
    name.map(sanitize_display_text)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| tr("Устройство без названия", "Unnamed device").into())
}

#[test]
fn device_labels_cannot_reorder_text_or_inject_lines() {
    assert_eq!(device_name(Some("phone\u{202e}\nuser")), "phone user");
    assert_eq!(device_name(Some("\u{2067}")), device_name(None));
}

/// The server's challenge and its exact target stay together in Rust.
#[derive(uniffi::Object)]
pub struct DeviceChallenge {
    session: Arc<Session>,
    target: OwnedDeviceId,
    challenge: String,
}

#[uniffi::export]
impl Session {
    pub fn devices(&self) -> Result<Vec<DeviceInfo>, ChatError> {
        let current = self.client.device_id().ok_or(ChatError::Login)?;
        self.runtime.block_on(async {
            let response = self
                .client
                .devices()
                .await
                .map_err(|_| ChatError::Network)?;
            let verified = self.client.encryption().verification_state().get()
                == matrix_sdk::encryption::VerificationState::Verified;
            let known = self
                .client
                .encryption()
                .get_user_devices(self.client.user_id().ok_or(ChatError::Login)?)
                .await
                .ok();
            let mut rows: Vec<_> = response
                .devices
                .into_iter()
                .map(|d| DeviceInfo {
                    verified: if d.device_id.as_str() == current.as_str() {
                        verified
                    } else {
                        known
                            .as_ref()
                            .and_then(|devices| devices.get(&d.device_id))
                            .is_some_and(|device| device.is_verified())
                    },
                    current: d.device_id.as_str() == current.as_str(),
                    id: d.device_id.to_string(),
                    name: device_name(d.display_name.as_deref()),
                    last_seen: d.last_seen_ts.map(|ts| ts.0.into()),
                    ip: d.last_seen_ip,
                })
                .collect();
            rows.sort_by_key(|row| (!row.current, std::cmp::Reverse(row.last_seen)));
            Ok(rows)
        })
    }

    /// Call only after explicit confirmation. Servers can accept the first request.
    pub fn revoke_device(
        self: Arc<Self>,
        id: String,
    ) -> Result<Option<Arc<DeviceChallenge>>, ChatError> {
        if id == self.client.device_id().ok_or(ChatError::Login)?.as_str() {
            return Err(ChatError::CurrentDevice);
        }
        if id.trim().is_empty() {
            return Err(ChatError::Revoke);
        }
        let target: OwnedDeviceId = id.into();
        let result = self.runtime.block_on(async {
            self.client
                .delete_devices(std::slice::from_ref(&target), None)
                .await
        });
        let Err(error) = result else {
            return Ok(None);
        };
        let info = error.as_uiaa_response().ok_or(ChatError::Revoke)?;
        if !info
            .flows
            .iter()
            .any(|flow| flow.stages == [AuthType::Password])
        {
            return Err(ChatError::UnsupportedAuth);
        }
        let challenge = info
            .session
            .clone()
            .filter(|s| !s.is_empty())
            .ok_or(ChatError::Revoke)?;
        Ok(Some(Arc::new(DeviceChallenge {
            session: self,
            target,
            challenge,
        })))
    }
}

#[uniffi::export]
impl DeviceChallenge {
    pub fn confirm(&self, password: String) -> Result<(), ChatError> {
        if password.is_empty() {
            return Err(ChatError::DevicePassword);
        }
        let client = &self.session.client;
        let user = client.user_id().ok_or(ChatError::Login)?;
        let mut auth = Password::new(
            UserIdentifier::Matrix(MatrixUserIdentifier::new(user.to_string())),
            password,
        );
        auth.session = Some(self.challenge.clone());
        self.session.runtime.block_on(async {
            client
                .delete_devices(
                    std::slice::from_ref(&self.target),
                    Some(AuthData::Password(auth)),
                )
                .await
                .map_err(|e| {
                    if e.as_uiaa_response().is_some() {
                        ChatError::DevicePassword
                    } else {
                        ChatError::Revoke
                    }
                })?;
            Ok(())
        })
    }
}
