use super::*;
use matrix_sdk::{ruma::event_id, test_utils::mocks::MatrixMockServer};
use proptest::prelude::*;
use serde_json::json;

// SQLite can finish removing its temporary sidecars after Client::pause returns.
pub(crate) fn read_profile_file(path: &std::path::Path) -> Option<Vec<u8>> {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        match std::fs::read(path) {
            Ok(bytes) => return Some(bytes),
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && matches!(
                        path.extension().and_then(|s| s.to_str()),
                        Some("sqlite3-wal" | "sqlite3-shm")
                    ) =>
            {
                return None;
            }
            Err(e)
                if cfg!(windows)
                    && e.raw_os_error() == Some(33)
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => panic!("Cannot inspect {}: {e}", path.display()),
        }
    }
}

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
    let source = format!(
        "[Анна](https://matrix.to/#/@{}:test)давай подпишем",
        "a".repeat(150)
    );
    let runtime = shared_runtime().unwrap();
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
                    "type":"m.room.message", "content":{"body":source,"msgtype":"m.text"}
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
        server
            .mock_room_messages()
            .match_from("before")
            .error_unrecognized()
            .mock_once()
            .mount()
            .await;
        server.mock_room_messages().match_from("before").ok_json(json!({
            "start":"before","chunk":[message("$new",&source),message("$old","один"),message("$first","ноль")]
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
    assert_eq!(chats[0].preview.as_deref(), Some("Анна давай подпишем"));
    assert_eq!(session.cached_chats().unwrap()[0].preview, chats[0].preview);
    let timeline = Timeline::new(session.clone(), id.clone());
    let page = timeline.load(false).unwrap();
    assert_eq!(page.people.names["@bob:localhost"], "Борис");
    let contacts = session.chat_contacts().unwrap();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].id, "@bob:localhost");
    assert_eq!(contacts[0].name, "Борис");
    assert!(session.invite_contacts(id.clone()).unwrap().is_empty());
    let senders = std::collections::HashMap::from([("@bob:localhost".into(), id.clone())]);
    assert_eq!(
        session.search_names(&senders, || false)["@bob:localhost"],
        "Борис"
    );
    assert_eq!(page.people.joined, 2);
    assert_eq!(page.people.online, Some(1));
    let posts = page.posts;
    assert_eq!(
        posts.len(),
        1,
        "cached message must be available without /messages"
    );
    assert!(matches!(timeline.load(true), Err(ChatError::Network)));
    assert!(timeline.load(false).unwrap().has_older);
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
        [source.as_str()]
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
        .start_chat(
            "@bob:localhost, @bob:localhost".into(),
            Some("Алтай".into()),
        )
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
fn timeline_keeps_membership_changes_and_one_row_per_call() {
    Runtime::new().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let room = server.sync_default_joined_room(&client).await;
        let me = client.user_id().unwrap();
        let other = "@other:localhost";
        let member = |id, sender: &str, before, after| json!({
            "type":"m.room.member","event_id":id,"sender":sender,"state_key":other,
            "origin_server_ts":100,"content":{"membership":after,"displayname":"private"},
            "unsigned":{"prev_content":{"membership":before}}
        });
        let event = |id, kind, content: serde_json::Value| json!({
            "type":kind,"event_id":id,"sender":other,"origin_server_ts":110,"content":content
        });
        let ring = json!({"sender_ts":110,"lifetime":60000,"notification_type":"ring","m.call.intent":"video"});
        let mut quiet = ring.clone();
        quiet["notification_type"] = json!("notification");
        let mut foreign = ring.clone();
        foreign["m.mentions"] = json!({"user_ids":["@someone:localhost"]});
        let mut deleted = event("$deleted", "m.rtc.notification", json!({}));
        deleted["unsigned"] = json!({"redacted_because":{"type":"m.room.redaction","event_id":"$redact","redacts":"$deleted","sender":other,"origin_server_ts":115,"content":{}}});
        let mut avatar = member("$avatar",other,"join","join");
        avatar["content"]["avatar_url"] = json!("mxc://localhost/private");
        let events = vec![
            member("$invite",me.as_str(),"leave","invite"),
            member("$join",other,"invite","join"),
            avatar,
            member("$left",other,"join","leave"),
            member("$kick",me.as_str(),"join","leave"),
            member("$ban",me.as_str(),"join","ban"),
            event("$quiet","m.rtc.notification",quiet),
            event("$foreign","m.rtc.notification",foreign),
            event("$ring","m.rtc.notification",ring.clone()),
            event("$end","m.rtc.decline",json!({"m.relates_to":{"rel_type":"m.reference","event_id":"$ring"}})),
            event("$again","org.matrix.msc4075.rtc.notification",ring),
            event("$legacy","m.call.invite",json!({"call_id":"private","version":0,"lifetime":60000,"offer":{"type":"offer","sdp":"m=audio 9 RTP/AVP 0"}})),
            event("$hangup","m.call.hangup",json!({"version":0,"call_id":"private"})),
            deleted,
            event("$message","m.room.message",json!({"msgtype":"m.text","body":"before"})),
            event("$edit","m.room.message",json!({"msgtype":"m.text","body":"* after","m.new_content":{"msgtype":"m.text","body":"after"},"m.relates_to":{"rel_type":"m.replace","event_id":"$message"}})),
            event("$reaction","m.reaction",json!({"m.relates_to":{"rel_type":"m.annotation","event_id":"$message","key":"🔥"}})),
            event("$locked","m.room.encrypted",json!({"algorithm":"m.megolm.v1.aes-sha2","ciphertext":"opaque","device_id":"TEST","sender_key":"test","session_id":"fixture"})),
        ];
        server.mock_sync().ok_json(json!({"next_batch":"events","rooms":{"join":{
            (room.room_id().as_str()):{
                "state":{"events":[member("$state",other,"leave","join")]},
                "timeline":{"events":events},
                "ephemeral":{"events":[{"type":"m.receipt","content":{"$invite":{"m.read":{(me.as_str()):{"ts":101}}}}}]}
            }
        }}})).mount().await;
        client.sync_once(SyncSettings::new().timeout(Duration::ZERO)).await.unwrap();
        for (limit, older) in [(50, false), (2, true), (50, false)] {
            let page = timeline::read(&client,room.room_id().as_str(),limit,older,None,&mut Default::default()).await.unwrap();
            let posts = page.posts;
            assert_eq!(posts.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
                ["$invite","$join","$left","$kick","$ban","$ring","$again","$legacy","$message","$locked"]);
            assert_eq!(page.first_unread.as_deref(), Some("$message"));
            assert_eq!(posts[0].system, Some(SystemEvent::Membership {target: Some(other.into())}));
            assert_eq!(posts[1].system, Some(SystemEvent::Membership {target: None}));
            assert_eq!(posts[2].body, tr::history_left());
            assert_eq!(posts[3].body, tr::history_kicked());
            assert_eq!(posts[4].body, tr::history_banned());
            assert_eq!(posts[5].system, Some(SystemEvent::Call));
            assert_eq!(posts[5].body, tr::video_call());
            assert_eq!(posts[7].body, tr::voice_call());
            assert!(posts[..8].iter().all(|p| !p.editable && !p.forwardable && !p.body.contains("private")));
            assert!(posts[8].edited && posts[8].body == "after" && posts[8].reactions.len() == 1);
            assert!(posts[9].undecrypted);
        }
    });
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
    assert_eq!(item.body, crate::tr::could_not_decrypt_message());
}

#[test]
fn repeated_disconnects_do_not_republish_the_same_offline_state() {
    Runtime::new().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        server
            .mock_sync()
            .respond_with_code_and_json(403, json!({"errcode":"M_FORBIDDEN","error":"offline"}))
            .up_to_n_times(2)
            .mount()
            .await;
        server
            .mock_sync()
            .ok_json(json!({"next_batch":"back"}))
            .mount()
            .await;
        let feed = sync::SyncFeed::start(client);
        tokio::time::timeout(Duration::from_secs(30), async {
            assert_eq!(feed.next().await, Some(Connection::Offline));
            feed.retry();
            assert_eq!(feed.next().await, Some(Connection::Online));
        })
        .await
        .expect("failed to resume after repeated disconnects");
    });
}

#[test]
fn sync_recovers_then_stops_on_revocation() {
    let runtime = shared_runtime().unwrap();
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
    let runtime = shared_runtime().unwrap();
    let (server, client, id) = runtime.block_on(async {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let room = server.sync_default_joined_room(&client).await;
        let mut events: Vec<_> = (0..count).map(|i|json!({
            "event_id":format!("$post{i}"),"sender":"@bob:localhost","origin_server_ts":i+1,
            "type":"m.room.message","content":{"body":format!("Сообщение {i}"),"msgtype":"m.text"}
        })).collect();
        events.insert(0, json!({
            "event_id":"$create","sender":"@bob:localhost","origin_server_ts":0,
            "type":"m.room.create","state_key":"","content":{"creator":"@bob:localhost"}
        }));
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
    let search = HistorySearch::new(session.clone());
    let mut query = HistoryQuery {
        text: "сООбщение".into(),
        author: "BOB".into(),
        since: Some(3),
        until: Some(5),
        files_only: false,
    };
    let rooms = vec![id.clone()];
    let hits = search
        .local(rooms.clone(), query.clone(), None)
        .unwrap()
        .hits;
    assert_eq!(
        hits.iter().map(|h| h.event.as_str()).collect::<Vec<_>>(),
        ["$post3", "$post2"]
    );
    query.files_only = true;
    assert!(
        search
            .local(rooms.clone(), query.clone(), None)
            .unwrap()
            .hits
            .is_empty()
    );
    query.files_only = false;
    query.author = "alice".into();
    assert!(
        search
            .local(rooms.clone(), query.clone(), None)
            .unwrap()
            .hits
            .is_empty()
    );
    search.cancel();
    assert!(matches!(
        search.local(rooms, query, None),
        Err(ChatError::Cancelled)
    ));
    let inspection = session.inspect_event(id.clone(), "$post3".into()).unwrap();
    assert_eq!(inspection.versions[0].body, "Сообщение 3");
    assert!(inspection.source_json.contains("$post3"));
    let file = session
        .export_chat(id.clone(), "Team / 1".into(), ChatExportFormat::Json)
        .unwrap();
    assert_eq!(file.filename, "Team _ 1.json");
    let json: serde_json::Value = serde_json::from_slice(&file.data).unwrap();
    assert_eq!(json["messages"][3]["event_id"], "$post3");

    let mut index = crate::SearchIndex::new(&session);
    let rooms = [id.clone()];
    let page = index
        .search(&session, &rooms, "СООБЩЕНИЕ", None, |_| true, || false)
        .unwrap();
    assert_eq!(page.len(), 51);
    assert_eq!(page[0].event, format!("$post{}", count - 1));
    let next = index
        .search(
            &session,
            &rooms,
            "сообщение",
            Some(&page[49]),
            |_| true,
            || false,
        )
        .unwrap();
    assert_eq!(next[0].event, page[50].event);
    assert!(
        index
            .search(
                &session,
                &rooms,
                "",
                None,
                |hit| hit.sender == "@alice:localhost",
                || false
            )
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        index.search(&session, &rooms, "", None, |_| true, || true),
        Err(ChatError::Cancelled)
    ));
    assert!(
        index
            .search(&session, &[], "", None, |_| true, || false)
            .unwrap()
            .is_empty()
    );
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
    let old_pin = format!("$post{}", count - 86);
    assert_eq!(first.pinned_ids[0], old_pin);
    assert_eq!(first.pinned_posts[0].id, old_pin);
    assert!(first.pinned_remote.is_empty());
    let resolved = session.fetch_pinned_posts(id.clone()).unwrap();
    assert!(!resolved.incomplete);
    assert_eq!(resolved.posts.len(), 2);
    assert_eq!(resolved.posts[1].id, old_pin);
    assert_eq!(first.posts.iter().filter(|p| p.pinned).count(), 1);
    assert!(first.has_older);
    let older = timeline.load(true).unwrap();
    assert_eq!(older.posts.len(), 100);
    assert_eq!(older.pin_count, 2);
    assert!(older.pinned_posts.is_empty());
    assert_eq!(older.posts.iter().filter(|p| p.pinned).count(), 2);
    assert_eq!(older.posts[0].id, format!("$post{}", count - 100));
    assert_eq!(timeline.load(false).unwrap().posts.len(), 100);
    assert_eq!(session.history(id.clone()).unwrap().len(), 50);
    let at_start = || {
        timeline
            .load_anchored(false, Some("$post0".into()))
            .unwrap()
    };
    assert!(!at_start().has_older);
    session.runtime.block_on(async {
        let mut arriving: Vec<_> = (0..60).map(|i|json!({
            "event_id":format!("$live{i}"),"sender":"@bob:localhost","origin_server_ts":count+i+1,
            "type":"m.room.message","content":{"body":"Новое","msgtype":"m.text"}
        })).collect();
        // Redacting an old pin does not remove its ID from the room state.
        arriving.push(json!({
            "event_id":"$delete","sender":"@bob:localhost","origin_server_ts":count+61,
            "type":"m.room.redaction","redacts":old_pin,"content":{"redacts":old_pin}
        }));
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
    assert!(!at_start().has_older);
    let incoming = index
        .search(&session, &rooms, "Новое", None, |_| true, || false)
        .unwrap();
    assert_eq!(incoming[0].event, "$live59");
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
    let redacted = refreshed.load(false).unwrap();
    assert_eq!(redacted.posts.len(), 50);
    assert!(redacted.pinned_ids.contains(&old_pin));
    assert!(redacted.pinned_posts.iter().all(|p| p.id != old_pin));
    assert!(!redacted.pinned_remote.contains(&old_pin));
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
mod federation;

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
        .archive_search("подпишем".into(), Some("$new".into()), true)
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

#[test]
#[ignore = "local SQLite performance fixture"]
fn large_local_account() {
    let count = std::env::var("FEDERRA_TEST_ROOMS")
        .map(|v| v.parse::<usize>().unwrap())
        .unwrap_or(1000);
    assert!(count > 0);
    let dir = tempfile::tempdir().unwrap();
    let runtime = shared_runtime().unwrap();
    let (url, saved) = runtime.block_on(async {
        let server = MatrixMockServer::new().await;
        server.mock_versions().ok().mount().await;
        server.mock_login().ok().mount().await;
        let client = backup::client_builder()
            .homeserver_url(server.uri())
            .sqlite_store(dir.path(), Some("fixture"))
            .build()
            .await
            .unwrap();
        client
            .matrix_auth()
            .login_username("alice", "fixture")
            .send()
            .await
            .unwrap();
        let rooms: serde_json::Map<_,_> = (0..count).map(|i| (format!("!r{i}:localhost"), json!({
            "state":{"events":[{"type":"m.room.name","event_id":format!("$name{i}"),
                "sender":"@bob:localhost","state_key":"","origin_server_ts":1,
                "content":{"name":format!("Команда {i}")}}]},
            "timeline":{"events":[{"type":"m.room.message","event_id":format!("$msg{i}"),
                "sender":"@bob:localhost","origin_server_ts":i+1,
                "content":{"msgtype":"m.text","body":"Привет"}}]}
        }))).collect();
        server
            .mock_sync()
            .ok_json(json!({"next_batch":"large","rooms":{"join":rooms}}))
            .mount()
            .await;
        client
            .sync_once(SyncSettings::new().timeout(Duration::ZERO))
            .await
            .unwrap();
        (server.uri(), client.matrix_auth().session().unwrap())
    });
    let entry =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    let store = store::Store::lock(dir.path().into(), entry).unwrap();
    let start = std::time::Instant::now();
    let client = runtime.block_on(async {
        let client = backup::client_builder()
            .homeserver_url(url)
            .sqlite_store(dir.path(), Some("fixture"))
            .build()
            .await
            .unwrap();
        client.send_queue().set_enabled(false).await;
        client.restore_session(saved).await.unwrap();
        client
    });
    let session = Arc::new(Session {
        client,
        runtime,
        store,
        feed: Default::default(),
        drafts: Default::default(),
    });
    let restore = start.elapsed();
    let rooms = session.cached_chats().unwrap();
    let drafts = session.saved_drafts().unwrap();
    eprintln!(
        "SQLite rooms={count} restore={restore:?} total={:?}",
        start.elapsed()
    );
    assert_eq!(rooms.len(), count);
    assert!(drafts.is_empty());
    assert_eq!(rooms[0].title, format!("Команда {}", count - 1));
    let id = rooms[0].id.clone();
    let timeline = Timeline::new(session.clone(), id.clone());
    assert_eq!(timeline.load(false).unwrap().posts[0].body, "Привет");
    let start = std::time::Instant::now();
    let txn = session
        .enqueue_message(id, "Проверка".into(), None)
        .unwrap();
    let page = timeline.load(false).unwrap();
    assert_eq!(page.pending[0].id, txn);
    eprintln!("offline enqueue and reload={:?}", start.elapsed());
}

#[test]
fn sync_echo_hides_only_its_own_pending_transaction_before_ack() {
    let runtime = shared_runtime().unwrap();
    let (client, id, sent, remaining) = runtime.block_on(async {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        client.send_queue().set_enabled(false).await;
        let room = server.sync_default_joined_room(&client).await;
        let id = room.room_id().to_string();
        let mut ids = Vec::new();
        for _ in 0..2 {
            ids.push(outbox::queue_content(&room, outbox::content("same".into(), None).unwrap()).await.unwrap());
        }
        let event = |sender: &str, i: usize| json!({
            "event_id":format!("$echo{i}"),"sender":sender,"origin_server_ts":i+1,
            "unsigned":{"transaction_id":ids[i]},"type":"m.room.message",
            "content":{"body":"same","msgtype":"m.text"}
        });
        server.mock_sync().ok_json(json!({"next_batch":"echo","rooms":{"join":{
            (&id):{"timeline":{"events":[event(client.user_id().unwrap().as_str(),0),event("@other:example.org",1)]}}
        }}})).mount().await;
        client.sync_once(SyncSettings::new().timeout(Duration::ZERO)).await.unwrap();
        assert_eq!(outbox::pending(&room).await.unwrap().len(),2);
        (client,id,ids.remove(0),ids.pop().unwrap())
    });
    let dir = tempfile::tempdir().unwrap();
    let entry =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    let session = Arc::new(Session {
        client,
        runtime,
        store: store::Store::lock(dir.path().into(), entry).unwrap(),
        feed: Default::default(),
        drafts: Default::default(),
    });
    let (page, delivered) = Timeline::new(session, id)
        .load_with_transactions(false, None)
        .unwrap();
    assert_eq!(delivered.get(&sent).map(String::as_str), Some("$echo0"));
    assert!(!delivered.contains_key(&remaining));
    assert_eq!(page.posts.len(), 2);
    assert_eq!(page.pending.len(), 1);
    assert_eq!(page.pending[0].id, remaining);
}

#[test]
fn empty_history_end_survives_incremental_sync() {
    Runtime::new().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let room = server.sync_default_joined_room(&client).await;
        let id = room.room_id().as_str();
        let read = async |older| {
            timeline::read(&client, id, 50, older, None, &mut Default::default()).await.unwrap()
        };
        for (i, limited) in [true, false].into_iter().enumerate() {
            server.mock_sync().ok_json(json!({
                "next_batch":format!("batch{i}"),"rooms":{"join":{(id):{
                    "timeline":{"limited":limited,"prev_batch":format!("before{i}"),"events":[{
                        "event_id":format!("$post{i}"),"sender":"@bob:localhost","origin_server_ts":i+1,
                        "type":"m.room.message","content":{"body":"test","msgtype":"m.text"}
                    }]}
                }}}
            })).mock_once().mount().await;
            client.sync_once(SyncSettings::new().timeout(Duration::ZERO)).await.unwrap();
            if limited {
                server.mock_room_messages().match_from("before0")
                    .ok_json(json!({"start":"before0","chunk":[]})).mock_once().mount().await;
                assert!(!read(true).await.has_older);
            }
            let page = read(false).await;
            assert_eq!(page.posts.len(), i + 1);
            assert!(!page.has_older);
        }
    });
}

#[test]
fn server_search_scopes_requests_and_rejects_unrelated_events() {
    use matrix_sdk::test_utils::wiremock::{
        Mock, ResponseTemplate,
        matchers::{body_partial_json, method, path_regex},
    };
    let runtime = shared_runtime().unwrap();
    let (server,client,id)=runtime.block_on(async{
        let server=MatrixMockServer::new().await;
        let client=server.client_builder().build().await;
        let room=server.sync_default_joined_room(&client).await;
        server.mock_room_state_encryption().plain().mount().await;
        room.latest_encryption_state().await.unwrap();
        let id=room.room_id().to_string();
        let event=|room:&str,event:&str|json!({"room_id":room,"type":"m.room.message","sender":"@anna:localhost","event_id":event,"origin_server_ts":123,"content":{"body":"meeting","msgtype":"m.text"}});
        Mock::given(method("POST")).and(path_regex("/search$"))
            .and(body_partial_json(json!({"search_categories":{"room_events":{"search_term":"meeting","filter":{"rooms":[&id]},"event_context":{"after_limit":6}}}})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"search_categories":{"room_events":{"next_batch":"next","results":[
                {"result":event(&id,"$ok"),"context":{"events_after":[event(&id,"$neighbor"),event("!other:test","$bad")]}},
                {"result":event("!other:test","$other")}
            ]}}}))).expect(1).mount(server.server()).await;
        (server,client,id)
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
    assert!(
        session
            .search_server("meeting".into(), &[], None)
            .unwrap()
            .hits
            .is_empty()
    );
    let query = HistoryQuery {
        text: "meeting".into(),
        author: "anna".into(),
        since: None,
        until: Some(124),
        files_only: false,
    };
    let page = session
        .server_history(
            vec![id.clone(), "!unknown:test".into()],
            query.clone(),
            None,
        )
        .unwrap();
    assert_eq!(page.next.as_deref(), Some("next"));
    assert_eq!(page.hits.len(), 1);
    assert!(page.more);
    assert_eq!(page.hits[0].event, "$ok");
    let context = &page.contexts["$ok"];
    assert_eq!(context.posts.len(), 2);
    assert_eq!(context.posts[1].id, "$neighbor");
    // A stale chat list or pagination token must not opt a newly encrypted room back in.
    session.runtime.block_on(async {
        server
            .mock_sync()
            .ok_json(json!({"next_batch":"encrypted","rooms":{"join":{(id.as_str()):{
                "state":{"events":[{"type":"m.room.encryption","state_key":"","event_id":"$encrypt",
                    "sender":"@anna:localhost","origin_server_ts":125,
                    "content":{"algorithm":"m.megolm.v1.aes-sha2"}}]}
            }}}}))
            .mock_once()
            .mount()
            .await;
        session
            .client
            .sync_once(SyncSettings::new().timeout(Duration::ZERO))
            .await
            .unwrap();
    });
    assert!(
        session
            .joined(&id)
            .unwrap()
            .encryption_state()
            .is_encrypted()
    );
    let stopped = session.server_history(vec![id], query, page.next).unwrap();
    assert!(stopped.hits.is_empty() && !stopped.more);
    session.runtime.block_on(server.verify_and_reset());
}

#[test]
fn soft_logout_locks_sync_without_revoking_device() {
    shared_runtime().unwrap().block_on(async {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        server
            .mock_sync()
            .error_unknown_token(true)
            .mock_once()
            .mount()
            .await;
        let feed = sync::SyncFeed::start(client.clone());
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), feed.next())
                .await
                .unwrap(),
            Some(Connection::Expired)
        );
        assert!(
            client
                .state_store()
                .get_custom_value(sync::REVOKED)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            client
                .state_store()
                .get_custom_value(sync::REAUTH)
                .await
                .unwrap()
                .is_some()
        );
    });
}
