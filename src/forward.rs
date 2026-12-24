use super::*;

impl Session {
    pub(super) fn forward_destination(
        &self,
        from: &Room,
        destination: &str,
        allow_plaintext: bool,
    ) -> Result<Room, ChatError> {
        let to = self.joined(destination)?;
        if from.room_id() == to.room_id()
            || (!allow_plaintext && !to.encryption_state().is_encrypted())
        {
            return Err(ChatError::Forward);
        }
        Ok(to)
    }

    pub(super) async fn cached_events(
        &self,
        room: &Room,
        target: &EventId,
    ) -> Result<(edits::CachedEvent, Vec<edits::CachedEvent>), ChatError> {
        let (cache, _guard) = self
            .client
            .event_cache()
            .ok_or(ChatError::Storage)?
            .room(room.room_id())
            .await
            .map_err(|_| ChatError::Storage)?;
        let (event, relations) = cache
            .find_event_with_relations(target, None)
            .await
            .map_err(|_| ChatError::Storage)?
            .ok_or(ChatError::MissingRoom)?;
        let encrypted = room.encryption_state().is_encrypted();
        let original = edits::CachedEvent::read(&event, encrypted).ok_or(ChatError::Storage)?;
        let blocked = organize::blocked_users(&self.client);
        if blocked.contains(original.event.sender()) {
            return Err(ChatError::MissingRoom);
        }
        Ok((
            original,
            relations
                .iter()
                .filter_map(|r| edits::CachedEvent::read(r, encrypted))
                .filter(|item| !blocked.contains(item.event.sender()))
                .collect(),
        ))
    }
}

#[uniffi::export]
impl Session {
    /// Copy only the confirmed text. Never include a cross-room reference or original sender.
    pub fn forward_text(
        &self,
        source: String,
        event_id: String,
        expected: String,
        destination: String,
        allow_plaintext: bool,
    ) -> Result<String, ChatError> {
        let from = self.joined(&source)?;
        let to = self.forward_destination(&from, &destination, allow_plaintext)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let target = EventId::parse(event_id).map_err(|_| ChatError::Forward)?;
        let (original, related) = self.runtime.block_on(self.cached_events(&from, &target))?;
        let mut edits = edits::Edits::default();
        for event in related {
            edits.cached(event, me);
        }
        let post = edits.cached(original, me).ok_or(ChatError::Forward)?;
        if !post.forwardable || post.body != expected {
            return Err(ChatError::Forward);
        }
        // Preserve the text without notifying people mentioned in the source.
        let mut copy =
            RoomMessageEventContent::text_plain(text::message(expected).ok_or(ChatError::Empty)?);
        copy.mentions = Some(Default::default());
        self.runtime.block_on(outbox::queue_content(&to, copy))
    }
}
