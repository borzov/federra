//! One ordered async writer per device keeps SQLite work off the UI thread.
use super::*;
use matrix_sdk::{ComposerDraft, ComposerDraftType, ruma::OwnedEventId};
#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

#[derive(uniffi::Record)]
pub struct SavedDraft {
    pub room: String,
    pub text: String,
    pub html: Option<String>,
    pub reply: Option<String>,
}

enum Job {
    Flush(oneshot::Sender<Result<(), ChatError>>),
    Retry,
    Save(Write),
    Load(
        Room,
        OwnedEventId,
        oneshot::Sender<Result<Option<ComposerDraft>, ChatError>>,
    ),
}

impl SavedDraft {
    fn from_sdk(room: String, draft: ComposerDraft) -> Option<Self> {
        let reply = match draft.draft_type {
            ComposerDraftType::Reply { event_id } => Some(event_id.to_string()),
            ComposerDraftType::NewMessage => None,
            _ => return None,
        };
        Some(Self {
            room,
            text: draft.plain_text,
            html: draft.html_text,
            reply,
        })
    }
}

type Key = (ruma::OwnedRoomId, Option<OwnedEventId>);

struct Write {
    room: Room,
    draft: Option<ComposerDraft>,
    root: Option<OwnedEventId>,
}

impl Write {
    fn key(&self) -> Key {
        (self.room.room_id().to_owned(), self.root.clone())
    }

    async fn persist(&self) -> bool {
        match &self.draft {
            Some(draft) => self
                .room
                .save_composer_draft(draft.clone(), self.root.as_deref())
                .await
                .is_ok(),
            None => self
                .room
                .clear_composer_draft(self.root.as_deref())
                .await
                .is_ok(),
        }
    }
}

#[derive(Default)]
struct Queue(VecDeque<Job>);

impl Queue {
    fn push(&mut self, job: Job) {
        // Never replace the snapshot observed by an intervening load or flush.
        if let Job::Save(new) = &job {
            for pending in self.0.iter_mut().rev() {
                let Job::Save(old) = pending else { break };
                if old.room.room_id() == new.room.room_id() && old.root == new.root {
                    *pending = job;
                    return;
                }
            }
        }
        self.0.push_back(job);
    }
}

pub(super) struct Writer {
    runtime: tokio::runtime::Handle,
    queue: Arc<Mutex<Queue>>,
    wake: Option<mpsc::Sender<()>>,
    failed: watch::Receiver<bool>,
    worker: Option<JoinHandle<()>>,
    #[cfg(test)]
    reject: Arc<AtomicBool>,
}

impl Writer {
    pub(super) fn new(runtime: tokio::runtime::Handle) -> Self {
        #[cfg(test)]
        let reject = Arc::new(AtomicBool::new(false));
        #[cfg(test)]
        let rejecting = reject.clone();
        let (wake, mut wakes) = mpsc::channel(1);
        let (status, failed) = watch::channel(false);
        let queue = Arc::new(Mutex::new(Queue::default()));
        let jobs = queue.clone();
        let worker = runtime.spawn(async move {
            let persist = async |write: &Write| {
                #[cfg(test)]
                if rejecting.load(Ordering::Relaxed) {
                    return false;
                }
                write.persist().await
            };
            let mut failures = HashMap::<Key, Write>::new();
            while wakes.recv().await.is_some() {
                loop {
                    let job = jobs.lock().unwrap().0.pop_front();
                    match job {
                        None => break,
                        Some(Job::Flush(tx)) => {
                            let _ = tx.send(if failures.is_empty() {
                                Ok(())
                            } else {
                                Err(ChatError::Storage)
                            });
                        }
                        Some(Job::Load(room, root, tx)) => {
                            let draft = if let Some(write) =
                                failures.get(&(room.room_id().to_owned(), Some(root.clone())))
                            {
                                Ok(write.draft.clone())
                            } else {
                                room.load_composer_draft(Some(&root))
                                    .await
                                    .map_err(|_| ChatError::Storage)
                            };
                            let _ = tx.send(draft);
                        }
                        Some(Job::Save(write)) => {
                            if persist(&write).await {
                                failures.remove(&write.key());
                            } else {
                                failures.insert(write.key(), write);
                            }
                        }
                        Some(Job::Retry) => {
                            for (key, write) in std::mem::take(&mut failures) {
                                if !persist(&write).await {
                                    failures.insert(key, write);
                                }
                            }
                        }
                    }
                    let failed = !failures.is_empty();
                    if *status.borrow() != failed {
                        status.send_replace(failed);
                    }
                }
            }
        });
        Self {
            runtime,
            queue,
            wake: Some(wake),
            failed,
            worker: Some(worker),
            #[cfg(test)]
            reject,
        }
    }

    fn push(&self, job: Job) -> Result<(), ChatError> {
        let mut queue = self.queue.lock().map_err(|_| ChatError::Storage)?;
        match self.wake.as_ref().ok_or(ChatError::Storage)?.try_send(()) {
            Ok(()) | Err(mpsc::error::TrySendError::Full(())) => queue.push(job),
            Err(_) => return Err(ChatError::Storage),
        }
        Ok(())
    }

    async fn flush(&self) -> Result<(), ChatError> {
        let (tx, rx) = oneshot::channel();
        self.push(Job::Flush(tx))?;
        rx.await.map_err(|_| ChatError::Storage)?
    }

    pub(super) fn save(
        &self,
        room: Room,
        text: String,
        reply: Option<String>,
        root: Option<OwnedEventId>,
        html: Option<String>,
    ) -> Result<(), ChatError> {
        let draft_type = match reply {
            Some(id) => ComposerDraftType::Reply {
                event_id: EventId::parse(id).map_err(|_| ChatError::Send)?,
            },
            None => ComposerDraftType::NewMessage,
        };
        let draft = (!text.is_empty() || !matches!(draft_type, ComposerDraftType::NewMessage))
            .then_some(ComposerDraft {
                plain_text: text,
                html_text: html,
                draft_type,
                attachments: vec![],
            });
        self.push(Job::Save(Write { room, draft, root }))
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.wake.take();
        let Some(worker) = self.worker.take() else {
            return;
        };
        match tokio::runtime::Handle::try_current() {
            Err(_) => {
                let _ = self.runtime.block_on(worker);
            }
            Ok(current)
                if current.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread =>
            {
                tokio::task::block_in_place(|| {
                    let _ = self.runtime.block_on(worker);
                });
            }
            Ok(_) => {}
        }
    }
}

impl Session {
    pub(crate) fn flush_drafts(&self) -> Result<(), ChatError> {
        self.runtime.block_on(self.wait_for_drafts())
    }

    pub fn draft_status(&self) -> watch::Receiver<bool> {
        self.drafts
            .get_or_init(|| Writer::new(self.runtime.clone()))
            .failed
            .clone()
    }
}

#[uniffi::export]
impl Session {
    pub fn draft_write_failed(&self) -> bool {
        self.drafts.get().is_some_and(|w| *w.failed.borrow())
    }

    pub async fn wait_for_drafts(&self) -> Result<(), ChatError> {
        if let Some(writer) = self.drafts.get() {
            writer.flush().await?;
        }
        Ok(())
    }

    pub fn retry_drafts(&self) -> Result<(), ChatError> {
        if let Some(writer) = self.drafts.get() {
            writer.push(Job::Retry)?;
        }
        Ok(())
    }
}

#[uniffi::export]
impl Session {
    /// Load once at startup, before the composer accepts edits.
    pub fn saved_drafts(&self) -> Result<Vec<SavedDraft>, ChatError> {
        self.runtime.block_on(async {
            // A live background session may still have the last keystroke queued.
            self.wait_for_drafts().await?;
            let mut drafts = vec![];
            for room in self.client.joined_rooms() {
                if let Some(draft) = room
                    .load_composer_draft(None)
                    .await
                    .map_err(|_| ChatError::Storage)?
                {
                    drafts.extend(SavedDraft::from_sdk(room.room_id().to_string(), draft));
                }
            }
            Ok(drafts)
        })
    }

    pub fn save_draft(
        &self,
        id: String,
        text: String,
        reply: Option<String>,
    ) -> Result<(), ChatError> {
        self.save_draft_rich(id, text, reply, None)
    }

    pub fn save_thread_draft(
        &self,
        id: String,
        root: String,
        text: String,
        reply: Option<String>,
    ) -> Result<(), ChatError> {
        self.save_thread_draft_rich(id, root, text, reply, None)
    }

    /// Keep a quick close and reopen ordered with the last input change.
    pub fn thread_draft(&self, id: String, root: String) -> Result<Option<SavedDraft>, ChatError> {
        let target = EventId::parse(root).map_err(|_| ChatError::Thread)?;
        let (tx, rx) = oneshot::channel();
        self.drafts
            .get_or_init(|| Writer::new(self.runtime.clone()))
            .push(Job::Load(self.joined(&id)?, target, tx))?;
        Ok(self
            .runtime
            .block_on(rx)
            .map_err(|_| ChatError::Storage)??
            .and_then(|draft| SavedDraft::from_sdk(id, draft)))
    }
}

#[uniffi::export]
impl Session {
    pub fn save_draft_rich(
        &self,
        id: String,
        text: String,
        reply: Option<String>,
        html: Option<String>,
    ) -> Result<(), ChatError> {
        let room = self.room(&id)?;
        self.drafts
            .get_or_init(|| Writer::new(self.runtime.clone()))
            .save(room, text, reply, None, html)
    }

    pub fn save_thread_draft_rich(
        &self,
        id: String,
        root: String,
        text: String,
        reply: Option<String>,
        html: Option<String>,
    ) -> Result<(), ChatError> {
        let target = EventId::parse(root).map_err(|_| ChatError::Thread)?;
        self.drafts
            .get_or_init(|| Writer::new(self.runtime.clone()))
            .save(self.joined(&id)?, text, reply, Some(target), html)
    }
}

#[uniffi::export]
pub fn can_submit(body: &str, busy: bool) -> bool {
    !busy && !body.trim().is_empty()
}

#[uniffi::export]
pub fn submission_matches(
    sent: &str,
    target: Option<String>,
    current: &str,
    selected: Option<String>,
) -> bool {
    sent == current && target == selected
}

#[test]
fn submission_snapshot() {
    assert!(!can_submit(" \n", false));
    assert!(!can_submit("a", true));
    assert!(can_submit("a", false));
    assert!(submission_matches(
        "a",
        Some("1".into()),
        "a",
        Some("1".into())
    ));
    assert!(!submission_matches(
        "a",
        Some("1".into()),
        "a",
        Some("2".into())
    ));
    assert!(!submission_matches("a", None, "b", None));
}

#[test]
fn async_writer_preserves_order_and_flushes_on_drop() {
    let runtime = shared_runtime().unwrap();
    let (_server, client, id) = runtime.block_on(async {
        let server = matrix_sdk::test_utils::mocks::MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let room = server
            .sync_joined_room(&client, ruma::room_id!("!drafts:localhost"))
            .await;
        (server, client, room.room_id().to_string())
    });
    let dir = tempfile::tempdir().unwrap();
    let entry =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    let session = Session {
        drafts: Default::default(),
        feed: Default::default(),
        client: client.clone(),
        runtime: runtime.clone(),
        store: store::Store::lock(dir.path().into(), entry).unwrap(),
    };
    session
        .save_thread_draft(id.clone(), "$root".into(), "first".into(), None)
        .unwrap();
    session
        .save_thread_draft(id.clone(), "$root".into(), "second".into(), None)
        .unwrap();
    let loaded = session
        .thread_draft(id.clone(), "$root".into())
        .unwrap()
        .expect("missing thread draft");
    assert_eq!(loaded.text, "second");

    session
        .save_draft(id.clone(), "persisted".into(), None)
        .unwrap();
    assert_eq!(session.saved_drafts().unwrap()[0].text, "persisted");
    drop(session);

    let persisted = runtime
        .block_on(
            client
                .get_room(ruma::room_id!("!drafts:localhost"))
                .unwrap()
                .load_composer_draft(None),
        )
        .unwrap()
        .expect("draft was not flushed on drop");
    assert_eq!(persisted.plain_text, "persisted");
}

#[test]
fn failed_writes_and_clears_survive_other_rooms_and_retry() {
    let runtime = shared_runtime().unwrap();
    let (_server, client, room, other) = runtime.block_on(async {
        let server = matrix_sdk::test_utils::mocks::MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let room = server
            .sync_joined_room(&client, ruma::room_id!("!one:localhost"))
            .await;
        let other = server
            .sync_joined_room(&client, ruma::room_id!("!two:localhost"))
            .await;
        (server, client, room, other)
    });
    let dir = tempfile::tempdir().unwrap();
    let entry =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    let session = Session {
        drafts: Default::default(),
        feed: Default::default(),
        client,
        runtime: runtime.clone(),
        store: store::Store::lock(dir.path().into(), entry).unwrap(),
    };
    let id = room.room_id().to_string();
    let root = "$root".to_string();
    let status = session.draft_status();
    let writer = session.drafts.get().unwrap();
    writer.reject.store(true, Ordering::Relaxed);
    session
        .save_draft(id.clone(), "first".into(), None)
        .unwrap();
    session
        .save_thread_draft(id.clone(), root.clone(), "thread".into(), None)
        .unwrap();
    assert!(matches!(session.saved_drafts(), Err(ChatError::Storage)));
    assert!(*status.borrow());
    assert!(matches!(session.pause_account(), Err(ChatError::Storage)));
    assert_eq!(
        session
            .thread_draft(id.clone(), root.clone())
            .unwrap()
            .unwrap()
            .text,
        "thread"
    );
    writer.reject.store(false, Ordering::Relaxed);
    session
        .save_draft(other.room_id().to_string(), "other".into(), None)
        .unwrap();
    assert!(session.flush_drafts().is_err());
    session
        .save_draft(id.clone(), "newer".into(), None)
        .unwrap();
    assert!(session.flush_drafts().is_err());
    session.retry_drafts().unwrap();
    session.flush_drafts().unwrap();
    assert!(!*status.borrow());
    assert_eq!(
        runtime
            .block_on(room.load_composer_draft(None))
            .unwrap()
            .unwrap()
            .plain_text,
        "newer"
    );

    writer.reject.store(true, Ordering::Relaxed);
    session
        .save_thread_draft(id.clone(), root.clone(), String::new(), None)
        .unwrap();
    assert!(session.flush_drafts().is_err());
    assert!(
        session
            .thread_draft(id.clone(), root.clone())
            .unwrap()
            .is_none()
    );
    writer.reject.store(false, Ordering::Relaxed);
    session.retry_drafts().unwrap();
    session.flush_drafts().unwrap();
    assert!(!session.draft_write_failed());
    assert!(session.thread_draft(id, root).unwrap().is_none());
}

#[test]
fn coalescing_keeps_load_and_flush_boundaries() {
    let runtime = shared_runtime().unwrap();
    let (_server, room) = runtime.block_on(async {
        let server = matrix_sdk::test_utils::mocks::MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let room = server
            .sync_joined_room(&client, ruma::room_id!("!queue:localhost"))
            .await;
        (server, room)
    });
    let mut queue = Queue::default();
    let save = || {
        Job::Save(Write {
            room: room.clone(),
            draft: None,
            root: None,
        })
    };
    for _ in 0..1000 {
        queue.push(save());
    }
    assert_eq!(queue.0.len(), 1);
    queue.push(Job::Flush(oneshot::channel().0));
    queue.push(save());
    queue.push(Job::Load(
        room.clone(),
        ruma::event_id!("$root").to_owned(),
        oneshot::channel().0,
    ));
    queue.push(save());
    assert_eq!(queue.0.len(), 5);
}
