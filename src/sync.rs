//! One long-poll worker per device. Slow views only need the latest state.
use super::*;
use matrix_sdk::{encryption::verification::VerificationRequest, ruma::events::AnyToDeviceEvent};
use tokio::{
    sync::{Mutex, Notify, watch},
    task::JoinHandle,
    time::timeout,
};

pub(super) const REVOKED: &[u8] = b"org.element-native.revoked.v1";

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum Connection {
    Online,
    Offline,
    Expired,
}

type Presence = Arc<std::sync::Mutex<std::collections::HashMap<ruma::OwnedUserId, bool>>>;

#[derive(uniffi::Object)]
pub struct SyncFeed {
    pub(super) presence: Presence,
    notices: Arc<std::sync::Mutex<notifications::Inbox>>,
    pending: watch::Receiver<Option<VerificationRequest>>,
    updates: Mutex<watch::Receiver<Connection>>,
    wake: Arc<Notify>,
    worker: std::sync::Mutex<Option<JoinHandle<()>>>,
}

impl SyncFeed {
    pub(super) fn start(client: Client) -> Self {
        let (sender, receiver) = watch::channel(Connection::Offline);
        let wake = Arc::new(Notify::new());
        let (requests, pending) = watch::channel(None);
        let notices = Arc::new(std::sync::Mutex::new(notifications::Inbox::default()));
        let presence = Presence::default();
        let worker = tokio::spawn(listen(
            presence.clone(),
            client,
            sender,
            wake.clone(),
            requests,
            notices.clone(),
        ));
        Self {
            presence,
            notices,
            pending,
            updates: Mutex::new(receiver),
            wake,
            worker: std::sync::Mutex::new(Some(worker)),
        }
    }

    pub(super) fn pending(&self) -> Option<VerificationRequest> {
        self.pending.borrow().clone()
    }

    pub(super) fn abort(&self) {
        if let Some(worker) = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            worker.abort();
        }
    }

    pub(super) async fn stop(&self) {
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

impl Session {
    pub(super) fn stop_sending(&self) {
        self.runtime.block_on(async {
            if let Some(feed) = self.feed.get() {
                feed.stop().await;
            }
            // A finishing sync must not re-enable a parked device's queue.
            self.client.send_queue().set_enabled(false).await;
        });
    }
}

#[uniffi::export]
impl SyncFeed {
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
            .get_or_init(|| {
                let _guard = self.runtime.enter();
                Arc::new(SyncFeed::start(self.client.clone()))
            })
            .clone()
    }
}

// The SDK wraps errors from /refresh separately from the original request.
pub(super) fn rejected(error: &matrix_sdk::HttpError) -> bool {
    use matrix_sdk::{HttpError, RefreshTokenError};
    let cause = match error {
        HttpError::RefreshToken(RefreshTokenError::MatrixAuth(inner)) => inner.as_ref(),
        other => other,
    };
    matches!(
        cause.client_api_error_kind(),
        Some(ErrorKind::UnknownToken { .. })
    )
}

async fn listen(
    presence: Presence,
    client: Client,
    updates: watch::Sender<Connection>,
    wake: Arc<Notify>,
    requests: watch::Sender<Option<VerificationRequest>>,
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
    let mut history_dirty = false;
    let mut publish_at = tokio::time::Instant::now();
    let mut offline = false;
    let mut resume = true;
    let mut initial = true;
    'sync: loop {
        let request = client.sync_once(SyncSettings::new().timeout(wait));
        tokio::pin!(request);
        let result = loop {
            tokio::select! {
                Ok(matrix_sdk::SessionChange::UnknownToken(_)) = auth.recv() => break 'sync,
                result = &mut request => break result,
                change = async { history.as_mut().unwrap().recv().await }, if history.is_some() => {
                    if matches!(change, Err(tokio::sync::broadcast::error::RecvError::Closed)) {
                        history = None;
                    } else if !history_dirty {
                        // Coalesce bursts when restoring many rooms.
                        history_dirty = true;
                        publish_at = tokio::time::Instant::now() + Duration::from_millis(150);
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
            if matches!(change, matrix_sdk::SessionChange::UnknownToken(_)) {
                break 'sync;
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
                        status_changed |= live.insert(event.sender, online) != Some(online);
                    }
                }
                for event in &response.to_device {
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
                    let mut inbox = notices.lock().unwrap_or_else(|e| e.into_inner());
                    for (id, items) in &response.notifications {
                        if client
                            .get_room(id)
                            .is_some_and(|room| room.state() == matrix_sdk::RoomState::Joined)
                        {
                            inbox.collect(me, id.as_str(), items, initial);
                        }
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
            Err(matrix_sdk::Error::Http(e)) if rejected(&e) => break,
            Err(_) => {
                presence.lock().unwrap_or_else(|e| e.into_inner()).clear();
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
    }
    queue.set_enabled(false).await;
    // Lock the running UI even when the device store is unavailable.
    if client
        .state_store()
        .set_custom_value(REVOKED, vec![1])
        .await
        .is_err()
    {
        eprintln!(
            "{}",
            crate::tr(
                "Не удалось сохранить статус завершённой сессии.",
                "Could not save the session termination status."
            )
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
    let feed = session.sync_feed();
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
