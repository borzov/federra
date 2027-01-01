//! One long-poll worker per device. Slow views only need the latest state.
use super::*;
use futures_util::StreamExt;
use matrix_sdk::{encryption::verification::VerificationRequest, ruma::events::AnyToDeviceEvent};
use tokio::{
    sync::{Mutex, Notify, watch},
    task::JoinHandle,
    time::timeout,
};

pub(super) const REAUTH: &[u8] = b"org.federra.reauth.v1";
pub(super) const REVOKED: &[u8] = b"org.element-native.revoked.v1";

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum Connection {
    Online,
    Offline,
    Expired,
}

#[derive(Clone, Copy, uniffi::Record)]
pub struct ContactActivity {
    pub online: bool,
    pub last_active: Option<u64>,
}

type Presence =
    Arc<std::sync::Mutex<std::collections::HashMap<ruma::OwnedUserId, ContactActivity>>>;

#[derive(Clone)]
pub(crate) struct CachedRoomMeta {
    pub(crate) invited: bool,
    pub(crate) space_members: u64,
    pub(crate) title: String,
    pub(crate) archived: bool,
    pub(crate) folders: Vec<String>,
    pub(crate) alerts: Alerts,
    pub(crate) preview: Option<String>,
    pub(crate) latest_event: Option<String>,
    pub(crate) latest: u64,
}

type IdentityLookup = Arc<tokio::sync::OnceCell<Option<matrix_sdk_crypto::IdentityState>>>;

#[derive(Default)]
pub(crate) struct RoomMetaCache {
    identities: Option<std::collections::HashMap<String, IdentityLookup>>,
    entries: std::collections::HashMap<String, Arc<std::sync::OnceLock<CachedRoomMeta>>>,
    avatar_revisions: std::collections::HashMap<String, u64>,
    // Only server-provided MXC references for recent Space results, scoped to this account.
    pub(crate) space_art: std::collections::VecDeque<(String, SpaceInfo, ruma::OwnedMxcUri)>,
    typing: std::collections::HashMap<String, (tokio::time::Instant, Vec<String>)>,
}

impl RoomMetaCache {
    pub(crate) fn remember_space_art(
        &mut self,
        id: &str,
        access: &str,
        member_count: u64,
        avatar: Option<ruma::OwnedMxcUri>,
    ) {
        self.space_art.retain(|(key, _, _)| key != id);
        if let Some(uri) = avatar.filter(|u| u.is_valid()) {
            let info = SpaceInfo {
                access: access.into(),
                member_count,
                has_avatar: true,
            };
            self.space_art.push_front((id.into(), info, uri));
            self.space_art.truncate(120); // Three directory pages, never the images themselves.
        }
    }

    // Only reuse large-room lookups while subscribed. Clearing the map also
    // detaches any in-flight lookups made before the change.
    pub(crate) fn identity_lookup(&mut self, user: &UserId) -> IdentityLookup {
        self.identities
            .as_mut()
            .map(|cache| cache.entry(user.to_string()).or_default().clone())
            .unwrap_or_default()
    }

    fn record_typing(&mut self, room: &str, users: Vec<ruma::OwnedUserId>, me: &UserId) {
        let others: Vec<_> = users
            .into_iter()
            .filter(|u| u != me)
            .map(|u| u.to_string())
            .collect();
        if others.is_empty() {
            self.typing.remove(room);
        } else {
            let until = tokio::time::Instant::now() + Duration::from_secs(30);
            self.typing.insert(room.to_owned(), (until, others));
        }
    }

    fn expire_typing(&mut self, now: tokio::time::Instant) {
        self.typing.retain(|_, (until, _)| *until > now);
    }

    pub(crate) fn get(&self, id: &str, invited: bool) -> Option<&CachedRoomMeta> {
        self.entries
            .get(id)?
            .get()
            .filter(|meta| meta.invited == invited)
    }

    // Invalidation detaches the slot even when its reader is still waiting on SQLite.
    pub(crate) fn reserve(&mut self, id: String) -> Arc<std::sync::OnceLock<CachedRoomMeta>> {
        let slot = Arc::new(std::sync::OnceLock::new());
        self.entries.insert(id, slot.clone());
        slot
    }

    pub(crate) fn retain_rooms(&mut self, live: &std::collections::HashSet<String>) {
        self.typing.retain(|id, _| live.contains(id));
        self.avatar_revisions.retain(|id, _| live.contains(id));
        self.entries.retain(|id, _| live.contains(id));
    }

    pub(crate) fn invalidate(&mut self, id: &str) {
        self.entries.remove(id);
        self.space_art.retain(|(key, _, _)| key != id);
    }

    pub(crate) fn invalidate_all(&mut self) {
        self.entries.clear();
    }
}

#[test]
fn space_art_is_bounded_and_clears_invalid_or_removed_photos() {
    let mut cache = RoomMetaCache::default();
    for i in 0..125 {
        cache.remember_space_art(
            &i.to_string(),
            "public",
            10,
            Some("mxc://example.org/photo".into()),
        );
    }
    assert_eq!(cache.space_art.len(), 120);
    assert_eq!(cache.space_art.front().unwrap().0, "124");
    cache.remember_space_art("124", "public", 11, Some("https://example.org/file".into()));
    cache.remember_space_art("123", "public", 11, None);
    cache.invalidate("122");
    assert_eq!(cache.space_art.front().unwrap().0, "121");
}

#[uniffi::export]
impl Session {
    pub fn avatar_revision(&self, room_id: &str) -> u64 {
        let Some(feed) = self.feed.get() else {
            return 0;
        };
        let cache = feed.room_cache.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .avatar_revisions
            .get(room_id)
            .copied()
            .unwrap_or_default()
    }

    pub fn typing_users(&self, room_id: &str) -> Vec<String> {
        let Some(feed) = self.feed.get() else {
            return Vec::new();
        };
        let cache = feed.room_cache.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .typing
            .get(room_id)
            .filter(|(until, _)| *until > tokio::time::Instant::now())
            .map(|(_, users)| users.clone())
            .unwrap_or_default()
    }
}

#[test]
fn typing_is_room_scoped_and_expires_without_a_stop_event() {
    let mut cache = RoomMetaCache::default();
    let me = ruma::user_id!("@me:test");
    let other = ruma::user_id!("@other:test");
    cache.record_typing("one", vec![me.into(), other.into()], me);
    cache.record_typing("two", vec![other.into()], me);
    assert_eq!(cache.typing["one"].1, ["@other:test"]);
    cache.record_typing("two", vec![me.into()], me);
    assert!(!cache.typing.contains_key("two"));
    cache.expire_typing(cache.typing["one"].0);
    assert!(cache.typing.is_empty());
}

#[derive(uniffi::Object)]
pub struct SyncFeed {
    pub(crate) call_guard: Arc<Mutex<()>>,
    pub(crate) calls: Arc<std::sync::Mutex<calls::Line>>,
    pub(super) presence: Presence,
    pub(crate) room_cache: Arc<std::sync::Mutex<RoomMetaCache>>,
    notices: Arc<std::sync::Mutex<notifications::Inbox>>,
    pending: watch::Receiver<Option<VerificationRequest>>,
    pending_users:
        Arc<std::sync::Mutex<std::collections::HashMap<ruma::OwnedUserId, VerificationRequest>>>,
    updates: Mutex<watch::Receiver<Connection>>,
    wake: Arc<Notify>,
    worker: std::sync::Mutex<Option<JoinHandle<()>>>,
}

impl SyncFeed {
    #[cfg(test)]
    pub(super) fn start(client: Client) -> Self {
        Self::start_with_records(client, None, false)
    }

    pub(super) fn start_with_records(
        client: Client,
        records: Option<private::OwnedRecords>,
        background: bool,
    ) -> Self {
        let (sender, receiver) = watch::channel(Connection::Offline);
        let wake = Arc::new(Notify::new());
        let (requests, pending) = watch::channel(None);
        let pending_users = Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
        let notices = Arc::new(std::sync::Mutex::new(notifications::Inbox::default()));
        let presence = Presence::default();
        let room_cache = Arc::new(std::sync::Mutex::new(RoomMetaCache::default()));
        let calls = Arc::new(std::sync::Mutex::new(calls::Line::new(background)));
        let worker = tokio::spawn(listen(
            calls.clone(),
            presence.clone(),
            room_cache.clone(),
            client,
            records,
            sender,
            wake.clone(),
            requests,
            pending_users.clone(),
            notices.clone(),
        ));
        Self {
            calls,
            call_guard: Default::default(),
            presence,
            room_cache,
            notices,
            pending,
            pending_users,
            updates: Mutex::new(receiver),
            wake,
            worker: std::sync::Mutex::new(Some(worker)),
        }
    }

    pub(crate) fn invalidate_room(&self, id: &str) {
        self.room_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .invalidate(id);
    }

    pub(crate) fn invalidate_all_rooms(&self) {
        self.room_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .invalidate_all();
    }

    pub(super) fn pending(&self) -> Option<VerificationRequest> {
        self.pending.borrow().clone()
    }

    pub(super) fn contact_requests(&self) -> Vec<VerificationRequest> {
        let mut guard = self.pending_users.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, req| !req.is_done() && !req.is_cancelled() && !req.is_passive());
        guard.values().cloned().collect()
    }

    pub(super) fn abort(&self) {
        self.line().shutdown();
        if let Some(worker) = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            worker.abort();
        }
    }

    pub(super) async fn stop_call(&self) {
        self.line().shutdown();
        let _ = timeout(Duration::from_secs(5), self.call_guard.lock()).await;
    }

    pub(super) async fn stop(&self) {
        self.stop_call().await;
        let worker = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(worker) = worker {
            worker.abort();
            let _ = worker.await;
        }
    }
}

impl Drop for SyncFeed {
    fn drop(&mut self) {
        self.abort();
    }
}

#[derive(Default)]
pub(super) struct FeedSlot(
    std::sync::Mutex<Option<Arc<SyncFeed>>>,
    std::sync::atomic::AtomicBool,
);

impl FeedSlot {
    // Hold the line across publication so that a late ring or start cannot slip past the guard.
    pub(super) fn set_background(
        &self,
        background: bool,
        commit: impl FnOnce() -> Result<(), ChatError>,
    ) -> Result<(), ChatError> {
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut line = guard.as_ref().map(|feed| feed.line());
        if background && line.as_mut().is_some_and(|l| l.busy()) {
            return Err(ChatError::Call);
        }
        commit()?;
        self.1
            .store(background, std::sync::atomic::Ordering::Relaxed);
        if let Some(mut line) = line {
            if background {
                line.shutdown();
            }
            line.background = background;
        }
        Ok(())
    }

    pub(super) fn get(&self) -> Option<Arc<SyncFeed>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Session {
    pub(super) fn stop_sending(&self) {
        self.runtime.block_on(async {
            let stopped = self.feed.0.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(feed) = stopped {
                feed.stop().await;
            }
            // A finishing sync must not re-enable a parked device's queue.
            self.client.send_queue().set_enabled(false).await;
        });
    }
}

#[uniffi::export]
impl SyncFeed {
    pub fn contact_activity(
        &self,
        users: Vec<String>,
    ) -> std::collections::HashMap<String, ContactActivity> {
        let live = self.presence.lock().unwrap_or_else(|e| e.into_inner());
        users
            .into_iter()
            .filter_map(|user| {
                let id = <&UserId>::try_from(user.as_str()).ok()?;
                let activity = *live.get(id)?;
                Some((user, activity))
            })
            .collect()
    }

    /// One consumer per native window. A closed feed ends the UI task.
    pub async fn next(&self) -> Option<Connection> {
        let mut updates = self.updates.lock().await;
        updates.changed().await.ok()?;
        Some(*updates.borrow_and_update())
    }

    pub fn take_notices(&self, delivery: Delivery, active: Option<String>) -> Vec<Notice> {
        self.notices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take(delivery, active.as_deref())
    }

    pub fn retry(&self) {
        self.wake.notify_one();
    }
}

#[uniffi::export]
impl Session {
    pub fn sync_feed(&self) -> Arc<SyncFeed> {
        self.feed
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(|| {
                let _guard = self.runtime.enter();
                Arc::new(SyncFeed::start_with_records(
                    self.client.clone(),
                    Some(self.owned_records()),
                    self.feed.1.load(std::sync::atomic::Ordering::Relaxed),
                ))
            })
            .clone()
    }
}

// The SDK wraps errors from /refresh separately from the original request.
pub(super) fn rejected(error: &matrix_sdk::HttpError) -> bool {
    rejection(error).is_some()
}

fn rejection(error: &matrix_sdk::HttpError) -> Option<&'static [u8]> {
    use matrix_sdk::{HttpError, RefreshTokenError};
    let cause = match error {
        HttpError::RefreshToken(RefreshTokenError::MatrixAuth(inner)) => inner.as_ref(),
        other => other,
    };
    match cause.client_api_error_kind()? {
        ErrorKind::UnknownToken(data) => Some(if data.soft_logout { REAUTH } else { REVOKED }),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
async fn listen(
    calls: Arc<std::sync::Mutex<calls::Line>>,
    presence: Presence,
    room_cache: Arc<std::sync::Mutex<RoomMetaCache>>,
    client: Client,
    records: Option<private::OwnedRecords>,
    updates: watch::Sender<Connection>,
    wake: Arc<Notify>,
    requests: watch::Sender<Option<VerificationRequest>>,
    pending_users: Arc<
        std::sync::Mutex<std::collections::HashMap<ruma::OwnedUserId, VerificationRequest>>,
    >,
    notices: Arc<std::sync::Mutex<notifications::Inbox>>,
) {
    let mut delay = Duration::from_secs(1);
    let mut wait = Duration::ZERO;
    let queue = client.send_queue();
    let mut changes = queue.subscribe();
    let mut auth = client.subscribe_to_session_changes();
    // Imported keys can replace cached events without a new /sync response.
    let mut history = client
        .event_cache()
        .map(|cache| cache.subscribe_to_room_generic_updates());
    let mut identities = client
        .encryption()
        .user_identities_stream()
        .await
        .ok()
        .map(Box::pin);
    let mut devices = client
        .encryption()
        .devices_stream()
        .await
        .ok()
        .map(Box::pin);
    if identities.is_some() {
        room_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .identities = Some(Default::default());
    }
    let mut history_dirty = false;
    let mut publish_at = tokio::time::Instant::now();
    let mut offline = false;
    let mut resume = true;
    let mut initial = true;
    let marker = 'sync: loop {
        let request = client.sync_once(SyncSettings::new().timeout(wait));
        tokio::pin!(request);
        let result = loop {
            let expiry = room_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .typing
                .values()
                .map(|(until, _)| *until)
                .min();
            tokio::select! {
                _ = tokio::time::sleep_until(expiry.unwrap_or(publish_at)), if expiry.is_some() => {
                    room_cache.lock().unwrap_or_else(|e| e.into_inner()).expire_typing(tokio::time::Instant::now());
                    updates.send_modify(|_| {});
                }
                Ok(matrix_sdk::SessionChange::UnknownToken(data)) = auth.recv() => break 'sync if data.soft_logout { REAUTH } else { REVOKED },
                result = &mut request => break result,
                update = async { identities.as_mut().unwrap().next().await }, if identities.is_some() => {
                    if update.is_none() { identities = None; }
                    room_cache.lock().unwrap_or_else(|e| e.into_inner()).identities = identities.as_ref().map(|_| Default::default());
                    if !initial { updates.send_modify(|_| {}); }
                }
                update = async { devices.as_mut().unwrap().next().await }, if devices.is_some() => {
                    if update.is_none() { devices = None; }
                    if !initial { updates.send_modify(|_| {}); }
                }
                change = async { history.as_mut().unwrap().recv().await }, if history.is_some() => {
                    match change {
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => history = None,
                        Ok(update) => {
                            room_cache
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .invalidate(update.room_id.as_str());
                            if !history_dirty {
                                // Coalesce bursts when restoring many rooms.
                                history_dirty = true;
                                publish_at = tokio::time::Instant::now() + Duration::from_millis(150);
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            room_cache
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .invalidate_all();
                            if !history_dirty {
                                history_dirty = true;
                                publish_at = tokio::time::Instant::now() + Duration::from_millis(150);
                            }
                        }
                    }
                }
                _ = tokio::time::sleep_until(publish_at), if history_dirty => {
                    history_dirty = false;
                    updates.send_modify(|_| {});
                }
                change = changes.recv() => {
                    if matches!(change, Ok(matrix_sdk::send_queue::SendQueueUpdate {
                        update: matrix_sdk::send_queue::RoomSendQueueUpdate::SendError { is_recoverable: true, .. }, ..
                    }) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) {
                        resume = true;
                    }
                    updates.send_modify(|_| {});
                }
            }
        };
        // An OAuth invalid_grant can be broadcast while polling the same sync request.
        while let Ok(change) = auth.try_recv() {
            if let matrix_sdk::SessionChange::UnknownToken(data) = change {
                break 'sync if data.soft_logout { REAUTH } else { REVOKED };
            }
        }
        let (state, pause, publish) = match result {
            Ok(response) => {
                if resume {
                    queue.set_enabled(true).await;
                    resume = false;
                }
                let mut status_changed = false;
                if !response.presence.is_empty() {
                    let mut live = presence.lock().unwrap_or_else(|e| e.into_inner());
                    for event in response
                        .presence
                        .iter()
                        .filter_map(|raw| raw.deserialize().ok())
                    {
                        let online =
                            event.content.presence == ruma::presence::PresenceState::Online;
                        let last_active = event.content.last_active_ago.and_then(|age| {
                            u64::from(ruma::MilliSecondsSinceUnixEpoch::now().0)
                                .checked_sub(u64::from(age))
                        });
                        let previous = live.insert(
                            event.sender,
                            ContactActivity {
                                online,
                                last_active,
                            },
                        );
                        status_changed |= previous.map(|state| state.online) != Some(online);
                    }
                }
                for event in &response.to_device {
                    #[cfg(any(native_calls, all(test, target_os = "macos")))]
                    calls
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .receive_key(event);
                    if let Ok(AnyToDeviceEvent::KeyVerificationRequest(event)) =
                        event.as_raw().deserialize()
                        && Some(event.sender.as_ref()) == client.user_id()
                        && let Some(request) = client
                            .encryption()
                            .get_verification_request(&event.sender, &event.content.transaction_id)
                            .await
                        && verification::sender(&request).is_some()
                    {
                        requests.send_replace(Some(request));
                    }
                }
                if let Some(me) = client.user_id() {
                    for (room_id, room) in &response.rooms.joined {
                        let joined = client.get_room(room_id);
                        for item in &room.timeline.events {
                            #[cfg(native_calls)]
                            if item.raw().get_field::<&str>("type").ok().flatten()
                                == Some(calls::native::direct::LEAVE)
                                && let Some(joined) = &joined
                            {
                                calls
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .direct_leave(joined, item);
                                continue;
                            }
                            let Ok(AnySyncTimelineEvent::MessageLike(event)) =
                                item.raw().deserialize()
                            else {
                                continue;
                            };
                            if matches!(
                                event,
                                AnySyncMessageLikeEvent::RtcNotification(_)
                                    | AnySyncMessageLikeEvent::RtcDecline(_)
                            ) && calls::trusted_invite(MessageProtection::of(item, true))
                                && let Some(joined) = &joined
                            {
                                calls
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .observe(joined, &event, item);
                            }
                            if let AnySyncMessageLikeEvent::RoomMessage(
                                SyncRoomMessageEvent::Original(ev),
                            ) = event
                                && ev.sender != me
                                && matches!(
                                    ev.content.msgtype,
                                    ruma::events::room::message::MessageType::VerificationRequest(
                                        _
                                    )
                                )
                                && let Some(req) = client
                                    .encryption()
                                    .get_verification_request(&ev.sender, &ev.event_id)
                                    .await
                                && !req.is_done()
                                && !req.is_cancelled()
                                && !req.is_passive()
                            {
                                pending_users
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .insert(ev.sender.clone(), req);
                            }
                        }
                        if let Some(joined) = joined {
                            calls
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .reconcile(&joined);
                        }
                    }
                    {
                        let mut cache = room_cache.lock().unwrap_or_else(|e| e.into_inner());
                        for (id, room) in &response.rooms.joined {
                            // Direct chats can use the other member's photo.
                            use matrix_sdk::sync::State;
                            let (State::Before(state) | State::After(state)) = &room.state;
                            if !state.is_empty()
                                || room.timeline.events.iter().any(|item| {
                                    matches!(
                                        item.raw().get_field::<&str>("type"),
                                        Ok(Some(
                                            "m.room.avatar" | "m.room.member" | "m.room.redaction"
                                        ))
                                    )
                                })
                            {
                                *cache.avatar_revisions.entry(id.to_string()).or_default() += 1;
                            }
                            for raw in &room.ephemeral {
                                if let Ok(ruma::events::AnySyncEphemeralRoomEvent::Typing(event)) =
                                    raw.deserialize()
                                {
                                    cache.record_typing(id.as_str(), event.content.user_ids, me);
                                }
                            }
                        }
                        for id in response.rooms.left.keys() {
                            cache.typing.remove(id.as_str());
                        }
                    }
                    let mut inbox = notices.lock().unwrap_or_else(|e| e.into_inner());
                    if initial || !response.account_data.is_empty() {
                        inbox.set_blocked(organize::blocked_users(&client));
                    }
                    for (id, items) in &response.notifications {
                        if let Some(room) = client.get_room(id)
                            && room.state() == matrix_sdk::RoomState::Joined
                        {
                            let encrypted = room.encryption_state().is_encrypted().then(|| {
                                response
                                    .rooms
                                    .joined
                                    .get(id)
                                    .map(|update| update.timeline.events.as_slice())
                                    .unwrap_or_default()
                            });
                            inbox.collect(me, id.as_str(), items, initial, encrypted);
                        }
                    }
                }
                if initial || wait.is_zero() || !response.account_data.is_empty() {
                    room_cache
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .invalidate_all();
                } else if !response.rooms.is_empty() {
                    let mut cache = room_cache.lock().unwrap_or_else(|e| e.into_inner());
                    for id in response
                        .rooms
                        .joined
                        .keys()
                        .chain(response.rooms.invited.keys())
                        .chain(response.rooms.left.keys())
                        .chain(response.rooms.knocked.keys())
                    {
                        cache.invalidate(id.as_str());
                    }
                }
                initial = false;
                let changed = wait.is_zero()
                    || status_changed
                    || !response.notifications.is_empty()
                    || !response.rooms.is_empty()
                    || !response.account_data.is_empty()
                    || !response.to_device.is_empty();
                wait = Duration::from_secs(30);
                delay = Duration::from_secs(1);
                // Bound request rate even on servers returning empty responses immediately.
                (Connection::Online, Duration::from_millis(250), changed)
            }
            Err(error) => {
                if let matrix_sdk::Error::Http(e) = &error
                    && let Some(reason) = rejection(e)
                {
                    break reason;
                }
                presence.lock().unwrap_or_else(|e| e.into_inner()).clear();
                room_cache
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .typing
                    .clear();
                resume = true;
                wait = Duration::ZERO;
                let pause = delay;
                delay = (delay * 2).min(Duration::from_secs(30));
                (Connection::Offline, pause, !offline)
            }
        };
        offline = state == Connection::Offline;
        if publish && updates.send(state).is_err() {
            return;
        }
        if offline {
            wait_offline(&wake, pause, std::time::SystemTime::now()).await;
        } else {
            let _ = timeout(pause, wake.notified()).await;
        }
    };
    calls.lock().unwrap_or_else(|e| e.into_inner()).shutdown();
    queue.set_enabled(false).await;
    // Lock the running UI even when the device store is unavailable.
    let saved_revoked = if let Some(records) = &records {
        records.persist_lock(marker).await.is_ok()
    } else {
        client
            .state_store()
            .set_custom_value(marker, vec![1])
            .await
            .is_ok()
    };
    if !saved_revoked {
        eprintln!(
            "{}",
            crate::tr::could_not_save_the_session_termination_status()
        );
    }
    let _ = updates.send(Connection::Expired);
}

async fn wait_offline(wake: &Notify, pause: Duration, started: std::time::SystemTime) {
    // The monotonic clock can stop in sleep, while wall time can jump backwards.
    let deadline = tokio::time::Instant::now() + pause;
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero()
            || started.elapsed().is_ok_and(|elapsed| elapsed >= pause)
            || timeout(left.min(Duration::from_secs(1)), wake.notified())
                .await
                .is_ok()
        {
            return;
        }
    }
}

#[test]
fn sleep_counts_towards_reconnect_delay_and_retry_bypasses_clock_changes() {
    shared_runtime().unwrap().block_on(async {
        let wake = Notify::new();
        let now = std::time::SystemTime::now();
        let backoff = Duration::from_secs(30);
        timeout(Duration::from_secs(2), async {
            wait_offline(&wake, backoff, now - Duration::from_secs(60)).await;
            wake.notify_one();
            wait_offline(&wake, backoff, now + Duration::from_secs(60)).await;
        })
        .await
        .expect("retry waited through another backoff");
    });
}

#[test]
fn shared_runtime_reuses_one_pool_and_session_drop_stops_sync_worker() {
    let first = shared_runtime().unwrap();
    let second = shared_runtime().unwrap();
    assert_eq!(first.id(), second.id());

    let (server, client) = first.block_on(async {
        let server = matrix_sdk::test_utils::mocks::MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        (server, client)
    });
    let dir = tempfile::tempdir().unwrap();
    let entry =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    let session = Session {
        drafts: Default::default(),
        feed: Default::default(),
        client,
        runtime: first.clone(),
        store: store::Store::lock(dir.path().into(), entry).unwrap(),
    };
    let first_feed = session.sync_feed();
    assert!(Arc::ptr_eq(&first_feed, &session.sync_feed()));
    session.stop_sending();
    let feed = session.sync_feed();
    assert!(!Arc::ptr_eq(&first_feed, &feed));
    drop(session);
    assert_eq!(
        first.block_on(async {
            timeout(Duration::from_secs(2), feed.next())
                .await
                .expect("dropped session did not stop sync feed")
        }),
        None
    );
    drop(server);
}

#[test]
fn room_meta_cache_invalidates_only_touched_rooms_and_prunes_left_ones() {
    let mut cache = RoomMetaCache::default();
    let sample = |title: &str, invited: bool| CachedRoomMeta {
        invited,
        space_members: 0,
        title: title.into(),
        archived: false,
        folders: vec![],
        alerts: Alerts::Default,
        preview: Some("hi".into()),
        latest_event: None,
        latest: 10,
    };
    let stale = cache.reserve("!a:ex".into());
    let other = cache.reserve("!b:ex".into());
    cache.invalidate("!a:ex");
    let current = cache.reserve("!a:ex".into());
    assert!(current.set(sample("A", false)).is_ok());
    assert!(stale.set(sample("old", false)).is_ok());
    assert!(other.set(sample("B", false)).is_ok());
    assert!(cache.reserve("!c:ex".into()).set(sample("C", true)).is_ok());

    assert_eq!(cache.get("!a:ex", false).unwrap().title, "A");
    assert!(cache.get("!c:ex", false).is_none());
    assert_eq!(cache.get("!c:ex", true).unwrap().title, "C");

    cache.invalidate("!a:ex");
    assert!(cache.get("!a:ex", false).is_none());
    assert_eq!(cache.get("!b:ex", false).unwrap().title, "B");

    cache.retain_rooms(&std::collections::HashSet::from(["!b:ex".to_owned()]));
    assert!(cache.get("!c:ex", true).is_none());
    assert_eq!(cache.get("!b:ex", false).unwrap().title, "B");

    let pending = cache.reserve("!a:ex".into());
    cache.invalidate_all();
    assert!(pending.set(sample("old", false)).is_ok());
    assert!(cache.get("!a:ex", false).is_none());
    assert!(cache.get("!b:ex", false).is_none());
}
