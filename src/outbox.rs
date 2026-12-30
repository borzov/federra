//! The SDK stores the transaction ID and encrypts the event when sending.
use super::*;
use matrix_sdk::{
    QueueWedgeError, encryption::VerificationState, ruma::events::AnyMessageLikeEventContent,
    send_queue::LocalEchoContent,
};

pub(super) fn send_error(error: &QueueWedgeError) -> ChatError {
    match error {
        QueueWedgeError::CrossVerificationRequired => ChatError::VerifySession,
        QueueWedgeError::IdentityViolations { .. } => ChatError::VerifyRecipient,
        QueueWedgeError::InsecureDevices { .. } => ChatError::RecipientDevices,
        _ => ChatError::Send,
    }
}

fn session_help(state: VerificationState, has_identity: Option<bool>) -> Option<String> {
    if state != VerificationState::Unverified {
        return None;
    }
    Some(if has_identity == Some(false) {
        tr::no_account_identity_available_wait_for_sync().into()
    } else {
        ChatError::VerifySession.to_string()
    })
}

pub(super) async fn readiness(session: &Session, room: &Room) -> Option<String> {
    if !room.encryption_state().is_encrypted()
        || session.active_security_settings().allow_unverified_devices
    {
        return None;
    }
    let encryption = session.client.encryption();
    let state = encryption.verification_state().get();
    if state != VerificationState::Unverified {
        return None;
    }
    let own = encryption
        .get_user_identity(session.client.user_id()?)
        .await
        .ok();
    session_help(state, own.map(|id| id.is_some()))
}

#[derive(Clone, uniffi::Record)]
pub struct PendingMessage {
    pub id: String,
    pub body: String,
    pub failed: bool,
    pub reason: Option<String>,
    pub thread_root: Option<String>,
}

pub(super) fn mentions(text: &str) -> matrix_sdk::ruma::events::Mentions {
    let ids = text
        .split_whitespace()
        .filter(|word| word.starts_with('@'))
        .filter_map(|word| {
            let id = word.trim_end_matches(['.', ',', '!', '?', ';', ')', '…']);
            UserId::parse(id).ok()
        });
    matrix_sdk::ruma::events::Mentions::with_user_ids(ids)
}

pub(super) fn content(
    body: String,
    reply_to: Option<String>,
) -> Result<RoomMessageEventContent, ChatError> {
    rich_content(body, reply_to, None)
}

pub(super) fn rich_content(
    body: String,
    reply_to: Option<String>,
    html: Option<String>,
) -> Result<RoomMessageEventContent, ChatError> {
    let mut content = RoomMessageEventContent::new(formatting::outgoing(
        text::message(body).ok_or(ChatError::Empty)?,
        html,
    )?);
    content.mentions = Some(mentions(content.body()));
    if let Some(target) = reply_to {
        let event_id = EventId::parse(target).map_err(|_| ChatError::Send)?;
        content.relates_to = Some(Relation::Reply(Reply::with_event_id(event_id)));
    }

    Ok(content)
}

async fn enqueue(
    room: &Room,
    body: String,
    reply_to: Option<String>,
    html: Option<String>,
) -> Result<String, ChatError> {
    queue_content(room, rich_content(body, reply_to, html)?).await
}

pub(super) async fn queue_content(
    room: &Room,
    message: RoomMessageEventContent,
) -> Result<String, ChatError> {
    let handle = room
        .send_queue()
        .send(message.into())
        .await
        .map_err(|_| ChatError::Send)?;
    Ok(handle.transaction_id().to_string())
}

pub(super) async fn pending(room: &Room) -> Result<Vec<PendingMessage>, ChatError> {
    let queue = room.send_queue();
    let (events, _) = queue.subscribe().await.map_err(|_| ChatError::Storage)?;
    let mut result = Vec::new();
    for echo in events {
        if let LocalEchoContent::Event {
            serialized_event,
            send_error,
            ..
        } = echo.content
        {
            let (body, thread_root) = match serialized_event
                .deserialize()
                .map_err(|_| ChatError::Storage)?
            {
                AnyMessageLikeEventContent::RoomMessage(message) => {
                    (message.body().to_owned(), threads::links(&message).0)
                }
                AnyMessageLikeEventContent::Sticker(message) => (message.body, None),
                _ => continue,
            };
            result.push(PendingMessage {
                id: echo.transaction_id.to_string(),
                body,
                thread_root,
                reason: send_error
                    .as_ref()
                    .map(self::send_error)
                    .filter(|error| !matches!(error, ChatError::Send))
                    .map(|error| error.to_string()),
                failed: send_error.is_some() || !queue.is_enabled(),
            });
        }
    }
    Ok(result)
}

#[derive(Clone, Copy, uniffi::Enum)]
pub enum QueueAction {
    Retry,
    Cancel,
}

async fn change(room: &Room, id: &str, action: QueueAction) -> Result<(), ChatError> {
    let queue = room.send_queue();
    let (events, _) = queue.subscribe().await.map_err(|_| ChatError::Storage)?;
    let echo = events
        .into_iter()
        .find(|e| e.transaction_id.as_str() == id)
        .ok_or(ChatError::Send)?;
    let LocalEchoContent::Event {
        send_handle,
        send_error,
        ..
    } = echo.content
    else {
        return Err(ChatError::Send);
    };
    if matches!(action, QueueAction::Retry) {
        if send_error.is_some() {
            send_handle.unwedge().await.map_err(|_| ChatError::Send)?;
        }
        queue.set_enabled(true);
    } else if !send_handle.abort().await.map_err(|_| ChatError::Send)? {
        return Err(ChatError::Send);
    }
    Ok(())
}

#[uniffi::export]
impl Session {
    pub fn enqueue_message(
        &self,
        id: String,
        body: String,
        reply_to: Option<String>,
    ) -> Result<String, ChatError> {
        self.enqueue_message_rich(id, body, reply_to, None)
    }

    pub fn change_pending(
        &self,
        id: String,
        transaction: String,
        action: QueueAction,
    ) -> Result<(), ChatError> {
        self.runtime
            .block_on(change(&self.room(&id)?, &transaction, action))
    }
}

#[uniffi::export]
impl Session {
    pub fn enqueue_message_rich(
        &self,
        id: String,
        body: String,
        reply_to: Option<String>,
        html: Option<String>,
    ) -> Result<String, ChatError> {
        self.runtime
            .block_on(enqueue(&self.room(&id)?, body, reply_to, html))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matrix_sdk::{ruma::event_id, test_utils::mocks::MatrixMockServer};

    #[test]
    fn security_failures_are_actionable_and_distinct_from_network_errors() {
        use matrix_sdk::{QueueWedgeError as W, encryption::VerificationState as V};
        assert!(matches!(
            send_error(&W::CrossVerificationRequired),
            ChatError::VerifySession
        ));
        assert!(matches!(
            send_error(&W::IdentityViolations { users: Vec::new() }),
            ChatError::VerifyRecipient
        ));
        assert!(matches!(
            send_error(&W::InsecureDevices {
                user_device_map: Default::default()
            }),
            ChatError::RecipientDevices
        ));
        let network = W::GenericApiError {
            msg: "private details".into(),
        };
        assert!(matches!(send_error(&network), ChatError::Send));
        assert!(!send_error(&network).to_string().contains("private details"));
        assert!(session_help(V::Verified, Some(true)).is_none());
        assert!(session_help(V::Unknown, None).is_none());
        let missing = session_help(V::Unverified, Some(false)).unwrap();
        let verify = session_help(V::Unverified, Some(true)).unwrap();
        assert_ne!(missing, verify);
    }

    #[test]
    fn failed_send_reuses_the_transaction_when_retried() {
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            let client = server.client_builder().build().await;
            let room = server.sync_default_joined_room(&client).await;
            server.mock_room_state_encryption().plain().mount().await;
            server
                .mock_room_send()
                .respond_with_code_and_json(
                    403,
                    serde_json::json!({"errcode":"M_FORBIDDEN","error":"denied"}),
                )
                .mock_once()
                .mount()
                .await;
            server
                .mock_room_send()
                .ok(event_id!("$ok"))
                .expect(1)
                .mount()
                .await;
            let txn = enqueue(&room, "retry".into(), None, None).await.unwrap();
            tokio::time::timeout(Duration::from_secs(8), async {
                loop {
                    if pending(&room).await.unwrap().iter().any(|e| e.failed) {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
                change(&room, &txn, QueueAction::Retry).await.unwrap();
                while !pending(&room).await.unwrap().is_empty() {
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
            })
            .await
            .unwrap();
            let requests = server.server().received_requests().await.unwrap();
            assert_eq!(
                requests
                    .iter()
                    .filter(|r| r.url.path().ends_with(&txn))
                    .count(),
                2
            );
            server.verify_and_reset().await;
        });
    }

    #[test]
    fn offline_reply_survives_restart_and_cancel_removes_only_its_target() {
        let rt = Runtime::new().unwrap();
        rt.block_on(async {
            let server = MatrixMockServer::new().await;
            let dir = tempfile::tempdir().unwrap();
            let open = || {
                backup::client_builder()
                    .homeserver_url(server.uri())
                    .sqlite_store(dir.path(), Some("fixture"))
                    .build()
            };
            server.mock_versions().ok().mount().await;
            server.mock_login().ok().expect(1).mount().await;
            let client = open().await.unwrap();
            client
                .matrix_auth()
                .login_username("example", "fixture")
                .send()
                .await
                .unwrap();
            client.send_queue().set_enabled(false).await;
            let room = server.sync_default_joined_room(&client).await;
            let id = room.room_id().to_owned();
            let saved = client.matrix_auth().session().unwrap();
            let writer = drafts::Writer::new(tokio::runtime::Handle::current());
            writer.save(room.clone(), "old".into(), None, None, None).unwrap();
            writer.save(room.clone(), "  набросок 🦀\n".into(), Some("$source".into()), None, Some("  <strong>набросок</strong> 🦀\n".into())).unwrap();
            assert!(writer.save(room.clone(), "bad".into(), Some("invalid".into()), None, None).is_err());
            writer.save(room.clone(), "ветка".into(), Some("$inner".into()), Some(event_id!("$root").to_owned()), Some("<em>ветка</em>".into())).unwrap();
            drop(writer);
            let first = enqueue(&room, "первое".into(), Some("$source".into()), Some("<strong>первое</strong>".into()))
                .await
                .unwrap();
            let second = enqueue(&room, "лишнее".into(), None, None).await.unwrap();
            assert!(enqueue(&room, " ".into(), None, None).await.is_err());
            assert!(
                enqueue(&room, "ответ".into(), Some("bad".into()), None)
                    .await
                    .is_err()
            );
            assert_eq!(pending(&room).await.unwrap().len(), 2);
            change(&room, &second, QueueAction::Cancel).await.unwrap();
            assert!(change(&room, &second, QueueAction::Cancel).await.is_err());
            let mut threaded = content("обсуждение".into(), None).unwrap();
            threaded.relates_to = Some(Relation::Thread(matrix_sdk::ruma::events::relation::Thread::plain(
                event_id!("$root").to_owned(), event_id!("$latest").to_owned()
            )));
            let txn = queue_content(&room, threaded).await.unwrap();
            use matrix_sdk::media::{MediaFormat, MediaRequestParameters, store::IgnoreMediaRetentionPolicy};
            let file = MediaRequestParameters {
                source: ruma::events::room::MediaSource::Plain("mxc://example.com/fixture-018.pdf".into()),
                format: MediaFormat::File,
            };
            let attachment = b"attachment-018-synthetic";
            client.media_store().lock().await.unwrap()
                .add_media_content(&file, attachment.to_vec(), IgnoreMediaRetentionPolicy::No)
                .await.unwrap();
            // Wait for SQLite to release byte-range locks before reading files on Windows.
            client.pause().await.unwrap();
            drop(room);
            drop(client);
            for entry in std::fs::read_dir(dir.path()).unwrap() {
                let path = entry.unwrap().path();
                if !path.is_file() { continue; }
                let Some(bytes) = crate::tests::read_profile_file(&path) else { continue; };
                for (category, sample) in [
                    ("queue", "первое".as_bytes()), ("reply", b"$source"),
                    ("filename", b"fixture-018.pdf"), ("attachment", attachment),
                ] {
                    assert!(!bytes.windows(sample.len()).any(|s| s == sample), "plaintext {category}");
                }
            }
            let restored = open().await.unwrap();
            restored.send_queue().set_enabled(false).await;
            restored.restore_session(saved).await.unwrap();
            let room = restored.get_room(&id).unwrap();
            let draft = room.load_composer_draft(None).await.unwrap().unwrap();
            assert_eq!(draft.html_text.as_deref(), Some("  <strong>набросок</strong> 🦀\n"));
            assert_eq!(draft.plain_text, "  набросок 🦀\n");
            assert!(matches!(draft.draft_type, matrix_sdk::ComposerDraftType::Reply{event_id} if event_id.as_str()=="$source"));
            let writer = drafts::Writer::new(tokio::runtime::Handle::current());
            writer.save(room.clone(), String::new(), None, None, None).unwrap();
            drop(writer);
            assert!(room.load_composer_draft(None).await.unwrap().is_none());
            let thread = room.load_composer_draft(Some(event_id!("$root"))).await.unwrap().unwrap();
            assert_eq!(thread.html_text.as_deref(), Some("<em>ветка</em>"));
            assert_eq!(thread.plain_text, "ветка");
            assert!(matches!(thread.draft_type, matrix_sdk::ComposerDraftType::Reply{event_id} if event_id.as_str()=="$inner"));
            let items = pending(&room).await.unwrap();
            assert_eq!(items.len(), 2);
            let item = items.iter().find(|p| p.id == txn).unwrap();
            assert_eq!(item.thread_root.as_deref(), Some("$root"));
            change(&room, &txn, QueueAction::Cancel).await.unwrap();
            let items = pending(&room).await.unwrap();
            assert_eq!(items.len(), 1);
            assert!(items[0].thread_root.is_none());
            assert_eq!(items[0].id, first);
            assert_eq!(items[0].body, "первое");
            server.mock_room_state_encryption().plain().mount().await;
            server
                .mock_room_send()
                .body_matches_partial_json(serde_json::json!({
                    "body":"первое","formatted_body":"<strong>первое</strong>","m.relates_to":{"m.in_reply_to":{"event_id":"$source"}}
                }))
                .ok(event_id!("$sent"))
                .expect(1)
                .mount()
                .await;
            restored.send_queue().set_enabled(true).await;
            tokio::time::timeout(Duration::from_secs(8), async {
                while !pending(&room).await.unwrap().is_empty() {
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
            })
            .await
            .unwrap();
            let requests = server.server().received_requests().await.unwrap();
            assert!(requests.iter().any(|r| r.url.path().ends_with(&first)));
            server.verify_and_reset().await;
        });
    }
}

#[test]
fn mentions_are_explicit_matrix_ids_not_handles_or_room_pings() {
    let text = "@bob:example.org, @bob:example.org @ann:chat.local:8448! @room @bad \
                user@bob:example.net https://example.net/@bob:example.net";
    let msg = content(text.into(), Some("$reply".into())).unwrap();
    let json = serde_json::to_value(msg).unwrap();
    assert_eq!(json["body"], text);
    assert_eq!(
        json["m.mentions"],
        serde_json::json!({"user_ids":["@ann:chat.local:8448","@bob:example.org"]})
    );
    assert_eq!(json["m.relates_to"]["m.in_reply_to"]["event_id"], "$reply");
    let plain = content("@room".into(), None).unwrap();
    assert_eq!(
        serde_json::to_value(plain).unwrap()["m.mentions"],
        serde_json::json!({})
    );
}

#[test]
fn hidden_mentions_do_not_ping_or_leak_into_plain_text() {
    let message = rich_content(
        "@bob:example.org @ann:example.org".into(),
        None,
        Some("@bob:example.org <span data-mx-spoiler>@ann:example.org</span>".into()),
    )
    .unwrap();
    let json = serde_json::to_value(message).unwrap();
    assert_eq!(
        json["m.mentions"]["user_ids"],
        serde_json::json!(["@bob:example.org"])
    );
    assert!(!json["body"].as_str().unwrap().contains("@ann"));
    assert!(json["formatted_body"].as_str().unwrap().contains("@ann"));
}
