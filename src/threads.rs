use super::*;
use matrix_sdk::ruma::events::relation::Thread;

pub(super) fn links(content: &RoomMessageEventContent) -> (Option<String>, Option<String>) {
    match &content.relates_to {
        Some(Relation::Thread(t)) => {
            let reply = t
                .in_reply_to
                .as_ref()
                .filter(|_| !t.is_falling_back)
                .map(|r| r.event_id.to_string());
            (Some(t.event_id.to_string()), reply)
        }
        Some(Relation::Reply(r)) => (None, Some(r.in_reply_to.event_id.to_string())),
        _ => (None, None),
    }
}

#[uniffi::export]
impl Session {
    /// The root and locally known thread replies in timeline order.
    pub fn thread_history(&self, id: String, root: String) -> Result<Vec<Post>, ChatError> {
        let room = self.joined(&id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let target = EventId::parse(&root).map_err(|_| ChatError::Thread)?;
        let (original, mut related) = self.runtime.block_on(self.cached_events(&room, &target))?;
        // Relations fetched outside the room timeline can lack a room position.
        // Process replacements first even when their timestamp ties the original.
        related.sort_by_key(|event| {
            let edit = matches!(&event.event, AnySyncTimelineEvent::MessageLike(
                AnySyncMessageLikeEvent::RoomMessage(SyncRoomMessageEvent::Original(msg))
            ) if matches!(msg.content.relates_to, Some(Relation::Replacement(_))));
            (edit, event.event.origin_server_ts())
        });
        let mut edits = edits::Edits::default();
        let mut posts: Vec<_> = related
            .into_iter()
            .rev()
            .filter_map(|event| edits.cached(event, me))
            .filter(|item| item.thread_root.as_deref() == Some(root.as_str()))
            .collect();
        let first = edits
            .cached(original, me)
            .filter(|p| p.thread_root.is_none())
            .ok_or(ChatError::Thread)?;
        posts.push(first);
        posts.reverse();
        self.runtime
            .block_on(receipts::thread_counts(&room, me, &mut posts));
        Ok(posts)
    }

    /// Fetch at most one page. Returns whether more history may be available.
    pub fn load_older_replies(&self, id: String, root: String) -> Result<bool, ChatError> {
        let room = self.joined(&id)?;
        let target = EventId::parse(root).map_err(|_| ChatError::Thread)?;
        self.runtime.block_on(async {
            let (cache, _guard) = self
                .client
                .event_cache()
                .ok_or(ChatError::Storage)?
                .thread(room.room_id(), &target)
                .await
                .map_err(|_| ChatError::Storage)?;
            let result = cache
                .pagination()
                .run_backwards_once(timeline::PAGE as u16)
                .await
                .map_err(|_| ChatError::Network)?;
            archive::remember_thread(&self.records(), room.room_id(), &target).await?;
            // The SDK appends the root on the final network page. SQLite may
            // still report a preceding empty chunk and leave reached_start false.
            let has_root = result
                .events
                .iter()
                .any(|e| e.event_id() == Some(target.as_ref()));
            if !result.reached_start && result.events.is_empty() {
                // A repeat request can have every event removed by SDK deduplication.
                let (events, _subscriber) =
                    cache.subscribe().await.map_err(|_| ChatError::Storage)?;
                return Ok(!events.iter().any(|e| e.event_id() == Some(target.as_ref())));
            }
            Ok(!result.reached_start && !has_root)
        })
    }

    pub fn enqueue_thread(
        &self,
        id: String,
        root: String,
        reply_to: Option<String>,
        body: String,
    ) -> Result<String, ChatError> {
        self.enqueue_thread_rich(id, root, reply_to, body, None)
    }
}

#[uniffi::export]
impl Session {
    pub fn enqueue_thread_rich(
        &self,
        id: String,
        root: String,
        reply_to: Option<String>,
        body: String,
        html: Option<String>,
    ) -> Result<String, ChatError> {
        let mut message = outbox::rich_content(body, None, html)?;
        let posts = self.thread_history(id.clone(), root.clone())?;
        let target = EventId::parse(root).map_err(|_| ChatError::Thread)?;
        let thread = if let Some(reply) = reply_to {
            if !posts.iter().any(|p| p.id == reply) {
                return Err(ChatError::Thread);
            }
            Thread::reply(
                target,
                EventId::parse(reply).map_err(|_| ChatError::Thread)?,
            )
        } else {
            let last = posts.last().ok_or(ChatError::Thread)?;
            Thread::plain(
                target,
                EventId::parse(&last.id).map_err(|_| ChatError::Thread)?,
            )
        };
        message.relates_to = Some(Relation::Thread(thread));
        self.runtime
            .block_on(outbox::queue_content(&self.joined(&id)?, message))
    }
}

#[test]
fn fallback_is_not_a_quote_but_explicit_replies_keep_their_target() {
    use matrix_sdk::ruma::event_id;
    let root = event_id!("$root").to_owned();
    let last = event_id!("$last").to_owned();
    let mut message = outbox::content("text".into(), Some(last.to_string())).unwrap();
    assert_eq!(links(&message), (None, Some(last.to_string())));
    message.relates_to = Some(Relation::Thread(Thread::plain(root.clone(), last.clone())));
    assert_eq!(links(&message), (Some(root.to_string()), None));
    message.relates_to = Some(Relation::Thread(Thread::reply(root.clone(), last.clone())));
    assert_eq!(
        links(&message),
        (Some(root.to_string()), Some(last.to_string()))
    );
}
