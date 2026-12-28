//! One ordered async writer per device keeps SQLite work off the UI thread.
use super::*;
use matrix_sdk::{ComposerDraft, ComposerDraftType, ruma::OwnedEventId};
use tokio::{
    sync::{mpsc, oneshot},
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
    Flush(oneshot::Sender<()>),
    Save(Room, Option<ComposerDraft>, Option<OwnedEventId>),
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

pub(super) struct Writer {
    runtime: tokio::runtime::Handle,
    sender: Option<mpsc::UnboundedSender<Job>>,
    worker: Option<JoinHandle<()>>,
}

impl Writer {
    pub(super) fn new(runtime: tokio::runtime::Handle) -> Self {
        let (sender, mut jobs) = mpsc::unbounded_channel::<Job>();
        let worker = runtime.spawn(async move {
            while let Some(job) = jobs.recv().await {
                match job {
                    Job::Flush(tx) => {
                        let _ = tx.send(());
                    }
                    Job::Load(room, root, tx) => {
                        let draft = room
                            .load_composer_draft(Some(&root))
                            .await
                            .map_err(|_| ChatError::Storage);
                        let _ = tx.send(draft);
                    }
                    Job::Save(room, draft, root) => {
                        let result = match draft {
                            Some(draft) => room.save_composer_draft(draft, root.as_deref()).await,
                            None => room.clear_composer_draft(root.as_deref()).await,
                        };
                        if result.is_err() {
                            eprintln!("{}", crate::tr::could_not_save_your_draft_on_this());
                        }
                    }
                }
            }
        });
        Self {
            runtime,
            sender: Some(sender),
            worker: Some(worker),
        }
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
        self.sender
            .as_ref()
            .ok_or(ChatError::Storage)?
            .send(Job::Save(room, draft, root))
            .map_err(|_| ChatError::Storage)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.sender.take();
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

#[uniffi::export]
impl Session {
    /// Load once at startup, before the composer accepts edits.
    pub fn saved_drafts(&self) -> Result<Vec<SavedDraft>, ChatError> {
        self.runtime.block_on(async {
            // A live background session may still have the last keystroke queued.
            if let Some(writer) = self.drafts.get() {
                let (tx, rx) = oneshot::channel();
                writer
                    .sender
                    .as_ref()
                    .ok_or(ChatError::Storage)?
                    .send(Job::Flush(tx))
                    .map_err(|_| ChatError::Storage)?;
                rx.await.map_err(|_| ChatError::Storage)?;
            }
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
            .sender
            .as_ref()
            .ok_or(ChatError::Storage)?
            .send(Job::Load(self.joined(&id)?, target, tx))
            .map_err(|_| ChatError::Storage)?;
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
