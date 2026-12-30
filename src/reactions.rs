use super::*;
use matrix_sdk::ruma::events::{
    reaction::{ReactionEventContent, SyncReactionEvent},
    relation::Annotation,
};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Reaction {
    pub key: String,
    pub count: u64,
    pub mine: bool,
}

fn valid(key: &str) -> bool {
    !key.trim().is_empty()
        && key.len() <= 128
        && !key.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

#[derive(Default)]
pub(super) struct Reactions(HashMap<String, BTreeMap<String, HashSet<String>>>);

impl Reactions {
    pub(super) fn collect(&mut self, event: &AnySyncTimelineEvent) {
        if let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::Reaction(
            SyncReactionEvent::Original(r),
        )) = event
        {
            let annotation = &r.content.relates_to;
            if valid(&annotation.key) {
                self.0
                    .entry(annotation.event_id.to_string())
                    .or_default()
                    .entry(annotation.key.clone())
                    .or_default()
                    .insert(r.sender.to_string());
            }
        }
    }

    pub(super) fn take(&mut self, id: &str, me: &UserId) -> Vec<Reaction> {
        self.0
            .remove(id)
            .unwrap_or_default()
            .into_iter()
            .map(|(key, users)| Reaction {
                key,
                count: users.len() as u64,
                mine: users.contains(me.as_str()),
            })
            .collect()
    }
}

#[uniffi::export]
impl Session {
    pub fn set_reaction(
        &self,
        id: String,
        event_id: String,
        key: String,
        enabled: bool,
    ) -> Result<(), ChatError> {
        if !valid(&key) {
            return Err(ChatError::Reaction);
        }
        let target = EventId::parse(event_id).map_err(|_| ChatError::Reaction)?;
        let room = self.joined(&id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        self.runtime.block_on(async {
            let (event, related) = self.cached_events(&room, &target).await?;
            post(event.event, me).ok_or(ChatError::Reaction)?;
            let annotation = Annotation::new(target, key);
            for event in related {
                if let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::Reaction(
                    SyncReactionEvent::Original(r),
                )) = event.event
                    && r.sender == me
                    && r.content.relates_to.event_id == annotation.event_id
                    && r.content.relates_to.key == annotation.key
                {
                    if enabled {
                        return Ok(());
                    }
                    room.redact(&r.event_id, None, None)
                        .await
                        .map_err(|_| ChatError::Reaction)?;
                }
            }
            if enabled {
                room.send(ReactionEventContent::new(annotation))
                    .await
                    .map_err(|_| ChatError::Reaction)?;
            }
            Ok(())
        })
    }
}

#[uniffi::export]
pub fn reaction_choices() -> Vec<String> {
    ["👍", "❤️", "🔥", "😂", "😮", "😢"]
        .map(String::from)
        .into()
}

#[uniffi::export]
pub fn emoji_choices() -> Vec<String> {
    reaction_choices()
        .into_iter()
        .chain(
            [
                "👏", "🙏", "🎉", "😍", "🤔", "💯", "👌", "🤝", "👀", "😅", "🚀", "👎", "😀", "😃",
                "😄", "😁", "😆", "🤣", "😊", "🙂", "🙃", "😉", "😇", "🥰", "😘", "😋", "😜", "🤪",
                "🥳", "🤩", "😎", "🥹", "🥲", "😏", "😌", "🤗", "🤭", "🫣", "🤫", "🫡", "🧐", "🙄",
                "😬", "😐", "😴", "🤯", "😱", "😳", "🥺", "😭", "😞", "😤", "😡", "🤬", "🤦", "🤷",
                "🤒", "🤢", "🥶", "🥵", "👋", "✋", "✌️", "🤞", "🤟", "🤘", "💪", "🙌", "🫶", "👊",
                "✊", "🫰", "🧡", "💛", "💚", "💙", "💜", "🖤", "🤍", "💔", "💕", "💖", "💋", "💘",
                "🐱", "🐶", "🦊", "🐻", "🐼", "🐸", "🙈", "🦄", "🐝", "🌹", "🌻", "🍀", "☀️", "🌙",
                "⭐", "✨", "🌈", "⚡", "💥", "❄️", "🍕", "☕", "🍻", "🎂", "🎁", "🎈", "🏆", "🎯",
                "💡", "💎", "✅", "❌", "❓", "❗", "⚠️", "🆗",
            ]
            .map(String::from),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counts_people_once_per_key_and_target_and_skips_redactions() {
        let me = UserId::parse("@me:localhost").unwrap();
        let mut reactions = Reactions::default();
        for (i, (sender, target, key)) in [
            ("me", "$a", "❤️"),
            ("me", "$a", "❤️"),
            ("bob", "$a", "❤️"),
            ("bob", "$b", "❤️"),
            ("me", "$a", "\u{202e}hidden"),
            ("bob", "$a", "\n"),
        ]
        .into_iter()
        .enumerate()
        {
            reactions.collect(&serde_json::from_value(json!({
                "type":"m.reaction","event_id":format!("$r{i}"),"sender":format!("@{sender}:localhost"),
                "origin_server_ts":123,"content":{"m.relates_to":{"rel_type":"m.annotation","event_id":target,"key":key}}
            })).unwrap());
        }
        reactions.collect(&serde_json::from_value(json!({
            "type":"m.reaction","event_id":"$gone","sender":"@me:localhost","origin_server_ts":124,
            "content":{},"unsigned":{"redacted_because":{"type":"m.room.redaction","event_id":"$redaction",
            "sender":"@me:localhost","origin_server_ts":125,"content":{"redacts":"$gone"}}}
        })).unwrap());
        assert_eq!(
            reactions.take("$a", &me),
            [Reaction {
                key: "❤️".into(),
                count: 2,
                mine: true
            }]
        );
        assert_eq!(
            reactions.take("$b", &me),
            [Reaction {
                key: "❤️".into(),
                count: 1,
                mine: false
            }]
        );
        assert!(reactions.take("$a", &me).is_empty());
        for invalid in ["", "  ", "\u{202e}a", "a\u{2069}", "a\n"] {
            assert!(!valid(invalid));
        }
        assert!(valid("👨‍👩‍👧"));
        assert!(valid(&"x".repeat(128)));
        assert!(!valid(&"x".repeat(129)));
        assert!(reaction_choices().iter().all(|key| valid(key)));
    }
}
