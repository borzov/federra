use super::*;
use matrix_sdk::{
    room::edit::EditedContent,
    ruma::events::room::message::{MessageType, RoomMessageEventContentWithoutRelation},
};
use std::collections::HashMap;

// History and chat previews scan the cache from newest to oldest.
#[derive(Default)]
pub(super) struct Edits(HashMap<(String, String), Update>);

#[derive(Default, Eq, Ord, PartialEq, PartialOrd)]
struct Update {
    timestamp: u64,
    id: String,
    body: String,
    mentions_me: bool,
    spans: Vec<TextSpan>,
}

impl Edits {
    pub(super) fn project(&mut self, event: AnySyncTimelineEvent, me: &UserId) -> Option<Post> {
        if let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
            SyncRoomMessageEvent::Original(original),
        )) = &event
        {
            if let Some(Relation::Replacement(replacement)) = &original.content.relates_to {
                if let MessageType::Text(text) = &replacement.new_content.msgtype {
                    let key = (
                        replacement.event_id.to_string(),
                        original.sender.to_string(),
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
                    let current = self.0.entry(key).or_default();
                    if update > *current {
                        *current = update;
                    }
                }
                return None;
            }
            if matches!(original.content.msgtype, MessageType::Text(_))
                && !self.0.is_empty()
                && let Some(update) = self
                    .0
                    .remove(&(original.event_id.to_string(), original.sender.to_string()))
            {
                let mut item = post(event, me)?;
                item.body = update.body;
                item.mentions_me = update.mentions_me;
                item.spans = update.spans;
                item.edited = true;
                return Some(item);
            }
        }
        post(event, me)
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
        let target = EventId::parse(event_id).map_err(|_| ChatError::Edit)?;
        let text = text::message(body).ok_or(ChatError::Empty)?;
        let room = self.room(&id)?;
        self.runtime.block_on(async {
            let mentions = outbox::mentions(&text);
            let mut content =
                RoomMessageEventContentWithoutRelation::new(formatting::markdown(text));
            content.mentions = Some(mentions);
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
}
