use super::*;
use matrix_sdk::ruma::events::room::pinned_events::RoomPinnedEventsEventContent;

pub(super) async fn allowed(room: &Room, me: &UserId) -> bool {
    matches!(room.get_member_no_sync(me).await, Ok(Some(member)) if member.can_pin_or_unpin_event())
}

#[uniffi::export]
impl Session {
    pub fn set_pinned(&self, id: String, event_id: String, enabled: bool) -> Result<(), ChatError> {
        let room = self.joined(&id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let target = EventId::parse(event_id).map_err(|_| ChatError::Pin)?;
        self.runtime.block_on(async {
            if !allowed(&room, me).await {
                return Err(ChatError::Pin);
            }
            if enabled {
                let (event, _) = self.cached_events(&room, &target).await?;
                post(event.event, me).ok_or(ChatError::Pin)?;
            }
            // Matrix replaces the entire list. Another device may have updated it since /sync.
            let mut pins = room
                .load_pinned_events()
                .await
                .map_err(|_| ChatError::Pin)?
                .unwrap_or_default();
            if pins.contains(&target) == enabled {
                return Ok(());
            }
            if enabled {
                pins.push(target);
            } else {
                pins.retain(|id| id != &target);
            }
            room.send_state_event(RoomPinnedEventsEventContent::new(pins))
                .await
                .map_err(|_| ChatError::Pin)?;
            Ok(())
        })
    }
}

#[derive(uniffi::Record)]
pub struct PinnedPosts {
    pub posts: Vec<Post>,
    pub incomplete: bool,
}

#[uniffi::export]
impl Session {
    /// Load pinned event previews from local cache or the homeserver so older pins remain readable.
    pub fn fetch_pinned_posts(&self, id: String) -> Result<PinnedPosts, ChatError> {
        let room = self.joined(&id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        self.runtime.block_on(async {
            let pins = room
                .load_pinned_events()
                .await
                .ok()
                .flatten()
                .or_else(|| room.pinned_event_ids())
                .unwrap_or_default();
            if pins.is_empty() {
                return Ok(PinnedPosts {
                    posts: Vec::new(),
                    incomplete: false,
                });
            }
            let encrypted = room.encryption_state().is_encrypted();
            let blocked = organize::blocked_users(&self.client);
            let mut result = Vec::new();
            let mut incomplete = false;
            for pin_id in pins.into_iter().rev().take(25) {
                if let Ok((original, related)) = self.cached_events(&room, &pin_id).await {
                    let mut pin_edits = edits::Edits::new(&blocked);
                    for rel in related {
                        pin_edits.cached(rel, me);
                    }
                    if let Some(mut item) = pin_edits.cached(original, me) {
                        item.pinned = true;
                        result.push(item);
                        continue;
                    }
                }
                match room.event(&pin_id, None).await {
                    Ok(event) => {
                        if let Some(original) = edits::CachedEvent::read(&event, encrypted)
                            && !blocked.contains(original.event.sender())
                        {
                            let mut pin_edits = edits::Edits::new(&blocked);
                            if let Some(mut item) = pin_edits.cached(original, me) {
                                item.pinned = true;
                                result.push(item);
                            }
                        }
                    }
                    Err(_) => {
                        incomplete = true;
                    }
                }
            }
            if blocked != organize::blocked_users(&self.client) {
                return Err(ChatError::Cancelled);
            }
            Ok(PinnedPosts {
                posts: result,
                incomplete,
            })
        })
    }
}
