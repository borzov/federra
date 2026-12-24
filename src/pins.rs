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
