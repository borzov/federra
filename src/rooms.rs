//! Matrix room creation and invitations.
use super::*;
use matrix_sdk::{
    RoomState,
    ruma::{
        RoomOrAliasId,
        api::client::room::create_room::v3::{Request, RoomPreset},
        events::{InitialStateEvent, room::encryption::RoomEncryptionEventContent},
    },
};

use matrix_sdk::notification_settings::RoomNotificationMode as Mode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Alerts {
    Default,
    All,
    Mentions,
    Silent,
}

impl From<Option<Mode>> for Alerts {
    fn from(mode: Option<Mode>) -> Self {
        match mode {
            None => Self::Default,
            Some(Mode::AllMessages) => Self::All,
            Some(Mode::MentionsAndKeywordsOnly) => Self::Mentions,
            Some(Mode::Mute) => Self::Silent,
        }
    }
}

impl Session {
    pub(super) fn joined(&self, id: &str) -> Result<Room, ChatError> {
        let room = self.room(id)?;
        if room.state() != RoomState::Joined {
            return Err(ChatError::MissingRoom);
        }
        Ok(room)
    }
}

#[uniffi::export]
impl Session {
    pub fn set_favourite(&self, id: String, enabled: bool) -> Result<(), ChatError> {
        let room = self.joined(&id)?;
        self.runtime
            .block_on(room.set_is_favourite(enabled, None))
            .map_err(|_| ChatError::Network)
    }

    pub fn set_alerts(&self, id: String, alerts: Alerts) -> Result<(), ChatError> {
        let room = self.joined(&id)?;
        self.runtime
            .block_on(async {
                let settings = self.client.notification_settings().await;
                let id = room.room_id();
                let mode = match alerts {
                    Alerts::All => Mode::AllMessages,
                    Alerts::Mentions => Mode::MentionsAndKeywordsOnly,
                    Alerts::Silent => Mode::Mute,
                    Alerts::Default => return settings.delete_user_defined_room_rules(id).await,
                };
                settings.set_room_notification_mode(id, mode).await
            })
            .map_err(|_| ChatError::Network)
    }

    /// Open a DM, join by room ID or alias, or create a private encrypted group.
    pub fn start_chat(&self, address: String, group: Option<String>) -> Result<String, ChatError> {
        let address = address.trim();
        if group.is_none()
            && let Some(id) = linked_room(address.to_owned())
        {
            self.joined(&id)?;
            return Ok(id);
        }
        self.runtime.block_on(async {
            let room = if let Some(name) = group {
                let name = name.trim();
                if name.is_empty() {
                    return Err(ChatError::Address);
                }
                let mut request = Request::new();
                request.name = Some(name.to_owned());
                request.preset = Some(RoomPreset::PrivateChat);
                for id in address.split([',', ' ', '\n']).filter(|s| !s.is_empty()) {
                    let user = UserId::parse(id).map_err(|_| ChatError::Address)?;
                    if !request.invite.contains(&user)
                        && Some(user.as_ref()) != self.client.user_id()
                    {
                        request.invite.push(user);
                    }
                }
                request.initial_state.push(
                    InitialStateEvent::with_empty_state_key(
                        RoomEncryptionEventContent::with_recommended_defaults(),
                    )
                    .to_raw_any(),
                );
                self.client.create_room(request).await
            } else if address.starts_with('@') {
                let user = UserId::parse(address).map_err(|_| ChatError::Address)?;
                if let Some(room) = self.client.get_dm_room(&user) {
                    return Ok(room.room_id().to_string());
                }
                self.client.create_dm(&user).await
            } else {
                let id = RoomOrAliasId::parse(address).map_err(|_| ChatError::Address)?;
                return self
                    .client
                    .join_room_by_id_or_alias(&id, &[])
                    .await
                    .map(|room| room.room_id().to_string())
                    .map_err(|error| match error.client_api_error_kind() {
                        Some(ErrorKind::Forbidden) => ChatError::JoinForbidden,
                        Some(ErrorKind::NotFound) => ChatError::MissingRoom,
                        _ => ChatError::Membership,
                    });
            }
            .map_err(|_| ChatError::Membership)?;
            Ok(room.room_id().to_string())
        })
    }

    /// Rejecting an invitation must never make the user leave an already joined room.
    pub fn respond_to_invite(&self, id: String, accept: bool) -> Result<(), ChatError> {
        self.runtime.block_on(async {
            let room = self.room(&id)?;
            if room.state() != RoomState::Invited {
                return Err(ChatError::MissingRoom);
            }
            if accept {
                room.join().await
            } else {
                room.leave().await
            }
            .map_err(|_| ChatError::Membership)
        })
    }
}
