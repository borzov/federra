//! Element Call controls media and MatrixRTC membership. The SDK owns the Matrix session.
mod bridge;
mod driver;
mod element;
mod line;
// Native MatrixRTC uses the desktop Swift module only on macOS.
#[cfg(all(any(test, feature = "desktop"), target_os = "macos"))]
pub(crate) mod native;
pub use driver::CallLaunch;
pub(super) use line::Line;
pub use line::{CallInfo, CallPhase};
use matrix_sdk::widget::{
    Capabilities, CapabilitiesProvider, EncryptionSystem, Filter, Intent, MessageLikeEventFilter,
    StateEventFilter, VirtualElementCallWidgetConfig, VirtualElementCallWidgetProperties,
    WidgetSettings,
};

const MEMBERS: &str = "org.matrix.msc3401.call.member";

pub(crate) fn trusted_invite(protection: crate::MessageProtection) -> bool {
    matches!(
        protection,
        crate::MessageProtection::Verified | crate::MessageProtection::Signed
    )
}

// An events override on /createRoom replaces the entire server policy on Synapse.
// Extend the generated policy only on creation. A denied change must not duplicate the room.
pub(crate) async fn enable_group_calls(room: &matrix_sdk::Room) {
    use ruma::{api::client::state::get_state_event_for_key::v3::Request, events::StateEventType};
    let request = Request::new(
        room.room_id().to_owned(),
        StateEventType::RoomPowerLevels,
        String::new(),
    );
    let Ok(response) = room.client().send(request).await else {
        return;
    };
    let Ok(mut content) =
        serde_json::from_str::<serde_json::Value>(response.event_or_content.get())
    else {
        return;
    };
    if let Some(events) = content["events"].as_object_mut()
        && !events.contains_key(MEMBERS)
    {
        events.insert(MEMBERS.into(), serde_json::json!(0));
        let _ = room
            .send_state_event_raw("m.room.power_levels", "", content)
            .await;
    }
}

struct Permissions(String);

impl Permissions {
    fn allows(&self, filter: &Filter, send: bool) -> bool {
        match filter {
            Filter::State(StateEventFilter::WithTypeAndStateKey(kind, key)) if send => {
                kind.to_string() == MEMBERS
                    && [
                        self.0.clone(),
                        format!("_{}", self.0),
                        format!("{}_m.call", self.0),
                        format!("_{}_m.call", self.0),
                    ]
                    .contains(key)
            }
            Filter::State(
                StateEventFilter::WithType(kind) | StateEventFilter::WithTypeAndStateKey(kind, _),
            ) => {
                !send
                    && matches!(
                        kind.to_string().as_str(),
                        MEMBERS
                            | "m.room.create"
                            | "m.room.member"
                            | "m.room.name"
                            | "m.room.encryption"
                            | "io.element.functional_members"
                            | "m.rtc.slot"
                    )
            }
            Filter::ToDevice(f) => matches!(
                f.event_type.to_string().as_str(),
                "io.element.call.encryption_keys" | "m.rtc.encryption_key"
            ),
            Filter::MessageLike(MessageLikeEventFilter::WithType(kind)) => {
                match kind.to_string().as_str() {
                    "m.rtc.notification"
                    | "org.matrix.msc4075.rtc.notification"
                    | "m.call.notify" => send,
                    "m.rtc.decline" | "org.matrix.msc4310.rtc.decline" => !send,
                    "io.element.call.reaction" => true,
                    _ => false,
                }
            }
            _ => false,
        }
    }
}

impl CapabilitiesProvider for Permissions {
    async fn acquire_capabilities(&self, mut requested: Capabilities) -> Capabilities {
        requested.read.retain(|f| self.allows(f, false));
        requested.send.retain(|f| self.allows(f, true));
        requested.download_file = false;
        requested
    }
}

fn settings(
    parent: &str,
    element: &str,
    direct: bool,
    ongoing: bool,
    video: bool,
) -> Result<WidgetSettings, url::ParseError> {
    let intent = match (direct, ongoing, video) {
        (true, true, false) => Intent::JoinExistingDmVoice,
        (true, false, false) => Intent::StartCallDmVoice,
        (true, true, true) => Intent::JoinExistingDm,
        (true, false, true) => Intent::StartCallDm,
        (false, true, _) => Intent::JoinExisting,
        (false, false, _) => Intent::StartCall,
    };
    let settings = WidgetSettings::new_virtual_element_call_widget(
        VirtualElementCallWidgetProperties {
            element_call_url: format!("{element}/room"),
            widget_id: uuid::Uuid::new_v4().to_string(),
            parent_url: Some(parent.into()),
            encryption: EncryptionSystem::PerParticipantKeys,
            ..Default::default()
        },
        VirtualElementCallWidgetConfig {
            intent: Some(intent),
            confine_to_room: Some(true),
            skip_lobby: Some(false),
            app_prompt: Some(false),
            hide_screensharing: Some(false),
            controlled_audio_devices: Some(false),
            ..Default::default()
        },
    )?;
    // SDK 0.21 has no group voice variants, but Element Call supports both intents.
    if !video && !direct {
        let raw = settings
            .raw_url()
            .as_str()
            .replace("intent=start_call", "intent=start_call_voice")
            .replace("intent=join_existing", "intent=join_existing_voice");
        WidgetSettings::new(settings.widget_id().into(), true, &raw)
    } else {
        Ok(settings)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_plaintext_and_changed_sender_invitations() {
        use crate::MessageProtection::*;
        for kind in [
            Plain,
            PlainInEncryptedRoom,
            Undecrypted,
            IdentityChanged,
            Unsigned,
            MismatchedSender,
        ] {
            assert!(!trusted_invite(kind));
        }
        assert!(trusted_invite(Signed) && trusted_invite(Verified));
    }

    #[tokio::test]
    async fn restrict_widget_to_call_and_own_membership() {
        let requested: Capabilities = serde_json::from_value(serde_json::json!([
            "org.matrix.msc2762.receive.event:m.room.message",
            "org.matrix.msc2762.receive.state_event:org.matrix.msc3401.call.member",
            "org.matrix.msc2762.send.state_event:org.matrix.msc3401.call.member#_@a:x_MINE_m.call",
            "org.matrix.msc2762.send.state_event:org.matrix.msc3401.call.member#_@a:x_OTHER_m.call",
            "org.matrix.msc2762.send.event:m.room.message",
            "org.matrix.msc3819.send.to_device:m.rtc.encryption_key",
            "org.matrix.msc3819.send.to_device:m.room_key"
        ]))
        .unwrap();
        let grant = Permissions("@a:x_MINE".into())
            .acquire_capabilities(requested)
            .await;
        assert_eq!(grant.read.len(), 1);
        assert_eq!(grant.send.len(), 2);
        let granted = serde_json::to_string(&grant).unwrap();
        assert!(granted.contains("MINE_m.call") && granted.contains("m.rtc.encryption_key"));
        assert!(!granted.contains("OTHER") && !granted.contains("m.room.message"));
    }

    #[test]
    fn encrypted_voice_does_not_start_video_or_skip_preview() {
        let settings = settings(
            "http://127.0.0.1:9999",
            "http://127.0.0.1:9998",
            true,
            false,
            false,
        )
        .unwrap();
        let url = settings.raw_url();
        assert_eq!(url.origin().ascii_serialization(), "http://127.0.0.1:9998");
        assert_eq!(url.path(), "/room");
        assert!(url.query().is_none());
        let hash = url.fragment().unwrap();
        for expected in [
            "perParticipantE2EE=true",
            "intent=start_call_dm_voice",
            "skipLobby=false",
            "confineToRoom=true",
        ] {
            assert!(hash.contains(expected), "{expected}");
        }
    }
}
