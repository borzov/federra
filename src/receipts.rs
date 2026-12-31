use super::*;
use matrix_sdk::ruma::{
    OwnedEventId,
    api::client::receipt::create_receipt::v3::ReceiptType as SendType,
    events::receipt::{ReceiptThread, ReceiptType},
};

#[derive(Clone, Copy, uniffi::Enum)]
pub enum ReadVisibility {
    Private,
    Public,
}

#[uniffi::export]
impl Session {
    pub fn send_typing(&self, id: String, typing: bool) -> Result<(), ChatError> {
        let room = self.joined(&id)?;
        self.runtime
            .block_on(room.typing_notice(typing))
            .map_err(|_| ChatError::Network)
    }

    /// Only publish to the account owner. Never fall back to a room-wide receipt.
    pub fn mark_thread_read(
        &self,
        id: String,
        root: String,
        event_id: String,
    ) -> Result<(), ChatError> {
        let room = self.joined(&id)?;
        let posts = self.thread_history(id, root.clone())?;
        if posts.len() < 2 || posts.last().is_none_or(|p| p.id != event_id) {
            return Err(ChatError::Receipt);
        }
        let thread = ReceiptThread::Thread(EventId::parse(root).map_err(|_| ChatError::Receipt)?);
        let target = EventId::parse(event_id).map_err(|_| ChatError::Receipt)?;
        self.runtime
            .block_on(room.send_single_receipt(SendType::ReadPrivate, thread, target))
            .map_err(|_| ChatError::Receipt)
    }

    /// Never advance to messages which arrived after the user chose the action.
    pub fn mark_read(
        &self,
        id: String,
        event_id: String,
        visibility: ReadVisibility,
    ) -> Result<(), ChatError> {
        let room = self.joined(&id)?;
        let target = EventId::parse(event_id).map_err(|_| ChatError::Receipt)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        self.runtime.block_on(async {
            let (cache, _guard) = self
                .client
                .event_cache()
                .ok_or(ChatError::Storage)?
                .room(room.room_id())
                .await
                .map_err(|_| ChatError::Storage)?;
            let latest = cache
                .rfind_map_event_in_memory_by(|event| {
                    let event = event.raw().deserialize().ok()?;
                    if timeline::call_receipt(&event, me) {
                        return Some(event.event_id().to_string());
                    }
                    post(event, me).map(|p| p.id)
                })
                .await
                .map_err(|_| ChatError::Storage)?;
            if latest.as_deref() != Some(target.as_str()) {
                return Err(ChatError::Receipt);
            }
            let kind = match visibility {
                ReadVisibility::Private => SendType::ReadPrivate,
                ReadVisibility::Public => SendType::Read,
            };
            room.send_single_receipt(kind, ReceiptThread::Unthreaded, target)
                .await
                .map_err(|_| ChatError::Receipt)
        })
    }
}

pub(super) async fn own_receipts(
    room: &Room,
    me: &UserId,
    thread: ReceiptThread,
) -> Vec<OwnedEventId> {
    let mut ids = Vec::new();
    for kind in [ReceiptType::ReadPrivate, ReceiptType::Read] {
        if let Ok(Some((id, _))) = room.load_user_receipt(kind, &thread, me).await {
            ids.push(id);
        }
    }
    ids
}

/// Both views provide oldest-first posts. Only count replies loaded in that view.
pub(super) async fn thread_counts(room: &Room, me: &UserId, posts: &mut [Post]) {
    let mut groups = std::collections::HashMap::<String, Vec<usize>>::new();
    for (i, p) in posts.iter().enumerate() {
        if let Some(root) = &p.thread_root {
            groups.entry(root.clone()).or_default().push(i);
        }
    }
    if groups.is_empty() {
        return;
    }
    let mut read_until = 0;
    for id in own_receipts(room, me, ReceiptThread::Unthreaded).await {
        if let Some(i) = posts.iter().position(|p| p.id == id.as_str()) {
            read_until = read_until.max(i + 1);
        } else if let Some(cache) = room.client().event_cache()
            && let Ok((cache, _guard)) = cache.room(room.room_id()).await
            && let Ok(Some(event)) = cache.find_event(&id).await
            && let Ok(event) = event.raw().deserialize()
        {
            // A room-wide receipt can point outside the discussion.
            let ts = u64::from(event.origin_server_ts().0);
            read_until = read_until.max(posts.iter().take_while(|p| p.timestamp < ts).count());
        }
    }
    for i in 0..posts.len() {
        let Some(indices) = groups.remove(&posts[i].id) else {
            continue;
        };
        posts[i].thread_replies = indices.len() as u64;
        if indices
            .last()
            .is_none_or(|&j| j < read_until || posts[j].mine)
        {
            continue;
        }
        let Ok(root) = EventId::parse(&posts[i].id) else {
            continue;
        };
        let ids = own_receipts(room, me, ReceiptThread::Thread(root)).await;
        posts[i].thread_unread = indices
            .into_iter()
            .rev()
            .take_while(|&j| {
                j >= read_until
                    && !posts[j].mine
                    && !ids.iter().any(|id| id.as_str() == posts[j].id)
            })
            .count() as u64;
    }
}

// The SDK exposes one lookup per user or event. For small rooms, match
// receipt IDs during the existing reverse scan, even across many pages.
pub(super) enum Boundaries {
    Users {
        pending: std::collections::HashMap<OwnedEventId, Vec<String>>,
        found: Vec<(usize, String)>,
    },
    Recent(Vec<(OwnedEventId, usize)>),
}

const THREADS: [ReceiptThread; 2] = [ReceiptThread::Unthreaded, ReceiptThread::Main];

impl Boundaries {
    pub(super) async fn load(room: &Room, me: &UserId) -> Self {
        let count = room.joined_members_count();
        if (1..=16).contains(&count)
            && let Ok(users) = room.joined_user_ids().await
            // A partial sync can omit our own membership event.
            && users.iter().filter(|u| *u != me).count() as u64 == count - 1
        {
            let mut ids = std::collections::HashMap::<_, Vec<String>>::new();
            for user in users.into_iter().filter(|u| u != me) {
                for thread in THREADS {
                    if let Ok(Some((id, _))) = room
                        .load_user_receipt(ReceiptType::Read, &thread, &user)
                        .await
                    {
                        ids.entry(id).or_default().push(user.to_string());
                    }
                }
            }
            return Self::Users {
                pending: ids,
                found: Vec::new(),
            };
        }
        Self::Recent(Vec::new())
    }

    pub(super) fn record(&mut self, id: &EventId, newer: usize) {
        match self {
            Self::Users { pending, found } => {
                if let Some(users) = pending.remove(id) {
                    found.extend(users.into_iter().map(|user| (newer, user)));
                }
            }
            Self::Recent(events) if events.len() < timeline::PAGE => {
                events.push((id.to_owned(), newer))
            }
            _ => {}
        }
    }

    pub(super) async fn apply(
        self,
        room: &Room,
        me: &UserId,
        posts: &mut [Post],
    ) -> (Vec<String>, Vec<String>) {
        let Some(oldest) = posts.iter().rposition(|p| p.system.is_none() && p.mine) else {
            return Default::default();
        };
        let found = match self {
            Self::Users { found, .. } => found,
            Self::Recent(events) => {
                let mut found = Vec::new();
                for (id, newer) in events {
                    if newer > oldest {
                        break;
                    }
                    for thread in THREADS {
                        if let Ok(readers) = room
                            .load_event_receipts(ReceiptType::Read, &thread, &id)
                            .await
                        {
                            found.extend(
                                readers
                                    .into_iter()
                                    .filter(|(user, _)| user != me)
                                    .map(|(user, _)| (newer, user.to_string())),
                            );
                        }
                    }
                }
                found
            }
        };
        // Both scans run newest first. A public receipt also covers earlier posts.
        let mut found = found.into_iter().peekable();
        let mut seen = std::collections::HashSet::new();
        let mut readers = Vec::new();
        let group = room.joined_members_count() > 2 && room.direct_targets_length() == 0;
        let mut active = std::collections::HashSet::new();
        let mut activity = Vec::new();
        for (index, post) in posts.iter_mut().enumerate() {
            if post.system.is_some() {
                continue;
            }
            if !post.mine {
                // An ordinary message is evidence of activity, never a public read.
                if group
                    && post.thread_root.is_none()
                    && !post.undecrypted
                    && matches!(
                        post.protection,
                        MessageProtection::Plain
                            | MessageProtection::Verified
                            | MessageProtection::Signed
                    )
                    && active.insert(post.sender.clone())
                {
                    activity.push(post.sender.clone());
                }
                continue;
            }
            while found.peek().is_some_and(|(at, _)| *at <= index) {
                let (_, id) = found.next().unwrap();
                if seen.insert(id.clone()) {
                    if group && active.insert(id.clone()) {
                        activity.push(id.clone());
                    }
                    readers.push(id);
                }
            }
            if post.thread_root.is_none() {
                post.activity_count = activity.len() as u64;
            }
            post.seen = !readers.is_empty();
            post.reader_count = readers.len() as u64;
            // Keep the per-message preview bounded. Full lists share one prefix per page.
            post.readers = readers.iter().take(16).cloned().collect();
        }
        (readers, activity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matrix_sdk::{ruma::event_id, test_utils::mocks::MatrixMockServer};
    use serde_json::json;

    #[test]
    fn public_readers_share_page_prefixes_and_exclude_private_and_own_receipts() {
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            let client = server.client_builder().build().await;
            let room = server.sync_default_joined_room(&client).await;
            let me = client.user_id().unwrap();
            let events = ["$old", "$recent", "$latest"].map(|event| {
                json!({"type":"m.room.message","event_id":event,"sender":me,
                    "origin_server_ts":123,"content":{"body":"test","msgtype":"m.text"}})
            });
            let mut readers = json!({});
            for i in 0..20 {
                readers[format!("@reader{i}:test")] = json!({"ts":124});
            }
            server
                .mock_sync()
                .ok_json(json!({"next_batch":"receipt","rooms":{"join":{
                    (room.room_id().as_str()):{
                        "summary":{"m.joined_member_count":22},
                        "timeline":{"events":events},
                        "ephemeral":{"events":[{"type":"m.receipt","content":{
                            "$old":{"m.read":readers},
                            "$recent":{"m.read":{"@reader0:test":{"ts":125,"thread_id":"main"}}},
                            "$latest":{"m.read":{(me.as_str()):{"ts":126}},
                                "m.read.private":{"@private:test":{"ts":126}}}
                        }}]}
                    }
                }}}))
                .mount()
                .await;
            client
                .sync_once(SyncSettings::new().timeout(Duration::ZERO))
                .await
                .unwrap();
            let page = timeline::read(
                &client,
                room.room_id().as_str(),
                100,
                false,
                None,
                &mut Default::default(),
            )
            .await
            .unwrap();
            assert_eq!(page.people.readers.len(), 20);
            assert_eq!(page.people.readers[0], "@reader0:test");
            assert!(
                page.people
                    .readers
                    .iter()
                    .all(|id| id.starts_with("@reader"))
            );
            assert_eq!(page.posts[0].reader_count, 20);
            assert_eq!(page.posts[0].readers.len(), 16);
            assert_eq!(page.posts[1].reader_count, 1);
            assert_eq!(page.posts[2].reader_count, 0);
        });
    }

    #[test]
    fn group_activity_distinguishes_later_senders_from_confirmed_readers() {
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            let client = server.client_builder().build().await;
            let room = server.sync_default_joined_room(&client).await;
            let me = client.user_id().unwrap().as_str();
            let events = [("$sent",me), ("$reply","@b:test"), ("$again","@b:test"), ("$latest",me)]
                .map(|(id,sender)| json!({"type":"m.room.message","event_id":id,"sender":sender,
                    "origin_server_ts":123,"content":{"body":"test","msgtype":"m.text"}}));
            server.mock_sync().ok_json(json!({"next_batch":"activity","rooms":{"join":{
                (room.room_id().as_str()):{"summary":{"m.joined_member_count":3},
                  "timeline":{"events":events},"ephemeral":{"events":[{"type":"m.receipt","content":{
                    "$sent":{"m.read":{"@a:test":{"ts":124}}}
                  }}]}}
            }}})).mount().await;
            client.sync_once(SyncSettings::new().timeout(Duration::ZERO)).await.unwrap();
            let page = timeline::read(&client, room.room_id().as_str(), 50, false, None, &mut Default::default()).await.unwrap();
            assert_eq!(page.people.readers, ["@a:test"]);
            assert_eq!(page.people.activity, ["@b:test","@a:test"]);
            assert_eq!(page.posts[0].reader_count, 1);
            assert_eq!(page.posts[0].activity_count, 2);
            assert_eq!(page.posts[3].activity_count, 0);
            assert!(!page.posts[3].seen);
        });
    }

    #[test]
    fn call_receipts_cover_the_hidden_end_but_never_a_newer_message() {
        let runtime = shared_runtime().unwrap();
        let (server, client, id) = runtime.block_on(async {
            let server = MatrixMockServer::new().await;
            let client = server.client_builder().build().await;
            let room = server.sync_default_joined_room(&client).await;
            (server, client, room.room_id().to_string())
        });
        let dir = tempfile::tempdir().unwrap();
        let entry =
            keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        let session = Session {
            runtime,
            client,
            drafts: Default::default(),
            feed: Default::default(),
            store: store::Store::lock(dir.path().into(), entry).unwrap(),
        };
        let sync = |event: &str, kind: &str, content: serde_json::Value| {
            session.runtime.block_on(async {
                let _sync = server
                    .mock_sync()
                    .ok_json(json!({"next_batch":event,"rooms":{"join":{
                        (&id):{"timeline":{"events":[{
                            "type":kind,"event_id":event,"sender":"@reader:localhost",
                            "origin_server_ts":123,"content":content
                        }]}}
                    }}}))
                    .mount_as_scoped()
                    .await;
                session
                    .client
                    .sync_once(SyncSettings::new().timeout(Duration::ZERO))
                    .await
                    .unwrap();
            });
        };
        let message = json!({"msgtype":"m.text","body":"text"});
        sync("$text", "m.room.message", message.clone());
        sync(
            "$ring",
            "m.rtc.notification",
            json!({"sender_ts":123,"lifetime":60000,"notification_type":"ring"}),
        );
        let read =
            |event: &str| session.mark_read(id.clone(), event.into(), ReadVisibility::Private);
        session.runtime.block_on(async {
            for target in [event_id!("$ring"), event_id!("$end")] {
                server
                    .mock_send_receipt(SendType::ReadPrivate)
                    .match_event_id(target)
                    .ok()
                    .expect(1)
                    .mount()
                    .await;
            }
            server
                .mock_send_receipt(SendType::Read)
                .ok()
                .expect(0)
                .mount()
                .await;
        });
        assert!(matches!(read("$text"), Err(ChatError::Receipt)));
        read("$ring").unwrap();
        sync("$end", "org.federra.rtc.leave", json!({"id":"session"}));
        let chat = session
            .cached_chats()
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        assert_eq!(chat.latest_event.as_deref(), Some("$end"));
        assert_eq!(chat.preview.as_deref(), Some("text"));
        let load = |limit| {
            session
                .runtime
                .block_on(timeline::read(
                    &session.client,
                    &id,
                    limit,
                    false,
                    None,
                    &mut Default::default(),
                ))
                .unwrap()
        };
        for limit in [1, 50] {
            let page = load(limit);
            assert_eq!(page.posts.last().unwrap().id, "$ring");
            assert_eq!(page.call_end.as_deref(), Some("$end"));
        }
        assert!(matches!(read("$ring"), Err(ChatError::Receipt)));
        read("$end").unwrap();
        sync("$new", "m.room.message", message);
        assert!(matches!(read("$end"), Err(ChatError::Receipt)));
        assert!(load(50).call_end.is_none());
        session.runtime.block_on(server.verify_and_reset());
    }

    #[test]
    fn private_failure_never_falls_back_to_public_or_advances_to_new_arrivals() {
        let runtime = shared_runtime().unwrap();
        let (server, client, id) = runtime.block_on(async {
            let server = MatrixMockServer::new().await;
            let client = server.client_builder().build().await;
            let room = server.sync_default_joined_room(&client).await;
            let id = room.room_id().to_string();
            let events = ["$old", "$latest"].map(|event| {
                json!({
                    "type":"m.room.message","event_id":event,"sender":"@reader:localhost",
                    "origin_server_ts":1,"content":{"msgtype":"m.text","body":"test"}
                })
            });
            server
                .mock_sync()
                .ok_json(json!({"next_batch":"two","rooms":{"join":{
                    (&id):{"timeline":{"events":events}}
                }}}))
                .mount()
                .await;
            client
                .sync_once(SyncSettings::new().timeout(Duration::ZERO))
                .await
                .unwrap();
            server
                .mock_send_receipt(SendType::Read)
                .ok()
                .expect(0)
                .mount()
                .await;
            server
                .mock_send_receipt(SendType::ReadPrivate)
                .match_event_id(event_id!("$latest"))
                .respond_with_code_and_json(
                    400,
                    json!({"errcode":"M_UNRECOGNIZED","error":"unsupported"}),
                )
                .expect(1)
                .mount()
                .await;
            (server, client, id)
        });
        let dir = tempfile::tempdir().unwrap();
        let entry =
            keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        let session = Session {
            runtime,
            client,
            drafts: Default::default(),
            feed: Default::default(),
            store: store::Store::lock(dir.path().into(), entry).unwrap(),
        };
        assert!(matches!(
            session.mark_read(id.clone(), "$old".into(), ReadVisibility::Public),
            Err(ChatError::Receipt)
        ));
        assert!(matches!(
            session.mark_read(id, "$latest".into(), ReadVisibility::Private),
            Err(ChatError::Receipt)
        ));
        session.runtime.block_on(server.verify_and_reset());
    }

    #[test]
    fn receipt_on_hidden_event_covers_earlier_but_not_newer_messages_after_paging() {
        Runtime::new().unwrap().block_on(async {
            let server=MatrixMockServer::new().await;
            let client=server.client_builder().build().await;
            let room=server.sync_default_joined_room(&client).await;
            let me=client.user_id().unwrap();
            let reader="@reader:localhost";
            let mut events=vec![
                json!({"type":"m.room.message","event_id":"$before","sender":me,"origin_server_ts":123,
                    "content":{"body":"before","msgtype":"m.text"}}),
                json!({"type":"m.reaction","event_id":"$hidden","sender":me,"origin_server_ts":124,
                    "content":{"m.relates_to":{"rel_type":"m.annotation","event_id":"$before","key":"🔥"}}})
            ];
            for i in 0..55 {
                events.push(json!({"type":"m.room.message","event_id":format!("$after{i}"),"sender":me,
                    "origin_server_ts":125+i,"content":{"body":"after","msgtype":"m.text"}}));
            }
            events.push(json!({"type":"m.room.message","event_id":"$incoming","sender":reader,"origin_server_ts":205,
                "content":{"body":"incoming","msgtype":"m.text"}}));
            server.mock_sync().ok_json(json!({"next_batch":"receipt","rooms":{"join":{
                (room.room_id().as_str()):{
                    "summary":{"m.joined_member_count":2},
                    "state":{"events":[{"type":"m.room.member","event_id":"$joined","sender":reader,"state_key":reader,
                        "origin_server_ts":1,"content":{"membership":"join"}}]},
                    "timeline":{"events":events},
                    "ephemeral":{"events":[{"type":"m.receipt","content":{
                        "$hidden":{"m.read":{(reader):{"ts":127,"thread_id":"main"}}},
                        "$after54":{"m.read":{(me.as_str()):{"ts":199}}}
                    }}]}
                }
            }}})).mount().await;
            client.sync_once(SyncSettings::new().timeout(Duration::ZERO)).await.unwrap();
            let page=timeline::read(&client,room.room_id().as_str(),100,false,None,&mut Default::default()).await.unwrap();
            assert_eq!(page.posts.len(),57);
            assert_eq!(page.first_unread.as_deref(),Some("$incoming"));
            assert!(page.posts[0].seen);
            assert_eq!(page.posts[0].readers, [reader]);
            assert_eq!(page.posts[0].reader_count, 1);
            assert!(page.posts[1..].iter().all(|p| p.readers.is_empty()));
            assert!(page.posts[1..].iter().all(|p| !p.seen));
        });
    }
}
