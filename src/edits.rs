use super::*;
use matrix_sdk::deserialized_responses::{
    DeviceLinkProblem, TimelineEvent, TimelineEventKind, VerificationLevel, VerificationState,
};
use matrix_sdk::{
    room::edit::EditedContent,
    ruma::events::room::message::{MessageType, RoomMessageEventContentWithoutRelation},
};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, uniffi::Enum)]
pub enum MessageProtection {
    Plain,
    PlainInEncryptedRoom,
    Undecrypted,
    Verified,
    Signed,
    IdentityChanged,
    Unsigned,
    UnknownDevice,
    InsecureSource,
    MismatchedSender,
}

impl MessageProtection {
    pub(super) fn of(event: &TimelineEvent, encrypted: bool) -> Self {
        match &event.kind {
            TimelineEventKind::PlainText { .. } if encrypted => Self::PlainInEncryptedRoom,
            TimelineEventKind::PlainText { .. } => Self::Plain,
            TimelineEventKind::UnableToDecrypt { .. } => Self::Undecrypted,
            TimelineEventKind::Decrypted(event) => {
                match &event.encryption_info.verification_state {
                    VerificationState::Verified => Self::Verified,
                    VerificationState::Unverified(level) => match level {
                        VerificationLevel::UnverifiedIdentity => Self::Signed,
                        VerificationLevel::VerificationViolation => Self::IdentityChanged,
                        VerificationLevel::UnsignedDevice => Self::Unsigned,
                        VerificationLevel::None(DeviceLinkProblem::MissingDevice) => {
                            Self::UnknownDevice
                        }
                        VerificationLevel::None(DeviceLinkProblem::InsecureSource) => {
                            Self::InsecureSource
                        }
                        VerificationLevel::MismatchedSender => Self::MismatchedSender,
                    },
                }
            }
        }
    }

    pub fn warning(self) -> Option<&'static str> {
        Some(match self {
            Self::Plain | Self::Verified | Self::Signed | Self::Undecrypted => return None,
            Self::PlainInEncryptedRoom => tr::sent_without_encryption(),
            Self::IdentityChanged => tr::sender_s_identity_changed(),
            Self::Unsigned => tr::device_not_signed_by_its_owner(),
            Self::UnknownDevice => tr::unknown_device(),
            Self::InsecureSource => tr::unverified_key_source(),
            Self::MismatchedSender => tr::sender_does_not_match_key_owner(),
        })
    }

    // Element shows the SDK’s grey shield on the event, outside the message text.
    pub fn chat_preview(self, body: &str) -> String {
        if self == Self::InsecureSource {
            body.into()
        } else {
            self.preview(body)
        }
    }

    pub fn preview(self, body: &str) -> String {
        match self.warning() {
            Some(warning) => format!("⚠ {warning} · {body}"),
            None => body.into(),
        }
    }
}

#[uniffi::export]
pub fn message_warning(protection: MessageProtection) -> Option<String> {
    protection.warning().map(str::to_owned)
}

pub(super) struct CachedEvent {
    pub event: AnySyncTimelineEvent,
    pub protection: MessageProtection,
}

impl CachedEvent {
    pub fn read(event: &TimelineEvent, encrypted: bool) -> Option<Self> {
        Some(Self {
            event: event.raw().deserialize().ok()?,
            protection: MessageProtection::of(event, encrypted),
        })
    }
}

// History and chat previews scan the cache from newest to oldest.
#[derive(Default)]
pub(super) struct Edits<'a> {
    updates: HashMap<(String, String, MessageProtection), Update>,
    blocked: Option<&'a std::collections::BTreeSet<ruma::OwnedUserId>>,
}

#[derive(Default, Eq, Ord, PartialEq, PartialOrd)]
struct Update {
    timestamp: u64,
    id: String,
    body: String,
    mentions_me: bool,
    spans: Vec<TextSpan>,
}

impl<'a> Edits<'a> {
    pub(super) fn new(blocked: &'a std::collections::BTreeSet<ruma::OwnedUserId>) -> Self {
        Self {
            blocked: Some(blocked),
            ..Self::default()
        }
    }

    pub(super) fn blocked(&self, user: &UserId) -> bool {
        self.blocked.is_some_and(|ids| ids.contains(user))
    }

    // Server search is restricted to rooms known to be unencrypted.
    pub(super) fn project(&mut self, event: AnySyncTimelineEvent, me: &UserId) -> Option<Post> {
        self.apply(event, me, MessageProtection::Plain)
    }

    pub(super) fn cached(&mut self, item: CachedEvent, me: &UserId) -> Option<Post> {
        self.apply(item.event, me, item.protection)
    }

    pub(super) fn apply(
        &mut self,
        event: AnySyncTimelineEvent,
        me: &UserId,
        protection: MessageProtection,
    ) -> Option<Post> {
        if self.blocked(event.sender()) {
            return None;
        }
        if let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
            SyncRoomMessageEvent::Original(original),
        )) = &event
        {
            if let Some(Relation::Replacement(replacement)) = &original.content.relates_to {
                if let MessageType::Text(text) = &replacement.new_content.msgtype {
                    let key = (
                        replacement.event_id.to_string(),
                        original.sender.to_string(),
                        protection,
                    );
                    let update = Update {
                        timestamp: original.origin_server_ts.0.into(),
                        id: original.event_id.to_string(),
                        body: text.body.clone(),
                        spans: formatting::spans(&replacement.new_content.msgtype),
                        mentions_me: replacement
                            .new_content
                            .mentions
                            .as_ref()
                            .is_some_and(|m| m.user_ids.contains(me)),
                    };
                    let current = self.updates.entry(key).or_default();
                    if update > *current {
                        *current = update;
                    }
                }
                return None;
            }
            if matches!(original.content.msgtype, MessageType::Text(_))
                && !self.updates.is_empty()
                && let Some(update) = self.updates.remove(&(
                    original.event_id.to_string(),
                    original.sender.to_string(),
                    protection,
                ))
            {
                let mut item = post(event, me)?;
                item.protection = protection;
                item.body = if update.spans.iter().any(|span| span.spoiler) {
                    formatting::masked(&update.spans)
                } else {
                    update.body
                };
                item.mentions_me = update.mentions_me;
                item.spans = update.spans;
                item.edited = true;
                return Some(item);
            }
        }
        let mut item = post(event, me)?;
        if !item.undecrypted {
            item.protection = protection;
        }
        Some(item)
    }
}

#[uniffi::export]
impl Session {
    pub fn edit_message(
        &self,
        id: String,
        event_id: String,
        body: String,
    ) -> Result<(), ChatError> {
        self.edit_message_rich(id, event_id, body, None)
    }
}

#[uniffi::export]
impl Session {
    pub fn edit_message_rich(
        &self,
        id: String,
        event_id: String,
        body: String,
        html: Option<String>,
    ) -> Result<(), ChatError> {
        let target = EventId::parse(event_id).map_err(|_| ChatError::Edit)?;
        let text = text::message(body).ok_or(ChatError::Empty)?;
        let room = self.room(&id)?;
        self.runtime.block_on(async {
            let mut content =
                RoomMessageEventContentWithoutRelation::new(formatting::outgoing(text, html)?);
            content.mentions = Some(outbox::mentions(content.msgtype.body()));
            let new = EditedContent::RoomMessage(content);
            let edit = room
                .make_edit_event(&target, new)
                .await
                .map_err(|_| ChatError::Edit)?;
            room.send_queue()
                .send(edit)
                .await
                .map_err(|_| ChatError::Edit)?;
            Ok(())
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct EditVersion {
    pub event_id: String,
    pub timestamp: u64,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct EventInspection {
    pub event_id: String,
    pub room_id: String,
    pub versions: Vec<EditVersion>,
    pub source_json: String,
}

pub(super) fn pretty_event_json(raw: &str) -> String {
    const MAX_BYTES: usize = 65_536;
    let formatted = serde_json::from_str::<serde_json::Value>(raw)
        .ok()
        .and_then(|v| serde_json::to_string_pretty(&v).ok())
        .unwrap_or_else(|| raw.to_owned());
    if formatted.len() <= MAX_BYTES {
        return formatted;
    }
    let mut end = MAX_BYTES;
    while end > 0 && !formatted.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n… (truncated)", &formatted[..end])
}

pub(super) fn collect_edit_versions(
    original: &CachedEvent,
    related: &[CachedEvent],
) -> Vec<EditVersion> {
    let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
        SyncRoomMessageEvent::Original(orig),
    )) = &original.event
    else {
        return Vec::new();
    };
    let MessageType::Text(orig_text) = &orig.content.msgtype else {
        return Vec::new();
    };
    let orig_spans = formatting::spans(&orig.content.msgtype);
    let orig_body = if orig_spans.iter().any(|s| s.spoiler) {
        formatting::masked(&orig_spans)
    } else {
        orig_text.body.clone()
    };
    let mut versions = vec![EditVersion {
        event_id: orig.event_id.to_string(),
        timestamp: orig.origin_server_ts.0.into(),
        body: orig_body,
    }];
    let mut replacements = Vec::new();
    for item in related {
        if item.protection != original.protection {
            continue;
        }
        let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
            SyncRoomMessageEvent::Original(edit),
        )) = &item.event
        else {
            continue;
        };
        if edit.sender != orig.sender {
            continue;
        }
        let Some(Relation::Replacement(rep)) = &edit.content.relates_to else {
            continue;
        };
        if rep.event_id != orig.event_id {
            continue;
        }
        let MessageType::Text(text) = &rep.new_content.msgtype else {
            continue;
        };
        let spans = formatting::spans(&rep.new_content.msgtype);
        let body = if spans.iter().any(|s| s.spoiler) {
            formatting::masked(&spans)
        } else {
            text.body.clone()
        };
        replacements.push(EditVersion {
            event_id: edit.event_id.to_string(),
            timestamp: edit.origin_server_ts.0.into(),
            body,
        });
    }
    replacements.sort_by(|a, b| {
        a.timestamp
            .cmp(&b.timestamp)
            .then(a.event_id.cmp(&b.event_id))
    });
    versions.extend(replacements);
    versions
}

#[uniffi::export]
impl Session {
    pub fn inspect_event(
        &self,
        room_id: String,
        event_id: String,
    ) -> Result<EventInspection, ChatError> {
        let room = self.joined(&room_id)?;
        let target = EventId::parse(&event_id).map_err(|_| ChatError::MissingRoom)?;
        self.runtime.block_on(async {
            let (cache, _guard) = self
                .client
                .event_cache()
                .ok_or(ChatError::Storage)?
                .room(room.room_id())
                .await
                .map_err(|_| ChatError::Storage)?;
            let (event, relations) = cache
                .find_event_with_relations(&target, None)
                .await
                .map_err(|_| ChatError::Storage)?
                .ok_or(ChatError::MissingRoom)?;
            let encrypted = room.encryption_state().is_encrypted();
            let blocked = organize::blocked_users(&self.client);
            let original = CachedEvent::read(&event, encrypted)
                .filter(|item| !blocked.contains(item.event.sender()))
                .ok_or(ChatError::MissingRoom)?;
            let related: Vec<_> = relations
                .iter()
                .filter_map(|r| CachedEvent::read(r, encrypted))
                .filter(|item| !blocked.contains(item.event.sender()))
                .collect();
            let versions = collect_edit_versions(&original, &related);
            let source_json = pretty_event_json(event.raw().json().get());
            Ok(EventInspection {
                event_id,
                room_id,
                versions,
                source_json,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chat_preview_keeps_other_security_warnings_first() {
        use MessageProtection::*;
        for protection in [
            PlainInEncryptedRoom,
            MismatchedSender,
            IdentityChanged,
            Unsigned,
            UnknownDevice,
        ] {
            assert!(protection.chat_preview("message").starts_with("⚠ "));
        }
        assert_eq!(InsecureSource.chat_preview("message"), "message");
        assert!(InsecureSource.preview("message").starts_with("⚠ "));
        assert_eq!(Signed.chat_preview("message"), "message");
        assert_eq!(Verified.chat_preview("message"), "message");
    }

    #[test]
    fn a_replacement_must_match_the_protection_of_its_original() {
        use MessageProtection::*;
        let me = ruma::user_id!("@me:localhost");
        for (original, edit, allowed) in [
            (Verified, PlainInEncryptedRoom, false),
            (PlainInEncryptedRoom, Verified, false),
            (Verified, Signed, false),
            (Signed, Unsigned, false),
            (Signed, Signed, true),
            (Verified, Verified, true),
        ] {
            let mut edits = Edits::default();
            let replacement = serde_json::from_value(json!({
                "type":"m.room.message","event_id":"$edit","sender":me,"origin_server_ts":2,
                "content":{"body":"* changed","msgtype":"m.text",
                    "m.new_content":{"msgtype":"m.text","body":"changed"},
                    "m.relates_to":{"rel_type":"m.replace","event_id":"$original"}}
            }))
            .unwrap();
            assert!(edits.apply(replacement, me, edit).is_none());
            let event = serde_json::from_value(json!({
                "type":"m.room.message","event_id":"$original","sender":me,"origin_server_ts":1,
                "content":{"body":"original","msgtype":"m.text"}
            }))
            .unwrap();
            let item = edits.apply(event, me, original).unwrap();
            assert_eq!(item.protection, original);
            assert_eq!(item.edited, allowed);
            assert_eq!(item.body, if allowed { "changed" } else { "original" });
        }
        assert!(PlainInEncryptedRoom.warning().is_some());
        assert!(Plain.warning().is_none());
        assert!(Signed.warning().is_none());
    }

    #[test]
    fn only_latest_text_edit_from_original_sender_changes_the_post() {
        let me = UserId::parse("@me:localhost").unwrap();
        let mut edits = Edits::default();
        let latest = "[Анна](https://matrix.to/#/@a:test)давай";
        for (id, sender, ts, text) in [
            ("$bad", "@other:localhost", 9, "forged"),
            ("$older", "@me:localhost", 4, "older"),
            ("$new", "@me:localhost", 6, latest),
            ("$late", "@me:localhost", 5, "late"),
        ] {
            let event = serde_json::from_value(json!({
                "type":"m.room.message","event_id":id,"sender":sender,"origin_server_ts":ts,
                "content":{"body":"* fallback","msgtype":"m.text",
                    "m.new_content":{"msgtype":"m.text","body":text},
                    "m.relates_to":{"rel_type":"m.replace","event_id":"$original"}}
            }))
            .unwrap();
            assert!(edits.project(event, &me).is_none());
        }
        let event=serde_json::from_value(json!({
            "type":"m.room.message","event_id":"$original","sender":"@me:localhost","origin_server_ts":1,
            "content":{"body":"before","msgtype":"m.text","m.relates_to":{"m.in_reply_to":{"event_id":"$reply"}}}
        })).unwrap();
        let item = edits.project(event, &me).unwrap();
        assert_eq!(item.body, latest);
        assert_eq!(item.preview_text(), "Анна давай");
        assert!(item.edited && item.editable);
        assert_eq!(item.reply_to.as_deref(), Some("$reply"));
        assert_eq!(item.timestamp, 1);
    }

    #[test]
    fn edited_spoilers_are_hidden_even_when_the_sender_left_plain_text() {
        let me = UserId::parse("@me:localhost").unwrap();
        let mut edits = Edits::default();
        let edit = serde_json::from_value(json!({
            "type":"m.room.message","event_id":"$edit","sender":me,"origin_server_ts":2,
            "content":{"body":"* secret","msgtype":"m.text",
                "m.new_content":{"msgtype":"m.text","body":"secret","format":"org.matrix.custom.html",
                    "formatted_body":"<span data-mx-spoiler>secret</span>"},
                "m.relates_to":{"rel_type":"m.replace","event_id":"$original"}}
        })).unwrap();
        assert!(edits.project(edit, &me).is_none());
        let original = serde_json::from_value(json!({
            "type":"m.room.message","event_id":"$original","sender":me,"origin_server_ts":1,
            "content":{"body":"before","msgtype":"m.text"}
        }))
        .unwrap();
        let post = edits.project(original, &me).unwrap();
        assert!(!post.body.contains("secret"));
        assert!(
            post.spans
                .iter()
                .any(|span| span.spoiler && span.text == "secret")
        );
    }

    #[test]
    fn collect_edit_versions_enforces_sender_and_protection_and_orders_chronologically() {
        let original = CachedEvent {
            event: serde_json::from_value(json!({
                "type":"m.room.message","event_id":"$orig","sender":"@alice:localhost","origin_server_ts":10,
                "content":{"body":"v1","msgtype":"m.text"}
            }))
            .unwrap(),
            protection: MessageProtection::Verified,
        };
        let related = vec![
            CachedEvent {
                event: serde_json::from_value(json!({
                    "type":"m.room.message","event_id":"$e3","sender":"@alice:localhost","origin_server_ts":30,
                    "content":{"body":"* v3","msgtype":"m.text",
                        "m.new_content":{"msgtype":"m.text","body":"v3"},
                        "m.relates_to":{"rel_type":"m.replace","event_id":"$orig"}}
                }))
                .unwrap(),
                protection: MessageProtection::Verified,
            },
            CachedEvent {
                event: serde_json::from_value(json!({
                    "type":"m.room.message","event_id":"$e2","sender":"@alice:localhost","origin_server_ts":20,
                    "content":{"body":"* v2","msgtype":"m.text",
                        "m.new_content":{"msgtype":"m.text","body":"v2"},
                        "m.relates_to":{"rel_type":"m.replace","event_id":"$orig"}}
                }))
                .unwrap(),
                protection: MessageProtection::Verified,
            },
            CachedEvent {
                event: serde_json::from_value(json!({
                    "type":"m.room.message","event_id":"$spoof","sender":"@mallory:localhost","origin_server_ts":25,
                    "content":{"body":"* spoof","msgtype":"m.text",
                        "m.new_content":{"msgtype":"m.text","body":"spoof"},
                        "m.relates_to":{"rel_type":"m.replace","event_id":"$orig"}}
                }))
                .unwrap(),
                protection: MessageProtection::Verified,
            },
            CachedEvent {
                event: serde_json::from_value(json!({
                    "type":"m.room.message","event_id":"$downgrade","sender":"@alice:localhost","origin_server_ts":40,
                    "content":{"body":"* downgrade","msgtype":"m.text",
                        "m.new_content":{"msgtype":"m.text","body":"downgrade"},
                        "m.relates_to":{"rel_type":"m.replace","event_id":"$orig"}}
                }))
                .unwrap(),
                protection: MessageProtection::Unsigned,
            },
        ];
        let versions = collect_edit_versions(&original, &related);
        let bodies: Vec<_> = versions.iter().map(|v| v.body.as_str()).collect();
        assert_eq!(bodies, vec!["v1", "v2", "v3"]);
    }

    #[test]
    fn pretty_event_json_formats_and_truncates_safely() {
        let formatted = pretty_event_json(r#"{"type":"m.room.message","event_id":"$1"}"#);
        assert!(formatted.contains("\n"));
        assert!(formatted.contains("\"event_id\": \"$1\""));
        let huge = format!(r#"{{"body":"{}"}}"#, "я".repeat(40_000));
        let truncated = pretty_event_json(&huge);
        assert!(truncated.ends_with("… (truncated)"));
        assert!(truncated.len() < 66_000);
    }
}
