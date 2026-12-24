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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        for (id, sender, ts, text) in [
            ("$bad", "@other:localhost", 9, "forged"),
            ("$older", "@me:localhost", 4, "older"),
            ("$new", "@me:localhost", 6, "new"),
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
        assert_eq!(item.body, "new");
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
}
