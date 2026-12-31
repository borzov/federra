//! Room history lives in the SDK event cache shared by sync, SQLite and pagination.
use super::*;
use matrix_sdk::{
    RoomState,
    event_cache::{PaginationStatus, RoomEventCache},
};
use std::sync::atomic::{AtomicUsize, Ordering};

pub(super) const PAGE: usize = 50;

#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum SystemEvent {
    Membership { target: Option<String> },
    Call,
}

// Only project invitations from history. Reading the cache must never ring or notify.
#[allow(deprecated)] // Older clients sent m.call.notify before m.rtc.notification.
fn system_post(
    event: &AnySyncTimelineEvent,
    me: &UserId,
    protection: MessageProtection,
    edits: &edits::Edits<'_>,
) -> Option<Post> {
    use ruma::events::{
        AnySyncMessageLikeEvent as Message,
        AnySyncStateEvent::RoomMember,
        AnySyncTimelineEvent::{MessageLike, State},
        room::member::MembershipChange as Change,
        rtc::notification::{CallIntent, NotificationType},
    };

    let addressed_elsewhere = |m: &ruma::events::Mentions| {
        event.sender() != me && !m.room && !m.user_ids.is_empty() && !m.user_ids.contains(me)
    };
    let label = match event {
        State(RoomMember(member)) => {
            let member = member.as_original()?;
            if edits.blocked(&member.state_key) {
                return None;
            }
            let action = match member.membership_change() {
                Change::Invited | Change::KnockAccepted => tr::history_invited(),
                Change::Joined | Change::InvitationAccepted => tr::history_joined(),
                Change::Left => tr::history_left(),
                // A paginated leave without prev_content cannot distinguish a kick from a withdrawn invite.
                Change::None
                    if member.prev_content().is_none()
                        && member.content.membership
                            == ruma::events::room::member::MembershipState::Leave =>
                {
                    tr::history_departure()
                }
                Change::Kicked => tr::history_kicked(),
                Change::Banned | Change::KickedAndBanned => tr::history_banned(),
                Change::Unbanned => tr::history_unbanned(),
                Change::InvitationRejected => tr::history_declined(),
                Change::InvitationRevoked => tr::history_revoked(),
                _ => return None,
            };
            let target = (member.sender != member.state_key).then(|| member.state_key.to_string());
            return Some(Post {
                system: Some(SystemEvent::Membership { target }),
                body: action.into(),
                ..Post::new(event, me)
            });
        }
        MessageLike(Message::RtcNotification(notification)) => {
            let content = &notification.as_original()?.content;
            if content.notification_type != NotificationType::Ring
                || content.mentions.as_ref().is_some_and(addressed_elsewhere)
            {
                return None;
            }
            match content.call_intent {
                Some(CallIntent::Video) => tr::video_call(),
                Some(CallIntent::Audio) => tr::voice_call(),
                _ => tr::room_call(),
            }
        }
        MessageLike(Message::CallNotify(notification)) => {
            let content = &notification.as_original()?.content;
            if content.notify_type != NotificationType::Ring
                || addressed_elsewhere(&content.mentions)
            {
                return None;
            }
            tr::room_call()
        }
        MessageLike(Message::CallInvite(invite)) => {
            let content = &invite.as_original()?.content;
            if event.sender() != me && content.invitee.as_deref().is_some_and(|id| id != me) {
                return None;
            }
            let sdp = &content.offer.sdp;
            if sdp.lines().any(|line| line.starts_with("m=video ")) {
                tr::video_call()
            } else if sdp.lines().any(|line| line.starts_with("m=audio ")) {
                tr::voice_call()
            } else {
                tr::room_call()
            }
        }
        _ => return None,
    };
    Some(Post {
        system: Some(SystemEvent::Call),
        body: label.into(),
        protection,
        ..Post::new(event, me)
    })
}

// The homeserver can count encrypted hangups as new messages. Keep their
// exact IDs for receipts without showing a second row for the same call.
fn call_end(event: &AnySyncTimelineEvent) -> bool {
    matches!(event, AnySyncTimelineEvent::MessageLike(_))
        && !event.is_redacted()
        && matches!(
            event.event_type().to_string().as_str(),
            "org.federra.rtc.leave" | "m.rtc.decline" | "m.call.hangup" | "m.call.reject"
        )
}

pub(super) fn call_receipt(event: &AnySyncTimelineEvent, me: &UserId) -> bool {
    matches!(event, AnySyncTimelineEvent::MessageLike(_))
        && (call_end(event)
            || system_post(
                event,
                me,
                MessageProtection::Plain,
                &edits::Edits::default(),
            )
            .is_some())
}

#[derive(Default, uniffi::Record)]
pub struct RoomPeople {
    /// Each outgoing post's reader_count selects its prefix, newest receipts first.
    pub readers: Vec<String>,
    /// Group activity also includes people who wrote later without a public receipt.
    pub activity: Vec<String>,
    pub names: std::collections::HashMap<String, String>,
    pub joined: u64,
    pub direct_peer: Option<String>,
    pub online: Option<u64>,
    pub trust: crate::security::RoomTrust,
    pub send_help: Option<String>,
}

#[derive(uniffi::Record)]
pub struct History {
    pub people: RoomPeople,
    pub posts: Vec<Post>,
    pub first_unread: Option<String>,
    pub call_end: Option<String>,
    pub pending: Vec<PendingMessage>,
    pub has_older: bool,
    pub can_pin: bool,
    pub pin_count: u64,
    pub pinned_ids: Vec<String>,
    pub pinned_posts: Vec<Post>,
    pub pinned_remote: Vec<String>,
}

#[derive(uniffi::Object)]
pub struct Timeline {
    pub(super) session: Arc<Session>,
    pub(super) room: String,
    limit: AtomicUsize,
}

#[uniffi::export]
impl Timeline {
    #[uniffi::constructor]
    pub fn new(session: Arc<Session>, room: String) -> Arc<Self> {
        Arc::new(Self {
            session,
            room,
            limit: AtomicUsize::new(PAGE),
        })
    }

    /// Reading the current view never waits for a network request.
    pub fn load(&self, older: bool) -> Result<History, ChatError> {
        self.load_anchored(older, None)
    }

    /// Keep a reader's place when arrivals push it outside the current page.
    pub fn load_anchored(&self, older: bool, anchor: Option<String>) -> Result<History, ChatError> {
        self.load_with_transactions(older, anchor)
            .map(|(page, _)| page)
    }
}

impl Timeline {
    /// Match local echoes to events without comparing potentially identical message text.
    pub fn load_with_transactions(
        &self,
        older: bool,
        anchor: Option<String>,
    ) -> Result<(History, std::collections::HashMap<String, String>), ChatError> {
        let limit = self.limit.load(Ordering::Relaxed);
        let mut delivered = std::collections::HashMap::new();
        let mut page = self.session.runtime.block_on(read(
            &self.session.client,
            &self.room,
            limit,
            older,
            anchor.as_deref(),
            &mut delivered,
        ))?;
        let room = self.session.room(&self.room)?;
        let ((), pending) = self.session.runtime.block_on(async {
            tokio::join!(
                self.people(&room, &page.posts, &mut page.people),
                outbox::pending(&room)
            )
        });
        for post in &mut page.posts {
            if let Some(SystemEvent::Membership { target: Some(id) }) = &post.system
                && let Some(name) = page.people.names.get(id)
            {
                post.body = format!("{} · {name}", post.body);
            }
        }
        page.pending = pending?;
        page.pending
            .retain(|item| !delivered.contains_key(&item.id));
        if older {
            self.limit.fetch_max(page.posts.len(), Ordering::Relaxed);
        }
        Ok((page, delivered))
    }
}

pub(super) async fn read(
    client: &Client,
    id: &str,
    limit: usize,
    older: bool,
    anchor: Option<&str>,
    delivered: &mut std::collections::HashMap<String, String>,
) -> Result<History, ChatError> {
    let me = client.user_id().ok_or(ChatError::Login)?;
    let id = RoomId::parse(id).map_err(|_| ChatError::MissingRoom)?;
    let room = client
        .get_room(&id)
        .filter(|r| r.state() == RoomState::Joined)
        .ok_or(ChatError::MissingRoom)?;
    let (cache, _guard) = client
        .event_cache()
        .ok_or(ChatError::Storage)?
        .room(&id)
        .await
        .map_err(|_| ChatError::Storage)?;
    let extra = if older { PAGE } else { 0 };
    let (page, visible) = snapshot(&cache, &room, me, limit, anchor, extra, delivered).await?;
    if older && page.posts.len() <= visible && page.has_older {
        cache
            .pagination()
            .run_backwards_once(PAGE as u16)
            .await
            .map_err(|_| ChatError::Network)?;
        delivered.clear();
        return Ok(snapshot(&cache, &room, me, limit, anchor, extra, delivered)
            .await?
            .0);
    }
    Ok(page)
}

async fn snapshot(
    cache: &RoomEventCache,
    room: &Room,
    me: &UserId,
    mut limit: usize,
    anchor: Option<&str>,
    extra: usize,
    delivered: &mut std::collections::HashMap<String, String>,
) -> Result<(History, usize), ChatError> {
    // Look up only IDs first. A missing anchor must not materialize the whole room.
    let mut keep: usize = 0;
    if let Some(id) = anchor {
        let mut depth = 0;
        keep = cache
            .rfind_map_event_in_memory_by(|event| {
                depth += 1;
                (event.event_id()?.as_str() == id).then_some(depth)
            })
            .await
            .map_err(|_| ChatError::Storage)?
            .unwrap_or(0);
    }
    let pinned_ids = room.pinned_event_ids().unwrap_or_default();
    let pinned: std::collections::HashSet<_> = pinned_ids.iter().cloned().collect();
    let mut posts = Vec::new();
    let blocked = organize::blocked_users(&room.client());
    let mut edits = edits::Edits::new(&blocked);
    let mut own = Vec::new();
    for thread in [
        ruma::events::receipt::ReceiptThread::Unthreaded,
        ruma::events::receipt::ReceiptThread::Main,
    ] {
        own.extend(receipts::own_receipts(room, me, thread).await);
    }
    let mut newer = None;
    let mut trailing_end = None;
    let mut at_tail = true;
    let mut receipts = receipts::Boundaries::load(room, me).await;
    let mut polls = polls::Polls::default();
    let mut reactions = reactions::Reactions::default();
    // Sync can include the creation event before the SDK has paginated.
    let more_cached = cache
        .rfind_map_event_in_memory_by(|event| {
            let required = keep > 0;
            keep = keep.saturating_sub(1);
            let id = event.event_id()?;
            if newer.is_none() && own.iter().any(|receipt| receipt.as_str() == id.as_str()) {
                newer = Some(posts.len());
            }
            receipts.record(id, posts.len());
            let edits::CachedEvent { event, protection } =
                edits::CachedEvent::read(event, room.encryption_state().is_encrypted())?;
            if matches!(
                event,
                AnySyncTimelineEvent::State(ruma::events::AnySyncStateEvent::RoomCreate(_))
            ) {
                return Some(false);
            }
            if edits.blocked(event.sender()) {
                return None;
            }
            if at_tail && call_end(&event) {
                trailing_end = Some(id.to_string());
                at_tail = false;
            }
            reactions.collect(&event);
            polls.collect(&event);
            let is_pinned = pinned.contains(event.event_id());
            let transaction = event.transaction_id().map(ToString::to_string);
            let item = if let Some(item) = system_post(&event, me, protection, &edits) {
                item
            } else {
                let mut item = edits.apply(event, me, protection)?;
                polls.apply(&mut item, me);
                item.pinned = is_pinned;
                item.reactions = reactions.take(&item.id, me);
                item
            };
            if !matches!(item.system, Some(SystemEvent::Membership { .. })) {
                at_tail = false;
            }
            if required {
                limit = limit.max(posts.len() + 1);
            }
            if posts.len() >= limit + extra {
                return Some(true);
            }
            // Sync may arrive before the send response removes the local echo.
            if item.mine
                && item.system.is_none()
                && let Some(id) = transaction
            {
                delivered.insert(id, item.id.clone());
            }
            posts.push(item);
            None
        })
        .await
        .map_err(|_| ChatError::Storage)?;
    let (readers, activity) = receipts.apply(room, me, &mut posts).await;
    let first_unread = newer.and_then(|count| {
        posts[..count]
            .iter()
            .rev()
            .find(|p| p.system.is_none() && !p.mine && p.thread_root.is_none())
            .map(|p| p.id.clone())
    });
    posts.reverse();
    receipts::thread_counts(room, me, &mut posts).await;
    let mut pinned_posts = Vec::new();
    let mut pinned_remote = Vec::new();
    if !pinned_ids.is_empty() {
        let encrypted = room.encryption_state().is_encrypted();
        for pin_id in pinned_ids.iter().rev().take(25) {
            if posts.iter().any(|p| p.id == pin_id.as_str()) {
                continue;
            }
            match cache.find_event_with_relations(pin_id, None).await {
                Ok(Some((event, relations))) => {
                    if let Some(original) = edits::CachedEvent::read(&event, encrypted)
                        && !blocked.contains(original.event.sender())
                    {
                        let mut pin_edits = edits::Edits::new(&blocked);
                        for rel in relations {
                            if let Some(rel) = edits::CachedEvent::read(&rel, encrypted) {
                                pin_edits.cached(rel, me);
                            }
                        }
                        if let Some(mut item) = pin_edits.cached(original, me) {
                            item.pinned = true;
                            pinned_posts.push(item);
                        }
                    }
                }
                Ok(None) | Err(_) => {
                    pinned_remote.push(pin_id.to_string());
                }
            }
        }
    }
    let has_older = more_cached.unwrap_or_else(|| {
        !matches!(
            cache.pagination().status().get(),
            PaginationStatus::Idle {
                hit_timeline_start: true
            }
        )
    });
    Ok((
        History {
            people: RoomPeople {
                readers,
                activity,
                ..Default::default()
            },
            first_unread,
            call_end: trailing_end,
            posts,
            has_older,
            can_pin: pins::allowed(room, me).await,
            pin_count: pinned.len() as u64,
            pinned_ids: pinned_ids.iter().map(ToString::to_string).collect(),
            pinned_posts,
            pinned_remote,
            pending: Vec::new(),
        },
        limit,
    ))
}

impl Timeline {
    async fn people(&self, room: &Room, posts: &[Post], people: &mut RoomPeople) {
        people.joined = room.joined_members_count();
        let targets = room.direct_targets();
        if people.joined == 2
            && targets.len() == 1
            && let Some(peer) = targets.iter().next().and_then(|target| target.as_user_id())
            && Some(peer) != self.session.client.user_id()
            && let Ok(Some(member)) = room.get_member_no_sync(peer).await
            && *member.membership() == ruma::events::room::member::MembershipState::Join
        {
            people.direct_peer = Some(peer.to_string());
        }
        (people.trust, people.send_help) = tokio::join!(
            crate::security::inspect_room_trust(&self.session, room),
            outbox::readiness(&self.session, room)
        );
        let senders = posts.iter().map(|post| &post.sender);
        let targets = posts.iter().filter_map(|post| match &post.system {
            Some(SystemEvent::Membership { target }) => target.as_ref(),
            _ => None,
        });
        let readers = people.readers.iter();
        for id in senders.chain(targets).chain(readers) {
            if people.names.contains_key(id) {
                continue;
            }
            let Ok(user) = <&UserId>::try_from(id.as_str()) else {
                continue;
            };
            let name = match room.get_member_no_sync(user).await {
                Ok(Some(m)) if m.name_ambiguous() => id.clone(),
                Ok(Some(m)) if !m.name().trim().is_empty() => {
                    crate::security::sanitize_display_text(m.name())
                }
                _ => user.localpart().to_owned(),
            };
            people.names.insert(id.clone(), name);
        }
        let Some(feed) = self.session.feed.get() else {
            return;
        };
        let has_presence = !feed
            .presence
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty();
        if (has_presence || people.joined == 0)
            && let Ok(ids) = self
                .session
                .client
                .state_store()
                .get_user_ids(room.room_id(), matrix_sdk::RoomMemberships::JOIN)
                .await
        {
            people.joined = people.joined.max(ids.len() as u64);
            let live = feed.presence.lock().unwrap_or_else(|e| e.into_inner());
            let mut known = ids.iter().filter_map(|id| live.get(id)).peekable();
            if known.peek().is_some() {
                people.online = Some(known.filter(|activity| activity.online).count() as u64);
            }
        }
    }
}

pub struct ExportedRoom {
    pub posts: Vec<Post>,
    pub names: std::collections::HashMap<String, String>,
    pub has_older: bool,
}

impl Session {
    /// Read all locally cached messages for exporting chat history, along with member names and whether older server history remains unloaded.
    pub fn export_room_posts(&self, id: String) -> Result<ExportedRoom, ChatError> {
        let mut delivered = std::collections::HashMap::new();
        let mut page = self.runtime.block_on(read(
            &self.client,
            &id,
            usize::MAX / 2,
            false,
            None,
            &mut delivered,
        ))?;
        page.posts.retain(|p| p.system.is_none());
        let room = self.room(&id)?;
        let names = self.runtime.block_on(async {
            let mut map = std::collections::HashMap::new();
            for post in &page.posts {
                if map.contains_key(&post.sender) {
                    continue;
                }
                let Ok(user) = <&UserId>::try_from(post.sender.as_str()) else {
                    continue;
                };
                let name = match room.get_member_no_sync(user).await {
                    Ok(Some(m)) if m.name_ambiguous() => post.sender.clone(),
                    Ok(Some(m)) if !m.name().trim().is_empty() => {
                        crate::security::sanitize_display_text(m.name())
                    }
                    _ => user.localpart().to_owned(),
                };
                map.insert(post.sender.clone(), name);
            }
            map
        });
        Ok(ExportedRoom {
            posts: page.posts,
            names,
            has_older: page.has_older,
        })
    }
}

#[test]
fn membership_does_not_expose_blocked_targets_or_redacted_invites() {
    use serde_json::json;
    let me = ruma::user_id!("@me:example.org");
    let target = ruma::user_id!("@other:example.org");
    let blocked = std::collections::BTreeSet::from([target.to_owned()]);
    let mut raw = json!({
        "type":"m.room.member","event_id":"$invite","sender":me,"state_key":target,
        "origin_server_ts":1,"content":{"membership":"invite"}
    });
    let event = serde_json::from_value(raw.clone()).unwrap();
    let plain = MessageProtection::Plain;
    let edits = edits::Edits::default();
    assert!(system_post(&event, me, plain, &edits).is_some());
    assert!(system_post(&event, me, plain, &edits::Edits::new(&blocked)).is_none());
    raw["unsigned"] = json!({"redacted_because":{
        "event_id":"$removed","type":"m.room.redaction","redacts":"$invite","sender":me,"origin_server_ts":2,"content":{}
    }});
    let mut left = raw.clone();
    left["content"] = json!({"membership":"leave"});
    left.as_object_mut().unwrap().remove("unsigned");
    let event = serde_json::from_value(left.clone()).unwrap();
    assert_eq!(
        system_post(&event, me, plain, &edits).unwrap().body,
        tr::history_departure()
    );
    left["unsigned"] = json!({"prev_content":{"membership":"leave"}});
    assert!(system_post(&serde_json::from_value(left).unwrap(), me, plain, &edits).is_none());
    let removed = serde_json::from_value(raw).unwrap();
    assert!(system_post(&removed, me, plain, &edits).is_none());
}
