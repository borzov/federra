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
    pub fn set_unread(&self, id: String, unread: bool) -> Result<(), ChatError> {
        let room = self.joined(&id)?;
        let result = self
            .runtime
            .block_on(room.set_unread_flag(unread))
            .map_err(|_| ChatError::Network);
        if result.is_ok() {
            self.invalidate_room(&id);
        }
        result
    }

    pub fn set_favourite(&self, id: String, enabled: bool) -> Result<(), ChatError> {
        let room = self.joined(&id)?;
        self.runtime
            .block_on(room.set_is_favourite(enabled, None))
            .map_err(|_| ChatError::Network)
    }

    pub fn set_alerts(&self, id: String, alerts: Alerts) -> Result<(), ChatError> {
        let room = self.joined(&id)?;
        let result = self
            .runtime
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
            .map_err(|_| ChatError::Network);
        if result.is_ok() {
            self.invalidate_room(&id);
        }
        result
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
                let created = self.client.create_room(request).await;
                if let Ok(room) = &created {
                    crate::calls::enable_group_calls(room).await;
                }
                created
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
        let result = self.runtime.block_on(async {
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
        });
        if result.is_ok() {
            self.invalidate_room(&id);
        }
        result
    }
}

#[uniffi::export]
pub fn room_matches_filter(
    filter: u32,
    invited: bool,
    space: bool,
    archived: bool,
    direct: bool,
    unread: u64,
    favourite: bool,
) -> bool {
    (invited || (!space && !archived))
        && match filter {
            1 => direct,
            2 => !direct,
            3 => unread > 0,
            4 => favourite,
            _ => true,
        }
}

#[test]
fn room_filter_visibility() {
    for (invited, space, archived, direct, unread, favourite, tabs) in [
        (false, false, false, true, 0, false, "01"),
        (false, false, false, false, 1, true, "0234"),
        (false, false, true, false, 1, true, ""),
        (false, true, false, false, 0, false, ""),
        (true, true, false, false, 0, false, "02"),
        (true, false, true, true, 0, true, "014"),
    ] {
        for filter in [0, 1, 2, 3, 4, 99] {
            let expected = tabs.contains(if filter > 4 {
                '0'
            } else {
                char::from_digit(filter, 10).unwrap()
            });
            assert_eq!(
                room_matches_filter(filter, invited, space, archived, direct, unread, favourite),
                expected
            );
        }
    }
}

#[uniffi::export]
pub fn room_title_matches(title: &str, query: &str) -> bool {
    use unicode_normalization::UnicodeNormalization;
    let query = query.trim();
    query.is_empty()
        || title
            .nfc()
            .collect::<String>()
            .to_lowercase()
            .contains(&query.nfc().collect::<String>().to_lowercase())
}

#[test]
fn room_search_examples() {
    for (name, query, yes) in [
        ("Чат", "  ЧАТ ", true),
        ("Чат", "  ", true),
        ("Ёж", "еж", false),
        ("Ёж", "е\u{308}ж", true),
        ("Café", "CAFE\u{301}", true),
        ("Room", "oo", true),
    ] {
        assert_eq!(room_title_matches(name, query), yes);
    }
}

#[cfg(all(feature = "desktop", target_os = "macos"))]
impl Session {
    pub fn room_sound(&self, id: &str) -> Result<Option<(uuid::Uuid, String)>, ChatError> {
        let room = self.joined(id)?;
        let key = format!("notification.sound.{}", room.room_id());
        let Some(bytes) = self.runtime.block_on(self.records().read(key.as_bytes()))? else {
            return Ok(None);
        };
        serde_json::from_slice(&bytes).map_err(|_| ChatError::Storage)
    }

    pub fn set_room_sound(
        &self,
        id: &str,
        value: Option<(uuid::Uuid, String)>,
    ) -> Result<(), ChatError> {
        let room = self.joined(id)?;
        let key = format!("notification.sound.{}", room.room_id());
        let bytes = serde_json::to_vec(&value).map_err(|_| ChatError::Storage)?;
        self.runtime
            .block_on(self.records().write(key.as_bytes(), &bytes))
    }
}
