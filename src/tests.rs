use super::*;
use matrix_sdk::{ruma::event_id, test_utils::mocks::MatrixMockServer};
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #[test]
    fn preserves_every_nonblank_message(body in ".*\\S.*") {
        prop_assert_eq!(text::message(body.clone()), Some(body));
    }
}

#[test]
fn mention_insertion_preserves_the_draft() {
    for (before, after) in [
        ("", "@a:example.org "),
        ("текст", "текст @a:example.org "),
        ("🦀\n", "🦀\n@a:example.org "),
    ] {
        assert_eq!(
            append_mention(before.into(), "@a:example.org".into()),
            after
        );
    }
}

#[test]
fn sync_read_and_send() {
    let runtime = Runtime::new().unwrap();
    let (server, client, id) = runtime.block_on(async {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let room = server.sync_default_joined_room(&client).await;
        server.mock_room_state_encryption().plain().mount().await;
        server
            .mock_sync()
            .ok_json(json!({"next_batch":"next","presence":{"events":[
                {"type":"m.presence","sender":"@bob:localhost","content":{"presence":"online"}},
                {"type":"m.presence","sender":"@other:localhost","content":{"presence":"online"}}
            ]},"rooms":{"join":{
                (room.room_id().as_str()):{"summary":{"m.joined_member_count":2},"state":{"events":[
                    {"type":"m.room.member","sender":"@bob:localhost","state_key":"@bob:localhost",
                    "event_id":"$bob","origin_server_ts":111,"content":{"displayname":"Борис","membership":"join"}}
                ]},"timeline":{"prev_batch":"before","limited":true,"events":[{
                    "event_id":"$new", "sender":"@bob:localhost", "origin_server_ts":123,
                    "type":"m.room.message", "content":{"body":"Встреча в пятницу","msgtype":"m.text"}
                }]}}
            }}}))
            .mount()
            .await;
        server
            .mock_room_send()
            .body_matches_partial_json(
                json!({"body":"три","m.relates_to":{"m.in_reply_to":{"event_id":"$new"}}}),
            )
            .ok(event_id!("$sent"))
            .expect(1)
            .mount()
            .await;
        let message = |id: &str, body: &str| {
            json!({
                "event_id":id, "sender":"@bob:localhost", "origin_server_ts":123,
                "room_id":room.room_id(), "type":"m.room.message",
                "content":{"body":body,"msgtype":"m.text"}
            })
        };
        server.mock_room_messages().match_from("before").ok_json(json!({
            "start":"before","chunk":[message("$new","Встреча в пятницу"),message("$old","один"),message("$first","ноль")]
        })).expect(1).mount().await;
        server.mock_room_messages().match_limit(50).ok_json(json!({"start":"unexpected","chunk":[]})).expect(0).mount().await;
        server.mock_create_room().body_matches_partial_json(json!({
            "name":"Алтай", "preset":"private_chat","invite":["@bob:localhost"],
            "initial_state":[{"type":"m.room.encryption","state_key":"","content":{"algorithm":"m.megolm.v1.aes-sha2"}}]
        })).ok().expect(1).mount().await;
        (server, client, room.room_id().to_string())
    });
    let dir = tempfile::tempdir().unwrap();
    let entry =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    let store = store::Store::lock(dir.path().into(), entry).unwrap();
    let session = Arc::new(Session {
        drafts: Default::default(),
        feed: Default::default(),
        runtime,
        client,
        store,
    });
    let feed = session.sync_feed();
    assert!(Arc::ptr_eq(&feed, &session.sync_feed()));
    assert_eq!(
        session.runtime.block_on(feed.next()),
        Some(Connection::Online)
    );
    let chats = session.cached_chats().unwrap();
    assert_eq!(chats[0].id, id);
    assert_eq!(chats[0].preview.as_deref(), Some("Встреча в пятницу"));
    let timeline = Timeline::new(session.clone(), id.clone());
    let page = timeline.load(false).unwrap();
    assert_eq!(page.people.names["@bob:localhost"], "Борис");
    assert_eq!(page.people.joined, 2);
    assert_eq!(page.people.online, Some(1));
    let posts = page.posts;
    assert_eq!(
        posts.len(),
        1,
        "cached message must be available without /messages"
    );
    assert!(!timeline.load(true).unwrap().has_older);
    let updated = timeline.load(false).unwrap();
    assert_eq!(updated.posts.len(), 3);
    assert!(matches!(
        session.delete_message(id.clone(), "$new".into()),
        Err(ChatError::Delete)
    ));
    assert!(matches!(
        session.delete_message(id.clone(), "invalid".into()),
        Err(ChatError::Delete)
    ));
    assert_eq!(updated.posts[0].body, "ноль");
    assert!(!updated.has_older);
    check_thread_pages(&session, &server, &id);
    assert!(matches!(
        session.respond_to_invite(id.clone(), false),
        Err(ChatError::MissingRoom)
    ));
    assert_eq!(
        posts.iter().map(|p| p.body.as_str()).collect::<Vec<_>>(),
        ["Встреча в пятницу"]
    );
    assert!(matches!(
        session.send(id.clone(), " ".into()),
        Err(ChatError::Empty)
    ));
    session
        .send_message(id.clone(), "три".into(), Some("$new".into()))
        .unwrap();
    assert!(
        session
            .start_chat("wrong".into(), Some("Алтай".into()))
            .is_err()
    );
    let created = session
        .start_chat("@bob:localhost".into(), Some("Алтай".into()))
        .unwrap();
    assert_eq!(created, "!room:example.org");
    session.runtime.block_on(async {
        server.verify_and_reset().await;
        server
            .mock_sync()
            .respond_with_code_and_json(403, json!({"errcode":"M_FORBIDDEN","error":"unavailable"}))
            .expect(1)
            .mount()
            .await;
    });
    feed.retry();
    session.runtime.block_on(async {
        // Pagination may publish a cache refresh before the failed sync completes.
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                match feed.next().await {
                    Some(Connection::Online) => continue,
                    Some(Connection::Offline) => break,
                    state => panic!("unexpected connection state: {state:?}"),
                }
            }
        })
        .await
        .expect("missing offline update after failed sync");
    });
    assert_eq!(session.history(id.clone()).unwrap().len(), 3);
    assert!(
        session
            .cached_chats()
            .unwrap()
            .iter()
            .any(|room| room.id == id)
    );
}

#[test]
fn encrypted_event_stays_visible_without_keys() {
    let event = serde_json::from_value(json!({
        "event_id":"$locked","sender":"@bob:localhost","origin_server_ts":123,
        "type":"m.room.encrypted",
        "content":{"algorithm":"m.megolm.v1.aes-sha2","ciphertext":"opaque",
            "device_id":"TEST","sender_key":"test","session_id":"fixture"}
    }))
    .unwrap();
    let item = post(event, matrix_sdk::ruma::user_id!("@me:localhost")).unwrap();
    assert!(item.undecrypted);
    let plain = serde_json::from_value(json!({
        "event_id":"$plain","sender":"@bob:localhost","origin_server_ts":123,
        "type":"m.room.message","content":{"msgtype":"m.text","body":item.body}
    }))
    .unwrap();
    assert!(
        !post(plain, matrix_sdk::ruma::user_id!("@me:localhost"))
            .unwrap()
            .undecrypted
    );
    assert_eq!(item.id, "$locked");
    assert_eq!(item.body, "Не удалось расшифровать сообщение");
}

#[test]
fn sync_recovers_then_stops_on_revocation() {
    let runtime = Runtime::new().unwrap();
    runtime.block_on(async {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        server
            .mock_sync()
            .respond_with_code_and_json(403, json!({"errcode":"M_FORBIDDEN","error":"unavailable"}))
            .up_to_n_times(1)
            .mount()
            .await;
        server
            .mock_sync()
            .ok_json(json!({"next_batch":"reconnected"}))
            .up_to_n_times(1)
            .mount()
            .await;
        server
            .mock_sync()
            .ok_json(json!({"next_batch":"idle"}))
            .up_to_n_times(1)
            .mount()
            .await;
        server
            .mock_sync()
            .respond_with_code_and_json(401, json!({"errcode":"M_UNKNOWN_TOKEN","error":"revoked"}))
            .expect(1)
            .mount()
            .await;
        let feed = sync::SyncFeed::start(client.clone());
        tokio::time::timeout(Duration::from_secs(5), async {
            assert_eq!(feed.next().await, Some(Connection::Offline));
            assert!(
                client
                    .state_store()
                    .get_custom_value(sync::REVOKED)
                    .await
                    .unwrap()
                    .is_none()
            );
            feed.retry();
            assert_eq!(feed.next().await, Some(Connection::Online));
            assert_eq!(feed.next().await, Some(Connection::Expired));
            assert_eq!(feed.next().await, None);
            assert!(
                client
                    .state_store()
                    .get_custom_value(sync::REVOKED)
                    .await
                    .unwrap()
                    .is_some()
            );
        })
        .await
        .unwrap();
    });
}

mod synapse;

#[test]
fn cached_history_window() {
    let count = std::env::var("ELEMENT_TEST_EVENTS")
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(123);
    assert!(count > 100);
    let runtime = Runtime::new().unwrap();
    let (server, client, id) = runtime.block_on(async {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let room = server.sync_default_joined_room(&client).await;
        let events: Vec<_> = (0..count).map(|i|json!({
            "event_id":format!("$post{i}"),"sender":"@bob:localhost","origin_server_ts":i+1,
            "type":"m.room.message","content":{"body":format!("Сообщение {i}"),"msgtype":"m.text"}
        })).collect();
        server
            .mock_sync()
            .ok_json(json!({"next_batch":"large","rooms":{"join":{
                (room.room_id().as_str()):{
                    "state":{"events":[{"type":"m.room.pinned_events","event_id":"$pins","state_key":"",
                        "origin_server_ts":123,"sender":"@bob:localhost",
                        "content":{"pinned":[format!("$post{}",count-86),format!("$post{}",count-1)]}}]},
                    "timeline":{"prev_batch":"older","events":events}}
            }}}))
            .mount()
            .await;
        client
            .sync_once(SyncSettings::new().timeout(Duration::ZERO))
            .await
            .unwrap();
        server.verify_and_reset().await;
        (server, client, room.room_id().to_string())
    });
    let dir = tempfile::tempdir().unwrap();
    let entry =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    let session = Arc::new(Session {
        client,
        runtime,
        drafts: Default::default(),
        feed: Default::default(),
        store: store::Store::lock(dir.path().into(), entry).unwrap(),
    });
    let timeline = Timeline::new(session.clone(), id.clone());
    crate::archive::check_search(&timeline);
    let mut samples = Vec::new();
    for _ in 0..11 {
        let start = std::time::Instant::now();
        let page = timeline.load(false).unwrap();
        samples.push(start.elapsed());
        assert_eq!(page.posts.last().unwrap().id, format!("$post{}", count - 1));
    }
    samples.sort();
    let first = timeline.load(false).unwrap();
    eprintln!(
        "events={count} displayed={} median={:?}",
        first.posts.len(),
        samples[5]
    );
    assert_eq!(first.posts.len(), 50);
    assert_eq!(first.pin_count, 2);
    assert_eq!(first.posts.iter().filter(|p| p.pinned).count(), 1);
    assert!(first.has_older);
    let older = timeline.load(true).unwrap();
    assert_eq!(older.posts.len(), 100);
    assert_eq!(older.pin_count, 2);
    assert_eq!(older.posts.iter().filter(|p| p.pinned).count(), 2);
    assert_eq!(older.posts[0].id, format!("$post{}", count - 100));
    assert_eq!(timeline.load(false).unwrap().posts.len(), 100);
    assert_eq!(session.history(id.clone()).unwrap().len(), 50);
    session.runtime.block_on(async {
        let arriving: Vec<_> = (0..60).map(|i|json!({
            "event_id":format!("$live{i}"),"sender":"@bob:localhost","origin_server_ts":count+i+1,
            "type":"m.room.message","content":{"body":"Новое","msgtype":"m.text"}
        })).collect();
        server
            .mock_sync()
            .ok_json(json!({"next_batch":"live","rooms":{"join":{
                (&id):{"timeline":{"events":arriving}}
            }}}))
            .mount()
            .await;
        session
            .client
            .sync_once(SyncSettings::new().timeout(Duration::ZERO))
            .await
            .unwrap();
    });
    let pinned = first.posts[0].id.clone();
    let refreshed = Timeline::new(session.clone(), id.clone());
    let reading = refreshed
        .load_anchored(false, Some(pinned.clone()))
        .unwrap();
    assert!(reading.posts.iter().any(|post| post.id == pinned));
    assert_eq!(reading.posts.last().unwrap().id, "$live59");
    let paged = Timeline::new(session.clone(), id.clone());
    let expanded = paged.load_anchored(true, Some(pinned.clone())).unwrap();
    assert_eq!(expanded.posts.len(), 160);
    assert_eq!(expanded.posts[50].id, pinned);
    assert_eq!(reading.posts.len(), 110);
    assert_eq!(refreshed.load(false).unwrap().posts.len(), 50);
    assert_eq!(
        refreshed
            .load_anchored(false, Some("$missing".into()))
            .unwrap()
            .posts
            .len(),
        50
    );
}

mod devices;

fn check_thread_pages(session: &Arc<Session>, server: &MatrixMockServer, id: &str) {
    use matrix_sdk::test_utils::mocks::RoomRelationsResponseTemplate;
    let reply = |event: &str, time: u64| {
        serde_json::from_value(json!({
            "event_id": event, "origin_server_ts": time, "room_id":id, "sender":"@bob:localhost",
            "type":"m.room.message","content":{"msgtype":"m.text","body":event,
            "m.relates_to":{"rel_type":"m.thread","event_id":"$new"}}
        }))
        .unwrap()
    };
    session.runtime.block_on(async {
        let endpoint = || {
            server
                .mock_room_relations()
                .match_target_event(event_id!("$new").to_owned())
                .match_limit(50)
        };
        endpoint()
            .ok(RoomRelationsResponseTemplate {
                chunk: vec![reply("$b", 125)],
                ..Default::default()
            }
            .next_batch("more"))
            .up_to_n_times(1)
            .expect(1)
            .mount()
            .await;
        endpoint()
            .match_from("more")
            .respond_with_code_and_json(403, json!({"errcode":"M_FORBIDDEN","error":"denied"}))
            .up_to_n_times(1)
            .expect(1)
            .mount()
            .await;
        endpoint()
            .match_from("more")
            .ok(RoomRelationsResponseTemplate {
                chunk: vec![reply("$b", 125), reply("$a", 124)],
                ..Default::default()
            })
            .expect(1)
            .mount()
            .await;
    });
    let history = || {
        session
            .thread_history(id.into(), "$new".into())
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect::<Vec<_>>()
    };
    let load = || {
        session
            .load_older_replies(id.into(), "$new".into())
            .unwrap()
    };
    assert_eq!(history(), ["$new"]);
    assert!(load());
    assert_eq!(history(), ["$new", "$b"]);
    assert!(
        session
            .load_older_replies(id.into(), "$new".into())
            .is_err()
    );
    assert_eq!(
        history(),
        ["$new", "$b"],
        "a failed page must keep cached replies"
    );
    assert!(!load());
    assert_eq!(history(), ["$new", "$a", "$b"]);
    let archive = Timeline::new(session.clone(), id.into());
    let hit = archive
        .archive_search("$a".into(), None, true)
        .unwrap()
        .unwrap();
    assert_eq!(hit.target, "$a");
    assert_eq!(
        archive.archive_event("$b".into()).unwrap().posts[0].id,
        "$b"
    );
    let root = archive
        .archive_search("пятницу".into(), Some("$new".into()), true)
        .unwrap()
        .unwrap();
    assert_eq!(root.target, "$new");
    assert_eq!(root.posts.iter().filter(|p| p.id == "$new").count(), 1);
    assert!(!load());

    use matrix_sdk::ruma::{
        api::client::receipt::create_receipt::v3::ReceiptType, events::receipt::ReceiptThread,
    };
    session.runtime.block_on(async {
        server
            .mock_send_receipt(ReceiptType::Read)
            .ok()
            .expect(0)
            .mount()
            .await;
        server
            .mock_send_receipt(ReceiptType::ReadPrivate)
            .match_event_id(event_id!("$b"))
            .match_thread(ReceiptThread::Thread(event_id!("$new").to_owned()))
            .respond_with_code_and_json(
                400,
                json!({"errcode":"M_UNRECOGNIZED","error":"unsupported"}),
            )
            .expect(1)
            .mount()
            .await;
    });
    let count = || session.thread_history(id.into(), "$new".into()).unwrap()[0].thread_unread;
    assert_eq!(count(), 2);
    assert!(matches!(
        session.mark_thread_read(id.into(), "$new".into(), "$b".into()),
        Err(ChatError::Receipt)
    ));
    assert_eq!(count(), 2, "failed receipt must leave replies unread");
}
