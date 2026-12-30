#[cfg(target_os = "macos")]
mod audio;
mod organization;
mod polls;
mod room;
use super::*;

fn device(
    port: u16,
    user: &str,
    dir: &std::path::Path,
    passphrase: &str,
    saved: Option<matrix_sdk::authentication::matrix::MatrixSession>,
) -> Session {
    let runtime = shared_runtime().unwrap();
    let client = runtime.block_on(async {
        let client = backup::client_builder()
            .handle_refresh_tokens()
            .homeserver_url(format!("http://127.0.0.1:{port}"))
            .sqlite_store(dir, Some(passphrase))
            .build()
            .await
            .unwrap();
        if let Some(saved) = saved {
            client.restore_session(saved).await.unwrap();
            return client;
        }
        client
            .matrix_auth()
            .login_username(user, &std::env::var("ELEMENT_TEST_PASSWORD").unwrap())
            .request_refresh_token()
            .send()
            .await
            .unwrap();
        client
    });
    let entry =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    Session {
        runtime,
        client,
        drafts: Default::default(),
        feed: Default::default(),
        store: store::Store::lock(dir.into(), entry).unwrap(),
    }
}

fn wait(session: &Session) {
    let feed = session.sync_feed();
    session.runtime.block_on(async {
        // A quiet /sync can take 30s while a large offline attachment is being encrypted.
        tokio::time::timeout(Duration::from_secs(45), async {
            // Outbox changes can publish the current offline state before /sync reconnects.
            loop {
                match feed.next().await {
                    Some(Connection::Online) => break,
                    Some(Connection::Offline) => continue,
                    other => panic!("sync stopped: {other:?}"),
                }
            }
        })
        .await
        .expect("sync timeout");
    });
}

/// Dedicated local Synapse with temporary users, never a production account.
#[test]
#[ignore = "requires an isolated local Synapse"]
fn synapse_encrypted_round_trip() {
    use std::sync::atomic::{AtomicBool, Ordering};
    // Disposable loopback links let us interrupt sync without touching real sessions.
    fn link(
        runtime: &Runtime,
        port: u16,
        server: u16,
        lose_reply: Option<Arc<AtomicBool>>,
    ) -> (u16, tokio::task::JoinHandle<()>) {
        use tokio::net::{TcpListener, TcpStream};
        runtime.block_on(async {
            let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let task = tokio::spawn(async move {
                let mut connections = tokio::task::JoinSet::new();
                while let Ok((stream, _)) = listener.accept().await {
                    let drop_ack = lose_reply.clone();
                    connections.spawn(async move {
                        use tokio::io::{
                            AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, copy,
                            copy_bidirectional,
                        };
                        let mut upstream = TcpStream::connect(("127.0.0.1", server)).await?;
                        let mut stream = BufReader::new(stream);
                        if let Some(dropped) = drop_ack.filter(|flag| !flag.load(Ordering::SeqCst))
                        {
                            // Only inspect the request line. Keep each request on its own
                            // connection until the first encrypted send has committed.
                            let mut line = String::new();
                            stream.read_line(&mut line).await?;
                            upstream.write_all(line.as_bytes()).await?;
                            upstream.write_all(b"Connection: close\r\n").await?;
                            if line.starts_with("PUT ") && line.contains("/send/m.room.encrypted/")
                            {
                                let (mut response, mut upload) = upstream.split();
                                let mut status = [0; 12];
                                tokio::select! {
                                    result = response.read_exact(&mut status) => {
                                        result?;
                                        dropped.store(status.ends_with(b" 200"),Ordering::SeqCst);
                                    }
                                    _ = copy(&mut stream, &mut upload) => {}
                                }
                                return Ok::<(), std::io::Error>(());
                            }
                        }
                        copy_bidirectional(&mut stream, &mut upstream).await?;
                        Ok(())
                    });
                    while connections.try_join_next().is_some() {}
                }
            });
            (port, task)
        })
    }

    fn wait_offline(session: &Session) {
        let feed = session.sync_feed();
        session.runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(30), async {
                loop {
                    match feed.next().await {
                        Some(Connection::Offline) => break,
                        Some(Connection::Online) => continue,
                        unexpected => panic!("unexpected state {unexpected:?}"),
                    }
                }
            })
            .await
            .expect("no offline indication");
        });
    }
    fn receive(session: &Session, room: &str, body: &str) -> Post {
        for _ in 0..10 {
            if let Some(post) = session
                .history(room.into())
                .unwrap()
                .into_iter()
                .find(|p| !p.mine && p.body == body)
            {
                return post;
            }
            wait(session);
        }
        panic!("no decrypted message");
    }
    let dir = tempfile::tempdir().unwrap();
    let alice_dir = dir.path().join("alice");
    let passphrase = uuid::Uuid::new_v4().to_string();
    let port: u16 = std::env::var("ELEMENT_TEST_PORT").unwrap().parse().unwrap();
    let relay = Runtime::new().unwrap();
    let (alice_port, connection) = link(&relay, 0, port, None);
    let alice = device(alice_port, "alice", &alice_dir, &passphrase, None);
    let (bob_port, bob_link) = link(&relay, 0, port, None);
    let bob_dir = dir.path().join("bob");
    let bob_passphrase = uuid::Uuid::new_v4().to_string();
    let bob = device(bob_port, "bob", &bob_dir, &bob_passphrase, None);
    wait(&alice);
    wait(&bob);
    let id = alice
        .start_chat("@bob:localhost".into(), Some("Тест".into()))
        .unwrap();
    for _ in 0..10 {
        if bob
            .cached_chats()
            .unwrap()
            .iter()
            .any(|r| r.id == id && r.invited)
        {
            break;
        }
        wait(&bob);
    }
    assert!(matches!(bob.room_avatar(&id), Err(ChatError::MissingRoom)));
    assert!(matches!(
        bob.member_thumbnail(&id, "@alice:localhost"),
        Err(ChatError::MissingRoom)
    ));
    assert!(bob.set_favourite(id.clone(), true).is_err());
    // No other joined member yet. The shield must not assert device trust.
    assert_eq!(
        alice.room_trust(id.clone()).unwrap().shield,
        crate::security::TrustShield::Incomplete
    );
    let pending = alice_dir.join("security.json");
    crate::security::update_danger_zone_at(
        &pending,
        crate::security::DangerOption::AllowUnverifiedDevices,
        true,
    )
    .unwrap();
    assert!(!alice.active_security_settings().allow_unverified_devices);
    std::fs::remove_file(pending).unwrap();
    bob.respond_to_invite(id.clone(), true).unwrap();
    bob.enqueue_message(id.clone(), "Привет".into(), None)
        .unwrap();
    let msg = receive(&alice, &id, "Привет");
    assert!(matches!(
        msg.protection,
        MessageProtection::Signed | MessageProtection::Verified
    ));
    let preview = alice
        .cached_chats()
        .unwrap()
        .into_iter()
        .find(|c| c.id == id)
        .unwrap();
    assert_eq!(preview.latest_event.as_deref(), Some(msg.id.as_str()));
    for typing in [true, false] {
        bob.send_typing(id.clone(), typing).unwrap();
        alice.runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(8), async {
                while alice.typing_users(&id).is_empty() == typing {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .expect("typing change visible to the other account");
        });
        if typing {
            assert_eq!(alice.typing_users(&id), ["@bob:localhost"]);
        }
        assert!(bob.typing_users(&id).is_empty());
    }
    let room_link = format!("https://matrix.to/#/{id}");
    assert_eq!(alice.start_chat(room_link, None).unwrap(), id);
    assert!(matches!(
        alice.start_chat("matrix:roomid/unknown:localhost".into(), None),
        Err(ChatError::MissingRoom)
    ));
    let saved_tag = alice.set_delivery(Delivery::Hidden).unwrap().tag;
    let incoming = alice.sync_feed().take_notices(Delivery::Hidden, None);
    assert!(
        incoming
            .iter()
            .any(|n| n.room == id && n.event == msg.id && n.body == crate::tr::new_message()),
        "missing private alert for encrypted message"
    );
    assert!(
        bob.sync_feed()
            .take_notices(Delivery::Preview, None)
            .is_empty()
    );
    room::check_receipts(&alice, &bob, &id, &msg.id, wait);
    let suggestions = alice.mention_options(id.clone(), "bo".into()).unwrap();
    assert_eq!(suggestions.len(), 1);
    assert_eq!(suggestions[0].id, "@bob:localhost");
    let foreign = bob.set_delivery(Delivery::Hidden).unwrap().tag;
    let reply = || NoticeAction::Reply("Ответ".into());
    assert!(
        alice
            .apply_notice(&foreign, id.clone(), msg.id.clone(), reply())
            .is_err()
    );
    assert!(
        bob.apply_notice(&saved_tag, id.clone(), msg.id.clone(), reply())
            .is_err()
    );
    bob.set_delivery(Delivery::Off).unwrap();
    assert!(
        bob.apply_notice(&foreign, id.clone(), msg.id.clone(), reply())
            .is_err()
    );
    alice
        .apply_notice(&saved_tag, id.clone(), msg.id.clone(), reply())
        .unwrap();
    assert_eq!(receive(&bob, &id, "Ответ").reply_to, Some(msg.id.clone()));
    // Bob signed his device, but Alice has not verified Bob's identity.
    let devices = alice
        .runtime
        .block_on(
            alice
                .client
                .encryption()
                .get_user_devices(bob.client.user_id().unwrap()),
        )
        .unwrap();
    assert!(
        devices
            .devices()
            .any(|d| d.is_cross_signed_by_owner() && !d.is_verified())
    );
    // Synapse can omit the joined count for a named room. Keep the shield
    // inconclusive in that case, without reporting unsigned devices.
    let expected = if alice.room(&id).unwrap().joined_members_count() == 2 {
        crate::security::TrustShield::CrossSigned
    } else {
        crate::security::TrustShield::Incomplete
    };
    assert_eq!(alice.room_trust(id.clone()).unwrap().shield, expected);
    let previous = alice.client.session_tokens().unwrap();
    assert!(previous.refresh_token.is_some());
    alice
        .runtime
        .block_on(alice.client.refresh_access_token())
        .unwrap();
    let saved = alice.client.matrix_auth().session().unwrap();
    assert!(saved.tokens.access_token != previous.access_token);
    assert!(
        saved.tokens.refresh_token.is_some()
            && saved.tokens.refresh_token != previous.refresh_token
    );
    drop(alice);
    let alice = device(alice_port, "alice", &alice_dir, &passphrase, Some(saved));
    assert_eq!(alice.notice_settings().unwrap().tag, saved_tag);
    assert_eq!(alice.notice_settings().unwrap().delivery, Delivery::Hidden);
    assert_eq!(bob.notice_settings().unwrap().delivery, Delivery::Off);
    assert!(
        alice
            .history(id.clone())
            .unwrap()
            .iter()
            .any(|p| p.id == msg.id && p.body == "Привет")
    );
    wait(&alice);
    let max_upload = 64 * 1024 * 1024;
    assert_eq!(alice.upload_limit(), Some(max_upload));
    let oversized = dir.path().join("oversized.bin");
    std::fs::File::create(&oversized)
        .unwrap()
        .set_len(max_upload + 1)
        .unwrap();
    assert!(matches!(
        alice.enqueue_file(id.clone(), oversized.to_str().unwrap().into()),
        Err(ChatError::UploadSize { limit }) if limit == max_upload
    ));
    connection.abort();
    assert!(relay.block_on(connection).unwrap_err().is_cancelled());
    wait_offline(&alice);
    let queued = alice
        .enqueue_message(id.clone(), "Из очереди".into(), None)
        .unwrap();
    let batch = ["Federra-0.1.10-39-x64.exe", "second.txt"];
    let large = vec![b'A'; 63_769_042];
    let content = |name| {
        if name == batch[0] {
            large.as_slice()
        } else {
            b"second.txt"
        }
    };
    for name in batch {
        let path = dir.path().join(name);
        std::fs::write(&path, content(name)).unwrap();
        let file = Arc::new(crate::PreparedFile::new(path.to_str().unwrap().into()).unwrap());
        std::fs::remove_file(path).unwrap();
        alice
            .enqueue_prepared(id.clone(), file, format!("Batch {name}"), None)
            .unwrap();
    }
    let cancelled = dir.path().join("cancel.txt");
    std::fs::write(&cancelled, b"cancelled").unwrap();
    let txn = alice
        .enqueue_file(id.clone(), cancelled.to_str().unwrap().into())
        .unwrap();
    alice
        .change_pending(id.clone(), txn.clone(), QueueAction::Cancel)
        .unwrap();
    assert!(
        alice
            .change_pending(id.clone(), txn, QueueAction::Cancel)
            .is_err()
    );
    bob.send(id.clone(), "После обрыва".into()).unwrap();
    assert!(
        !alice
            .history(id.clone())
            .unwrap()
            .iter()
            .any(|p| p.body == "После обрыва")
    );
    // Reopen the same device offline before dropping the acknowledgement on reconnect.
    let saved = alice.client.matrix_auth().session().unwrap();
    drop(alice);
    let alice = device(alice_port, "alice", &alice_dir, &passphrase, Some(saved));
    let pending = alice
        .runtime
        .block_on(outbox::pending(&alice.joined(&id).unwrap()))
        .unwrap();
    assert_eq!(pending.len(), 3);
    assert_eq!(pending[0].id, queued);
    assert_eq!(pending[0].body, "Из очереди");
    assert!(
        bob.runtime
            .block_on(outbox::pending(&bob.joined(&id).unwrap()))
            .unwrap()
            .is_empty()
    );
    wait_offline(&alice);
    let dropped = Arc::new(AtomicBool::new(false));
    let _restored = link(&relay, alice_port, port, Some(dropped.clone()));
    wait(&alice);
    let later = receive(&alice, &id, "После обрыва");
    receive(&bob, &id, "Из очереди");
    for name in batch {
        let caption = format!("Batch {name}");
        let post = receive(&bob, &id, &caption);
        assert_eq!(post.filename.as_deref(), Some(name));
        let bytes = bob.download_file(id.clone(), post.id).unwrap();
        let saved = crate::save_download(&dir.path().join(name), &bytes).unwrap();
        assert!(std::fs::read(saved).unwrap() == content(name));
        assert_eq!(
            bob.history(id.clone())
                .unwrap()
                .iter()
                .filter(|p| p.body == caption)
                .count(),
            1
        );
    }
    let history = bob.history(id.clone()).unwrap();
    let names: Vec<_> = history
        .iter()
        .filter_map(|p| p.filename.as_deref())
        .filter(|n| batch.contains(n))
        .collect();
    assert_eq!(names, batch);
    let source = alice.joined(&id).unwrap();
    alice.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(30), async {
            while !outbox::pending(&source).await.unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .expect("lost acknowledgement left a pending send");
    });
    assert!(
        dropped.load(Ordering::SeqCst),
        "the successful send response was not dropped"
    );
    assert_eq!(
        bob.history(id.clone())
            .unwrap()
            .iter()
            .filter(|p| p.body == "Из очереди")
            .count(),
        1
    );
    assert!(
        alice
            .edit_message(id.clone(), msg.id.clone(), "чужое".into())
            .is_err()
    );
    bob.edit_message(
        id.clone(),
        msg.id.clone(),
        "Привет @alice:localhost @bob:localhost".into(),
    )
    .unwrap();
    let edited = receive(&alice, &id, "Привет @alice:localhost @bob:localhost");
    assert_eq!(edited.id, msg.id);
    assert!(edited.edited && edited.mentions_me);
    room::check_thread(&alice, &bob, &id, &edited, &later, receive, wait);
    room::check_pins(&alice, &bob, &id, &msg.id, &later.id, wait);
    room::check_reactions(&alice, &bob, &id, &msg.id, wait);
    room::check_preferences(&alice, &bob, &id, &msg.id, wait, receive);
    {
        let c = device(
            port,
            "charlie",
            &dir.path().join("charlie"),
            &uuid::Uuid::new_v4().to_string(),
            None,
        );
        wait(&c);
        organization::check(&alice, &bob, &c, &id);
        c.logout().unwrap();
    }
    let destination = room::check_forward(&alice, &bob, &id, &edited, wait);
    let copy = receive(&bob, &destination, "Привет @alice:localhost @bob:localhost");
    assert_ne!(copy.id, edited.id);
    assert!(!copy.mentions_me, "forward must not ping the destination");
    assert!(!copy.edited && copy.reactions.is_empty() && copy.reply_to.is_none());
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, b"private attachment").unwrap();
    let caption = "Заметки @alice:localhost";
    crate::PreparedFile::from_path(&path)
        .unwrap()
        .enqueue(&alice, &id, caption)
        .unwrap();
    let file = receive(&bob, &id, caption);
    assert_eq!(file.filename.as_deref(), Some("notes.txt"));
    assert!(
        bob.forward_text(
            id.clone(),
            file.id.clone(),
            file.body.clone(),
            destination.clone(),
            false
        )
        .is_err()
    );
    let forward = |name: &str, to: &str| {
        bob.forward_attachment(id.clone(), file.id.clone(), name.into(), to.into(), false)
    };
    assert!(forward("changed.txt", &destination).is_err());
    assert!(forward("notes.txt", &id).is_err());
    let copy_file = |text: &str| {
        bob.forward_with_caption(
            id.clone(),
            file.id.clone(),
            "notes.txt".into(),
            Some(text.into()),
            destination.clone(),
            false,
        )
    };
    assert!(copy_file("incorrect").is_err());
    copy_file(caption).unwrap();
    let forwarded = receive(&alice, &destination, caption);
    assert_eq!(forwarded.filename.as_deref(), Some("notes.txt"));
    assert!(!forwarded.mentions_me);
    assert_ne!(forwarded.id, file.id);
    assert!(forwarded.reply_to.is_none() && forwarded.thread_root.is_none());
    assert_eq!(
        alice
            .download_file(destination.clone(), forwarded.id.clone())
            .unwrap(),
        b"private attachment"
    );
    forward("notes.txt", &destination).unwrap();
    let bare = receive(&alice, &destination, "notes.txt");
    assert_eq!(bare.filename.as_deref(), Some("notes.txt"));
    assert_ne!(bare.id, forwarded.id);
    assert!(bob.download_file(id.clone(), file.id).unwrap() == b"private attachment");
    assert!(bob.download_file(id.clone(), msg.id.clone()).is_err());
    assert_eq!(
        alice
            .history(id.clone())
            .unwrap()
            .iter()
            .filter(|p| p.id == later.id)
            .count(),
        1
    );
    assert!(matches!(
        alice.delete_message(id.clone(), msg.id.clone()),
        Err(ChatError::Delete)
    ));
    bob.delete_message(id.clone(), msg.id.clone()).unwrap();
    for client in [&alice, &bob] {
        for _ in 0..10 {
            if !client
                .history(id.clone())
                .unwrap()
                .iter()
                .any(|p| p.id == msg.id)
            {
                break;
            }
            wait(client);
        }
        let history = client.history(id.clone()).unwrap();
        assert!(!history.iter().any(|p| p.id == msg.id));
        assert!(
            client.thread_history(id.clone(), msg.id.clone()).is_err(),
            "a cached thread must not restore a redacted root"
        );
        assert!(history.iter().any(|p| p.id == later.id));
    }
    assert!(
        alice
            .forward_text(
                id.clone(),
                msg.id.clone(),
                edited.body,
                destination.clone(),
                false
            )
            .is_err()
    );
    polls::check(&alice, &bob, &id, receive, wait);
    let png = dir.path().join("photo.png");
    image::DynamicImage::new_rgb8(480, 240).save(&png).unwrap();
    let avatar = dir.path().join("room.jpg");
    image::DynamicImage::new_rgb8(256, 256)
        .save(&avatar)
        .unwrap();
    let rights = alice.group_permissions(&id).unwrap();
    assert!(rights.name && rights.avatar && rights.topic);
    alice
        .manage(Manage::Rename { id: id.clone() }, "Updated group".into())
        .unwrap();
    let previous_avatar = bob.avatar_revision(&id);
    alice
        .set_group_photo(&id, &std::fs::read(&avatar).unwrap())
        .unwrap();
    alice.set_group_topic(&id, "Group topic").unwrap();
    for _ in 0..10 {
        let room = bob.joined(&id).unwrap();
        if room.name().as_deref() == Some("Updated group")
            && room.avatar_url().is_some()
            && room.topic().as_deref() == Some("Group topic")
        {
            break;
        }
        wait(&bob);
    }
    assert_eq!(
        bob.joined(&id).unwrap().name().as_deref(),
        Some("Updated group")
    );
    assert_eq!(
        bob.joined(&id).unwrap().topic().as_deref(),
        Some("Group topic")
    );
    assert!(bob.avatar_revision(&id) > previous_avatar);
    let avatar = image::load_from_memory(&bob.room_avatar(&id).unwrap()).unwrap();
    assert!(avatar.width() <= 128 && avatar.height() <= 128);
    assert!(bob.member_thumbnail(&id, "@alice:localhost").is_err());
    let profile = dir.path().join("profile.png");
    image::DynamicImage::new_rgb8(320, 320)
        .save(&profile)
        .unwrap();
    alice
        .manage(Manage::Avatar, profile.to_str().unwrap().into())
        .unwrap();
    alice
        .manage(Manage::RenameProfile, "Alice Smith".into())
        .unwrap();
    let (name, thumbnail) = alice.profile_thumbnail().unwrap();
    assert_eq!(name.as_deref(), Some("Alice Smith"));
    let cancelled = Transfer::new();
    cancelled.cancel();
    assert!(matches!(
        alice.my_profile(cancelled),
        Err(ChatError::Cancelled)
    ));
    let profile = alice.my_profile(Transfer::new()).unwrap();
    assert_eq!(profile.name, name);
    assert!(profile.photo.is_some());
    let thumbnail = image::load_from_memory(&thumbnail.unwrap()).unwrap();
    assert!(thumbnail.width() <= 128 && thumbnail.height() <= 128);
    for _ in 0..10 {
        wait(&bob);
        if bob.member_thumbnail(&id, "@alice:localhost").is_ok() {
            break;
        }
    }
    let member =
        image::load_from_memory(&bob.member_thumbnail(&id, "@alice:localhost").unwrap()).unwrap();
    assert!(member.width() <= 128 && member.height() <= 128);
    assert!(bob.member_thumbnail(&id, "@unknown:localhost").is_err());
    crate::PreparedFile::from_path(&png)
        .unwrap()
        .enqueue(&alice, &id, "Подпись фото")
        .unwrap();
    let photo = receive(&bob, &id, "Подпись фото");
    assert_eq!(photo.filename.as_deref(), Some("photo.png"));
    assert_eq!(photo.media, Some(MediaKind::Photo));
    let transfer = Transfer::new();
    transfer.cancel();
    assert!(matches!(
        transfer.fetch(&bob, id.clone(), photo.id.clone(), true),
        Err(ChatError::Cancelled)
    ));
    let preview = Transfer::new()
        .fetch(&bob, id.clone(), photo.id.clone(), true)
        .unwrap();
    assert_eq!(bob.inline_thumbnail(&id, &photo.id).unwrap(), preview);
    assert_eq!(image::load_from_memory(&preview).unwrap().width(), 320);
    assert_eq!(
        bob.download_file(id.clone(), photo.id).unwrap(),
        std::fs::read(&png).unwrap()
    );
    alice
        .enqueue_sticker(id.clone(), png.to_str().unwrap().into())
        .unwrap();
    let sticker = receive(&bob, &id, crate::tr::sticker());
    assert_eq!(sticker.media, Some(MediaKind::Sticker));
    assert_eq!(bob.download_file(id.clone(), sticker.id).unwrap(), preview);
    alice
        .enqueue_location(id.clone(), "55.75, 37.61".into())
        .unwrap();
    assert_eq!(
        receive(&bob, &id, "📍 55.75,37.61").coordinates.as_deref(),
        Some("55.75,37.61")
    );
    alice
        .runtime
        .block_on(alice.client.send_queue().set_enabled(false));
    // Use the desktop recorder's actual PCM encoding through an offline send and restart.
    let samples: Vec<i16> = (0..144_000).map(|i| (i % 960 - 480) as i16).collect();
    let wav = crate::encode_wav(&samples, 48_000).unwrap();
    alice
        .enqueue_voice(id.clone(), wav.clone(), 3000, vec![0.015; 100])
        .unwrap();
    let video = dir.path().join("movie.mp4");
    let bytes = b"\0\0\0\x18ftypisom";
    std::fs::write(&video, bytes).unwrap();
    alice
        .enqueue_file(id.clone(), video.to_str().unwrap().into())
        .unwrap();
    std::fs::remove_file(video).unwrap();
    let cached = bob.media_cache_size().unwrap();
    assert!(cached > 0);
    bob.clear_media_cache().unwrap();
    assert!(bob.media_cache_size().unwrap() < cached);
    alice.clear_media_cache().unwrap();
    let saved = alice.client.matrix_auth().session().unwrap();
    drop(alice);
    let alice = device(alice_port, "alice", &alice_dir, &passphrase, Some(saved));
    wait(&alice);
    let voice = receive(&bob, &id, "voice.wav");
    assert_eq!(voice.media, Some(MediaKind::Voice));
    assert_eq!(voice.duration_ms, Some(3000));
    for session in [&bob, &alice] {
        let data = Transfer::new()
            .fetch(session, id.clone(), voice.id.clone(), false)
            .unwrap();
        assert!(data == wav);
    }
    let movie = receive(&bob, &id, "movie.mp4");
    assert_eq!(movie.media, Some(MediaKind::Video));
    assert!(matches!(
        bob.inline_thumbnail(&id, &movie.id),
        Err(ChatError::Attachment)
    ));
    assert_eq!(
        bob.download_file(id.clone(), movie.id.clone()).unwrap(),
        bytes
    );
    let recorded: Vec<_> = bob
        .history(id.clone())
        .unwrap()
        .into_iter()
        .filter_map(|post| post.filename)
        .filter(|name| matches!(name.as_str(), "movie.mp4" | "voice.wav"))
        .collect();
    assert_eq!(recorded, ["voice.wav", "movie.mp4"]);
    let reopened = alice.history(id.clone()).unwrap();
    assert!(!reopened.iter().any(|p| p.id == msg.id));
    assert!(reopened.iter().any(|p| p.id == later.id));
    let alice = Arc::new(alice);
    let mut index = crate::SearchIndex::new(&alice);
    let rooms = [id.clone(), destination.clone()];
    let matches = index
        .search(
            &alice,
            &rooms,
            "NOTES.TXT",
            None,
            |h| h.media == Some(MediaKind::Document),
            || false,
        )
        .unwrap();
    assert_eq!(matches.len(), 3);
    assert_eq!(matches.iter().filter(|hit| hit.room == id).count(), 1);
    assert_eq!(
        matches.iter().filter(|hit| hit.room == destination).count(),
        2
    );
    for hit in matches {
        let context = Timeline::new(alice.clone(), hit.room)
            .archive_event(hit.event.clone())
            .unwrap();
        assert_eq!(context.posts[0].id, hit.event);
        let expected = if hit.event == bare.id {
            "notes.txt"
        } else {
            caption
        };
        assert_eq!(context.posts[0].body, expected);
    }
    assert!(
        index
            .search(
                &alice,
                &rooms[..1],
                "Привет @alice",
                None,
                |_| true,
                || false
            )
            .unwrap()
            .is_empty()
    );
    let archive = Timeline::new(alice.clone(), id.clone());
    let mut history = archive.load(false).unwrap();
    for _ in 0..5 {
        if !history.has_older {
            break;
        }
        history = archive.load(true).unwrap();
    }
    assert!(!history.has_older && !history.posts.is_empty());
    assert!(!archive.load(false).unwrap().has_older);
    assert!(
        archive.archive_event(msg.id.clone()).is_err(),
        "deleted original must stay hidden after restart"
    );
    assert!(
        archive
            .archive_search("Привет @alice".into(), None, true)
            .unwrap()
            .is_none()
    );
    let hit = archive
        .archive_search("Правка".into(), None, true)
        .unwrap()
        .unwrap();
    assert!(hit.posts[0].edited);
    assert_eq!(hit.posts[0].thread_root.as_deref(), Some(msg.id.as_str()));
    let by_name = archive
        .archive_search("NOTES.TXT".into(), None, true)
        .unwrap()
        .unwrap();
    assert_eq!(by_name.posts[0].filename.as_deref(), Some("notes.txt"));
    for _ in 0..10 {
        if archive
            .gallery(None)
            .unwrap()
            .iter()
            .any(|p| p.id == movie.id)
        {
            break;
        }
        wait(&alice);
    }
    let gallery = archive.gallery(None).unwrap();
    assert_eq!(gallery.len(), 7);
    let visual = archive
        .gallery_page(None, Some(crate::archive::GalleryFilter::Visual))
        .unwrap();
    assert!(visual.iter().any(|post| post.id == movie.id));
    let documents = archive
        .gallery_page(None, Some(crate::archive::GalleryFilter::Documents))
        .unwrap();
    assert!(
        documents
            .iter()
            .any(|post| post.filename.as_deref() == Some("notes.txt"))
    );
    assert!(
        documents
            .iter()
            .all(|post| matches!(post.media, Some(crate::MediaKind::Document)))
    );
    assert_eq!(gallery[0].id, movie.id);
    assert!(archive.gallery(Some(movie.id.clone())).unwrap() == gallery[1..]);
    drop(archive);
    let other = device(
        port,
        "alice",
        &dir.path().join("other"),
        &uuid::Uuid::new_v4().to_string(),
        None,
    );
    let other_id = other.client.device_id().unwrap().to_string();
    wait(&alice);
    wait(&other);
    let keyword = "Мастерская";
    assert!(alice.add_notification_keyword("  ".into()).is_err());
    assert!(alice.add_notification_keyword("x".repeat(121)).is_err());
    for enabled in [true, false] {
        let words = if enabled {
            alice.add_notification_keyword(format!(" {keyword} "))
        } else {
            alice.remove_notification_keyword(keyword.into())
        }
        .unwrap();
        assert_eq!(words.iter().any(|word| word == keyword), enabled);
        pairing::until(|| other.notification_keywords().unwrap() == words);
    }
    let key_password = uuid::Uuid::new_v4().to_string();
    assert!(alice.export_key_file(" ".into()).is_err());
    let key_file = alice.export_key_file(key_password.clone()).unwrap();
    assert!(key_file.starts_with(b"-----BEGIN MEGOLM SESSION DATA-----"));
    assert!(matches!(
        other.import_key_file(key_file.clone(), uuid::Uuid::new_v4().to_string()),
        Err(ChatError::Recovery)
    ));
    assert!(other.import_key_file(vec![], key_password.clone()).is_err());
    assert!(
        other
            .import_key_file(key_file.clone(), key_password.clone())
            .unwrap()
            > 0
    );
    assert_eq!(other.import_key_file(key_file, key_password).unwrap(), 0);
    verify_pair(&alice, &other);
    let devices = alice.devices().unwrap();
    assert!(devices[0].current);
    assert!(
        devices
            .iter()
            .any(|d| d.id == other_id && !d.current && d.verified)
    );
    if let Some(challenge) = alice.clone().revoke_device(other_id.clone()).unwrap() {
        challenge
            .confirm(std::env::var("ELEMENT_TEST_PASSWORD").unwrap())
            .unwrap();
    }
    assert!(alice.devices().unwrap().iter().all(|d| d.id != other_id));
    let remote_feed = other.sync_feed();
    other.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(40), async {
            while let Some(state) = remote_feed.next().await {
                if state == Connection::Expired {
                    return;
                }
            }
            panic!("missing revocation");
        })
        .await
        .unwrap();
    });
    assert!(bob.devices().unwrap().iter().any(|d| d.current));
    let phone = device(
        port,
        "alice",
        &dir.path().join("phone"),
        &uuid::Uuid::new_v4().to_string(),
        None,
    );
    wait(&phone);
    verify_qr(&alice, &phone);
    phone.logout().unwrap();
    // Keep the normal setup path covered alongside the interrupted setup below.
    let first = alice.clone().prepare_backup().unwrap();
    let outdated = alice.clone().prepare_backup().unwrap();
    first.enable().unwrap();
    alice.wait_for_backup().unwrap();
    assert!(matches!(outdated.enable(), Err(ChatError::BackupExists)));
    drop((first, outdated));
    alice.logout().unwrap();
    let bob = Arc::new(bob);
    assert!(matches!(
        index.search(&bob, &rooms, "NOTES.TXT", None, |_| true, || false),
        Err(ChatError::Login)
    ));
    let draft = bob.clone().prepare_backup().unwrap();
    let stale = bob.clone().prepare_backup().unwrap();
    let recovery = draft.key();
    assert!(!recovery.trim().is_empty());
    assert!(matches!(
        bob.wait_for_backup(),
        Err(ChatError::BackupInactive)
    ));
    // Cut the connection after creating the room backup, before publishing the recovery key.
    let pending = bob.runtime.block_on(draft.start()).unwrap();
    assert!(matches!(stale.enable(), Err(ChatError::BackupExists)));
    let version = backup_version(&bob);
    bob_link.abort();
    assert!(relay.block_on(bob_link).unwrap_err().is_cancelled());
    assert!(draft.enable().is_err());
    assert!(matches!(
        bob.wait_for_backup(),
        Err(ChatError::BackupPending)
    ));
    let wrong_key = stale.key();
    let saved = bob.client.matrix_auth().session().unwrap();
    drop((draft, stale, bob));
    let _bob_link = link(&relay, bob_port, port, None);
    let bob = Arc::new(device(
        bob_port,
        "bob",
        &bob_dir,
        &bob_passphrase,
        Some(saved),
    ));
    wait(&bob);
    assert!(matches!(
        bob.clone().prepare_backup(),
        Err(ChatError::BackupPending)
    ));
    assert!(matches!(
        bob.recover_keys(wrong_key.clone()),
        Err(ChatError::Recovery)
    ));
    assert!(matches!(
        bob.wait_for_backup(),
        Err(ChatError::BackupPending)
    ));
    bob.recover_keys(recovery.clone()).unwrap();
    bob.wait_for_backup().unwrap();
    assert_eq!(backup_version(&bob), version);
    // Model a crash after the server committed the default key, before local cleanup.
    bob.runtime
        .block_on(pending.save(&bob.client, Some(&bob.records())))
        .unwrap();
    bob.recover_keys(recovery.clone()).unwrap();
    bob.wait_for_backup().unwrap();
    assert_eq!(backup_version(&bob), version);
    assert!(matches!(
        bob.clone().prepare_backup(),
        Err(ChatError::BackupExists)
    ));
    bob.logout().unwrap();
    drop(bob);
    let fresh = Arc::new(device(
        port,
        "bob",
        &dir.path().join("fresh"),
        &uuid::Uuid::new_v4().to_string(),
        None,
    ));
    wait(&fresh);
    assert!(fresh.needs_recovery().unwrap());
    assert!(matches!(
        fresh.clone().prepare_backup(),
        Err(ChatError::BackupExists)
    ));
    // State updates can push the encrypted message past the initial /sync window.
    let timeline = Timeline::new(fresh.clone(), id.clone());
    let mut page = timeline.load(false).unwrap();
    for _ in 0..3 {
        if page.posts.iter().any(|p| p.id == later.id) || !page.has_older {
            break;
        }
        page = timeline.load(true).unwrap();
    }
    assert!(page.posts.iter().any(|p| p.id == later.id && p.undecrypted));
    drop(timeline);
    let restored = || {
        fresh
            .history(id.clone())
            .unwrap()
            .into_iter()
            .any(|p| p.id == later.id && !p.undecrypted && p.body == "После обрыва")
    };
    assert!(!restored());
    assert!(matches!(
        fresh.recover_keys(wrong_key),
        Err(ChatError::Recovery)
    ));
    assert!(!restored());
    assert!(fresh.needs_recovery().unwrap());
    let feed = fresh.sync_feed();
    let next_update = |duration| {
        fresh.runtime.block_on(async {
            tokio::time::timeout(duration, feed.next())
                .await
                .ok()
                .flatten()
        })
    };
    // Consume pending sync events before importing keys. Both native shells
    // need a new update after the SDK replaces the encrypted placeholder.
    let drain_deadline = std::time::Instant::now() + Duration::from_secs(5);
    while next_update(Duration::from_millis(300)).is_some() {
        assert!(
            std::time::Instant::now() < drain_deadline,
            "sync did not settle"
        );
    }
    fresh.recover_keys(recovery).unwrap();
    assert!(!fresh.needs_recovery().unwrap());
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        assert_eq!(
            next_update(deadline.saturating_duration_since(std::time::Instant::now())),
            Some(Connection::Online),
            "no refresh after decryption"
        );
        if restored() {
            break;
        }
    }
    // Compare the cached event with a fresh SDK evaluation, as Element does.
    use matrix_sdk::deserialized_responses::{ShieldState, ShieldStateCode, TimelineEventKind};
    pairing::until(|| {
        fresh.client.encryption().verification_state().get()
            == matrix_sdk::encryption::VerificationState::Verified
    });
    let room = fresh.joined(&id).unwrap();
    for event_id in [&later.id, &movie.id] {
        let restored_post = || {
            fresh
                .history(id.clone())
                .unwrap()
                .into_iter()
                .find(|p| p.id == *event_id && !p.undecrypted)
        };
        pairing::until(|| restored_post().is_some());
        let post = restored_post().unwrap();
        fresh.runtime.block_on(async {
            let event = room
                .event(&ruma::EventId::parse(event_id.as_str()).unwrap(), None)
                .await
                .unwrap();
            let TimelineEventKind::Decrypted(event) = event.kind else {
                panic!("expected a decrypted event")
            };
            let info = &event.encryption_info;
            let current = room
                .get_encryption_info(info.session_id().unwrap(), &info.sender)
                .await
                .unwrap();
            assert_eq!(info.verification_state, current.verification_state);
            assert!(matches!(
                current.verification_state.to_shield_state_lax(),
                ShieldState::Grey {
                    code: ShieldStateCode::AuthenticityNotGuaranteed,
                    ..
                }
            ));
        });
        assert_eq!(post.protection, MessageProtection::InsecureSource);
        assert!(post.protection.warning().is_some());
        assert_eq!(post.protection.chat_preview(&post.body), post.body);
    }
    fresh.logout().unwrap();
}

fn backup_version(session: &Session) -> String {
    use matrix_sdk::ruma::api::client::backup::get_latest_backup_info;
    session.runtime.block_on(async {
        session
            .client
            .send(get_latest_backup_info::v3::Request::new())
            .await
            .unwrap()
            .version
    })
}

mod pairing;
use pairing::{verify_pair, verify_qr};

#[test]
#[ignore = "requires scripts/test-matrixrtc.sh"]
fn matrix_rtc() {
    let dir = tempfile::tempdir().unwrap();
    let port = std::env::var("ELEMENT_TEST_PORT").unwrap().parse().unwrap();
    let session = device(port, "caller", dir.path(), "fixture", None);
    let transports = session
        .runtime
        .block_on(session.client.discover_rtc_transports())
        .unwrap()
        .unwrap();
    assert_eq!(transports.len(), 1);
    assert_eq!(transports[0].transport_type(), "livekit");
    assert_eq!(
        transports[0].data()["livekit_service_url"],
        "https://rtc.invalid"
    );

    wait(&session);
    let id = session
        .start_chat(String::new(), Some("Call".into()))
        .unwrap();
    let room = session.joined(&id).unwrap();
    let member = ruma::user_id!("@member:localhost");
    pairing::until(|| {
        session
            .runtime
            .block_on(room.power_levels())
            .is_ok_and(|power| {
                power.user_can_send_state(
                    member,
                    ruma::events::StateEventType::from("org.matrix.msc3401.call.member"),
                ) && !power
                    .user_can_send_state(member, ruma::events::StateEventType::RoomPowerLevels)
            })
    });
    let url = session.start_call(id.clone(), false, None).unwrap();
    assert!(url.url.starts_with("http://127.0.0.1:"));
    assert!(session.start_call(id.clone(), true, None).is_err());
    let first = session.call_info().unwrap();
    check_call_bridge(&session, &url);
    session.start_call(id, true, None).unwrap();
    session.end_call(first.id);
    let second = session.call_info().unwrap();
    assert_eq!(second.phase, CallPhase::Outgoing);
    assert!(second.video);
    session.end_call(second.id);
}

fn check_call_bridge(session: &Session, launch: &CallLaunch) {
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{Value, json};
    use tokio_tungstenite::{
        client_async,
        tungstenite::{Message, client::IntoClientRequest},
    };

    session.runtime.block_on(async {
        let exchange = async {
            let url = url::Url::parse(&launch.url).unwrap();
            let host = format!("127.0.0.1:{}", url.port().unwrap());
            let mut request = format!("ws://{host}/call").into_client_request().unwrap();
            request.headers_mut().insert(
                "Origin",
                url.origin().ascii_serialization().parse().unwrap(),
            );
            request.headers_mut().insert(
                "Sec-WebSocket-Protocol",
                url.fragment().unwrap().parse().unwrap(),
            );
            let stream = tokio::net::TcpStream::connect(host).await.unwrap();
            let (mut socket, _) = client_async(request, stream).await.unwrap();
            let raw = socket.next().await.unwrap().unwrap().into_text().unwrap();
            let hello: Value = serde_json::from_str(&raw).unwrap();
            let widget = hello["id"].as_str().unwrap();
            assert!(
                hello["url"]
                    .as_str()
                    .unwrap()
                    .contains("perParticipantE2EE=true")
            );
            for (action, data) in [
                ("content_loaded", json!({})),
                (
                    "org.matrix.msc4157.update_delayed_event",
                    json!({"delay_id":"other","action":"cancel"}),
                ),
            ] {
                let packet = json!({"api":"fromWidget","action":action,"widgetId":widget,"data":data,"requestId":action});
                socket
                    .send(Message::Text(packet.to_string().into()))
                    .await
                    .unwrap();
            }
            let mut denied = false;
            let mut requested = false;
            while !(denied && requested) {
                let raw = socket.next().await.unwrap().unwrap().into_text().unwrap();
                let reply: Value = serde_json::from_str(&raw).unwrap();
                assert_eq!(reply["widgetId"], widget);
                denied |= reply["response"]["error"]["message"] == "Forbidden";
                requested |= reply["action"] == "capabilities";
            }
            let mute = json!({"api":"fromWidget","widgetId":widget,"action":"io.element.device_mute",
                "requestId":"state","data":{"audio_enabled":true}});
            socket.send(Message::Text(mute.to_string().into())).await.unwrap();
            let mut focused = false;
            loop {
                let raw = socket.next().await.unwrap().unwrap().into_text().unwrap();
                let reply: Value = serde_json::from_str(&raw).unwrap();
                if reply["requestId"] == "state" {
                    assert_eq!(session.call_microphone(&launch.id), Some(true));
                    session.focus_call(&launch.id);
                    session.set_call_microphone(&launch.id, false);
                } else if reply["focus"] == true {
                    focused = true;
                } else if reply["action"] == "io.element.device_mute" {
                    assert!(focused);
                    assert_eq!(reply["widgetId"], widget);
                    assert_eq!(reply["data"]["audio_enabled"], false);
                    break;
                }
            }
            session.end_call(launch.id.clone());
            assert_eq!(session.call_microphone(&launch.id), None);
            loop {
                let raw = socket.next().await.unwrap().unwrap().into_text().unwrap();
                let reply: Value = serde_json::from_str(&raw).unwrap();
                if reply["action"] == "im.vector.hangup" {
                    break;
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(10), exchange)
            .await
            .expect("call bridge stalled");
    });
}

#[test]
#[ignore = "requires scripts/test-matrixrtc-media.sh"]
fn matrix_rtc_media() {
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
    };
    let mut passed = [false; 2];
    for (round, signed) in [true, false].into_iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = ["alex", "blair", "cleo"]
            .map(|name| device(18708, name, &dir.path().join(name), "fixture", None));
        for s in &sessions {
            wait(s);
        }
        let id = sessions[0]
            .start_chat(
                "@blair:localhost:8448 @cleo:localhost:8448".into(),
                Some("Lab".into()),
            )
            .unwrap();
        for s in &sessions[1..] {
            pairing::until(|| {
                s.cached_chats()
                    .unwrap()
                    .iter()
                    .any(|c| c.id == id && c.invited)
            });
            s.respond_to_invite(id.clone(), true).unwrap();
        }
        for (i, s) in sessions.iter().enumerate() {
            pairing::until(|| {
                s.joined(&id).is_ok_and(|room| {
                    s.runtime
                        .block_on(room.latest_encryption_state())
                        .is_ok_and(|state| state.is_encrypted())
                        && s.runtime.block_on(room.power_levels()).is_ok_and(|levels| {
                            levels.user_can_send_state(
                                room.own_user_id(),
                                ruma::events::StateEventType::from(
                                    "org.matrix.msc3401.call.member",
                                ),
                            )
                        })
                })
            });
            let peer = &sessions[(i + 1) % 3].client;
            pairing::until(|| {
                s.runtime
                    .block_on(
                        s.client
                            .encryption()
                            .get_device(peer.user_id().unwrap(), peer.device_id().unwrap()),
                    )
                    .ok()
                    .flatten()
                    .is_some_and(|d| d.is_cross_signed_by_owner() == signed)
            });
        }
        let launches = sessions
            .each_ref()
            .map(|s| s.start_call(id.clone(), true, None).unwrap());
        let mut probe = Command::new("node")
            .arg("scripts/matrixrtc-media.cjs")
            .arg(if signed { "signed" } else { "unsigned" })
            .stdout(Stdio::piped())
            .env_remove("ELEMENT_TEST_PASSWORD")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        serde_json::to_writer(
            probe.stdin.take().unwrap(),
            &launches.each_ref().map(|l| &l.url),
        )
        .unwrap();
        let expected = if signed {
            CallPhase::Active
        } else {
            CallPhase::Untrusted
        };
        let mut seen = [false; 3];
        for _ in 0..450 {
            for (i, s) in sessions.iter().enumerate() {
                seen[i] |= s.call_info().is_some_and(|c| c.phase == expected);
            }
            if seen.iter().all(|ok| *ok) || probe.try_wait().unwrap().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if signed {
            let mut command = String::new();
            BufReader::new(probe.stdout.take().unwrap())
                .read_line(&mut command)
                .unwrap();
            if command.trim() == "leave" {
                sessions[2].end_call(launches[2].id.clone());
            }
        }
        passed[round] = probe.wait().unwrap().success() && seen == [true; 3];
        println!(
            "Expected {expected:?}, observed {seen:?}, probe passed {}",
            passed[round]
        );
    }
    assert_eq!(passed, [true; 2]);
}

#[test]
#[ignore = "requires scripts/test-matrixrtc-media.sh and ELEMENT_WEB_DIR"]
fn matrix_rtc_element_web() {
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Command, Stdio},
    };
    let dir = tempfile::tempdir().unwrap();
    let session = device(18708, "drew", dir.path(), "fixture", None);
    wait(&session);
    let id = session
        .start_chat("@erin:localhost:8448".into(), None)
        .unwrap();
    let mut probe = Command::new("node")
        .arg("scripts/matrixrtc-element.cjs")
        .stdout(Stdio::piped())
        .stdin(Stdio::piped())
        .env_remove("ELEMENT_TEST_PASSWORD")
        .spawn()
        .unwrap();
    let mut input = probe.stdin.take().unwrap();
    let mut output = BufReader::new(probe.stdout.take().unwrap()).lines();
    writeln!(
        input,
        "{}",
        serde_json::json!([id, std::env::var("ELEMENT_TEST_PASSWORD").unwrap()])
    )
    .unwrap();
    assert_eq!(output.next().unwrap().unwrap(), "ready");
    let launch = session.start_call(id.clone(), true, None).unwrap();
    writeln!(input, "{}", serde_json::json!(launch.url)).unwrap();
    assert_eq!(output.next().unwrap().unwrap(), "stopped");
    assert_eq!(session.call_info().unwrap().phase, CallPhase::Active);
    writeln!(input, "true").unwrap();
    assert_eq!(output.next().unwrap().unwrap(), "leave");
    session.end_call(launch.id);

    assert_eq!(output.next().unwrap().unwrap(), "dial");
    pairing::until(|| {
        session
            .call_info()
            .is_some_and(|c| c.phase == CallPhase::Incoming)
    });
    let incoming = session.call_info().unwrap();
    let answer = session.start_call(id, true, Some(incoming.id)).unwrap();
    writeln!(input, "{}", serde_json::json!(answer.url)).unwrap();
    assert_eq!(output.next().unwrap().unwrap(), "leave");
    session.end_call(answer.id);

    let other = device(18708, "fran", &dir.path().join("fran"), "fixture", None);
    wait(&other);
    let group = session
        .start_chat(
            "@fran:localhost:8448 @erin:localhost:8448".into(),
            Some("Lab".into()),
        )
        .unwrap();
    pairing::until(|| {
        other
            .cached_chats()
            .unwrap()
            .iter()
            .any(|c| c.id == group && c.invited)
    });
    other.respond_to_invite(group.clone(), true).unwrap();
    writeln!(input, "{}", serde_json::json!(group)).unwrap();
    assert_eq!(output.next().unwrap().unwrap(), "ready");
    let calls = [session, other].map(|s| {
        let launch = s.start_call(group.clone(), true, None).unwrap();
        (s, launch)
    });
    writeln!(
        input,
        "{}",
        serde_json::json!(calls.each_ref().map(|(_, l)| &l.url))
    )
    .unwrap();
    assert!(probe.wait().unwrap().success());
    for (s, l) in calls {
        s.end_call(l.id);
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires local Synapse and LiveKit in scripts/test-matrixrtc-media.sh"]
fn matrix_rtc_native_membership() {
    let dir = tempfile::tempdir().unwrap();
    let owner = device(18708, "native", dir.path(), "fixture", None);
    wait(&owner);
    let id = owner
        .start_chat(String::new(), Some("Native".into()))
        .unwrap();
    let room = owner.joined(&id).unwrap();
    let joined = || {
        room.is_device_in_active_room_call(room.own_user_id(), owner.client.device_id().unwrap())
    };
    pairing::until(|| {
        owner
            .runtime
            .block_on(owner.check_call_room(&room))
            .is_some()
    });
    assert!(!joined());
    let attempt = owner.start_native_call(id.clone(), false, None).unwrap();
    assert!(owner.start_native_call(id.clone(), true, None).is_err());
    pairing::until(joined);
    owner.end_call(attempt.clone());
    pairing::until(|| !joined());
    let next = owner.start_native_call(id, false, None).unwrap();
    owner.end_call(attempt);
    pairing::until(joined);
    assert_eq!(owner.call_info().unwrap().id, next);
    owner.end_call(next);
    pairing::until(|| !joined());
    let guest = device(18708, "peer", &dir.path().join("peer"), "fixture", None);
    wait(&guest);
    let dm = owner
        .start_chat("@peer:localhost:8448".into(), None)
        .unwrap();
    pairing::until(|| {
        guest
            .cached_chats()
            .unwrap()
            .iter()
            .any(|c| c.id == dm && c.invited)
    });
    guest.respond_to_invite(dm.clone(), true).unwrap();
    let dm_room = owner.joined(&dm).unwrap();
    let remote = guest.joined(&dm).unwrap();
    pairing::until(|| {
        owner
            .runtime
            .block_on(owner.check_call_room(&dm_room))
            .is_some()
    });
    pairing::until(|| {
        guest
            .runtime
            .block_on(guest.check_call_room(&remote))
            .is_some()
    });
    pairing::until(|| {
        owner
            .runtime
            .block_on(dm_room.get_member(guest.client.user_id().unwrap()))
            .ok()
            .flatten()
            .is_some_and(|member| {
                *member.membership() == ruma::events::room::member::MembershipState::Join
            })
    });
    let incoming = || {
        guest
            .call_info()
            .filter(|c| c.room == dm && c.phase == CallPhase::Incoming)
    };
    let attempt = owner.start_native_call(dm.clone(), true, None).unwrap();
    pairing::until(|| incoming().is_some());
    guest.end_call(incoming().unwrap().id);
    pairing::until(|| {
        owner
            .call_info()
            .is_some_and(|c| c.id == attempt && c.phase == CallPhase::Declined)
    });
    pairing::until(|| !dm_room.has_active_room_call() && !remote.has_active_room_call());
    let retry = owner.start_native_call(dm.clone(), false, None).unwrap();
    pairing::until(|| incoming().is_some() && remote.has_active_room_call());
    let answer = guest
        .start_native_call(dm.clone(), false, Some(incoming().unwrap().id))
        .unwrap();
    pairing::until(|| dm_room.active_room_call_participants().len() == 2);
    std::thread::sleep(Duration::from_secs(13));
    assert_eq!(remote.active_room_call_participants().len(), 2);
    owner.end_call(retry);
    guest.end_call(answer);
    pairing::until(|| !dm_room.has_active_room_call() && !remote.has_active_room_call());

    let third = device(18708, "third", &dir.path().join("third"), "fixture", None);
    wait(&third);
    let group = owner
        .start_chat(
            "@peer:localhost:8448 @third:localhost:8448".into(),
            Some("Group".into()),
        )
        .unwrap();
    for s in [&guest, &third] {
        pairing::until(|| {
            s.cached_chats()
                .unwrap()
                .iter()
                .any(|c| c.id == group && c.invited)
        });
        s.respond_to_invite(group.clone(), true).unwrap();
    }
    let mut attempts = vec![];
    for (n, s) in [&owner, &guest, &third].into_iter().enumerate() {
        let room = s.joined(&group).unwrap();
        pairing::until(|| {
            s.runtime.block_on(s.check_call_room(&room)).is_some()
                && room.active_room_call_participants().len() == n
        });
        attempts.push((s, s.start_native_call(group.clone(), false, None).unwrap()));
    }
    let room = owner.joined(&group).unwrap();
    pairing::until(|| room.active_room_call_participants().len() == 3);
    for (s, id) in attempts {
        s.end_call(id);
    }
    pairing::until(|| !room.has_active_room_call());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires scripts/test-matrixrtc-native.sh --audio and ELEMENT_WEB_DIR"]
fn matrix_rtc_native_audio() {
    element_audio(false);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires scripts/test-matrixrtc-native.sh --element and ELEMENT_CALL_STANDALONE_ARCHIVE"]
fn matrix_rtc_native_element() {
    element_audio(true);
}

#[cfg(target_os = "macos")]
fn element_audio(modern: bool) {
    use crate::calls::native::{
        Format,
        keys::{Inbox, Key},
        sticky,
    };
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Command, Stdio},
        time::Duration,
    };
    let dir = tempfile::tempdir().unwrap();
    let s = device(18708, "native", dir.path(), "fixture", None);
    wait(&s);
    let user = ruma::UserId::parse("@erin:localhost:8448").unwrap();
    let id = s.start_chat(user.to_string(), None).unwrap();
    let room = s.joined(&id).unwrap();
    let mut web = Command::new("node")
        .args([
            "scripts/matrixrtc-element.cjs",
            if modern { "standalone" } else { "native" },
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .env_remove("ELEMENT_TEST_PASSWORD")
        .spawn()
        .unwrap();
    let mut input = web.stdin.take().unwrap();
    let mut output = BufReader::new(web.stdout.take().unwrap()).lines();
    let mut read = || output.next().unwrap().unwrap();
    writeln!(
        input,
        "{}",
        serde_json::json!([id, std::env::var("ELEMENT_TEST_PASSWORD").unwrap()])
    )
    .unwrap();
    assert!(read() == "ready");
    let device: ruma::OwnedDeviceId = read().into();
    assert!(
        !device.as_str().is_empty() && device.as_str().chars().all(|x| x.is_ascii_alphanumeric())
    );
    let active = || {
        if modern {
            sticky::active(&room, &user, &device).is_some()
        } else {
            room.is_device_in_active_room_call(&user, &device)
        }
    };
    let start = |session: &Session,
                 probe: &mut audio::Probe,
                 answer,
                 invite: Option<&mut std::process::ChildStdin>| {
        let room = session.joined(&id).unwrap();
        let own = session.client.device_id().unwrap();
        let legacy = (!modern).then(|| {
            let (inbox, rx) =
                Inbox::element_web_probe(room.clone(), user.clone(), device.clone()).unwrap();
            session.sync_feed().line().native_inbox = Some(inbox);
            rx
        });
        let format = if modern {
            Format::Sticky
        } else {
            Format::Legacy
        };
        let (attempt, grant) = session
            .prepare_native_call(id.clone(), true, answer, format)
            .unwrap();
        if let Some(pipe) = invite {
            writeln!(pipe, "true").unwrap();
        }
        let (rx, local, remote) = if let Some(rx) = legacy {
            pairing::until(|| room.is_device_in_active_room_call(&user, &device));
            assert!(Inbox::open(room.clone(), user.clone(), device.clone()).is_none());
            (
                rx,
                format!("{}:{own}", room.own_user_id()),
                format!("{user}:{device}"),
            )
        } else {
            let local = || sticky::identity(&room, room.own_user_id(), own);
            let remote = || sticky::identity(&room, &user, &device);
            pairing::until(|| local().is_some() && remote().is_some());
            let (inbox, rx) = Inbox::open(room.clone(), user.clone(), device.clone()).unwrap();
            session.sync_feed().line().native_inbox = Some(inbox);
            (rx, local().unwrap(), remote().unwrap())
        };
        probe.connect(&grant.url, &grant.jwt, &room, &local, &remote);
        (attempt, rx)
    };
    // Join the encrypted room on both devices before the first membership is sent.
    let other = self::device(18708, "native", &dir.path().join("other"), "fixture", None);
    wait(&other);
    pairing::until(|| other.joined(&id).is_ok());
    if modern {
        verify_pair(&s, &other);
    }
    let mut probe = audio::Probe::new();
    for incoming in [false, true] {
        let answer = if incoming {
            if modern {
                writeln!(input, "true").unwrap();
            }
            assert!(read() == "dial");
            pairing::until(|| {
                s.call_info()
                    .is_some_and(|c| c.phase == CallPhase::Incoming && c.room == id)
                    && (modern || active())
            });
            Some(s.call_info().unwrap().id)
        } else {
            None
        };
        let (attempt, rx) = start(&s, &mut probe, answer, (!incoming).then_some(&mut input));
        assert_eq!(probe.command("publish"), -5);
        println!("audio member 1");
        let index = rx.recv_timeout(Duration::from_secs(16)).unwrap();
        println!("audio key 1");
        let generate = || {
            let mut key = Key::new(vec![0; if modern { 32 } else { 16 }]);
            getrandom::fill(key.as_mut()).unwrap();
            key
        };
        let wrong = generate();
        probe.install("remote", index, &wrong);
        let mut sample = || {
            writeln!(input, "\"sample\"").unwrap();
            let count = read().parse::<i32>().unwrap();
            println!("audio sample {count}");
            count
        };
        let mut inbound = None;
        for local in [255, 0] {
            let key = generate();
            probe.install("local", local, &key);
            if local == 255 {
                assert_eq!(probe.command("publish"), 0);
            }
            std::thread::sleep(Duration::from_secs(2));
            assert_eq!(sample(), 0);
            if local == 255 {
                assert_eq!(probe.command("heard"), 0);
                assert!(active());
                inbound = s.take_media_key(&attempt, index);
                probe.install("remote", index, inbound.as_ref().unwrap());
            }
            let before = probe.command("heard");
            assert!(before >= 0);
            s.runtime
                .block_on(s.send_media_key(&attempt, &room, &user, &device, local, &key))
                .unwrap();
            println!("audio sent 1");
            assert!((0..6).any(|_| sample() >= 10));
            assert!(probe.command("heard") > before + 10);
        }
        assert_eq!(probe.command("reconnect"), 0);
        let restored = probe.command("heard");
        assert!(restored > 0);
        assert!((0..6).any(|_| sample() >= 10));
        assert!(probe.command("heard") > restored + 10);
        if incoming {
            // A second Matrix device enters the same call and leaves. Only the original remains.
            let second = other.client.device_id().unwrap();
            let active = || {
                if modern {
                    sticky::active(&room, room.own_user_id(), second).is_some()
                } else {
                    room.is_device_in_active_room_call(room.own_user_id(), second)
                }
            };
            let mut listener = audio::Probe::new();
            let invite = other
                .call_info()
                .filter(|c| c.phase == CallPhase::Incoming && c.room == id)
                .map(|c| c.id);
            let (extra, other_keys) = start(&other, &mut listener, invite, None);
            pairing::until(active);
            let slot = other_keys.recv_timeout(Duration::from_secs(10)).unwrap();
            listener.install("remote", slot, &other.take_media_key(&extra, slot).unwrap());
            std::thread::sleep(Duration::from_secs(3));
            assert!(listener.command("heard") > 10);
            // Keep only the test receiver connected with its old key to verify exclusion.
            other.end_call(extra);
            pairing::until(|| !active());
            assert!(
                s.runtime
                    .block_on(s.send_media_key(
                        &attempt,
                        &room,
                        room.own_user_id(),
                        second,
                        1,
                        &generate()
                    ))
                    .is_none()
            );
            let next = rx.recv_timeout(Duration::from_secs(12)).unwrap();
            assert_ne!(index, next);

            std::thread::sleep(Duration::from_secs(3));
            let excluded = listener.command("heard");
            assert!(excluded > 0);
            let held = probe.command("heard");
            std::thread::sleep(Duration::from_millis(900));
            assert_eq!(probe.command("heard"), held);
            let replacement = s.take_media_key(&attempt, next).unwrap();
            assert!(inbound.unwrap().as_slice() != replacement.as_slice());
            probe.install("remote", next, &replacement);
            // Element can issue distinct updates on entry and on departure.
            while let Ok(slot) = rx.recv_timeout(Duration::from_millis(500)) {
                probe.install("remote", slot, &s.take_media_key(&attempt, slot).unwrap());
            }
            assert!(sample() >= 10);
            pairing::until(|| probe.command("heard") > held + 10);
            assert_eq!(listener.command("heard"), excluded);
            assert_eq!(listener.command("stop"), 0);
            listener.quit();
        }
        writeln!(input, "\"silence\"").unwrap();
        assert!(read() == "silent");
        std::thread::sleep(Duration::from_secs(1));
        let quiet = probe.command("heard");
        assert!(quiet > 0);
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(probe.command("heard"), quiet);
        assert!(active());
        assert_eq!(probe.command("stop"), 0);
        assert_eq!(probe.command("stop"), 0);
        writeln!(input, "\"leave\"").unwrap();
        assert!(read() == "leave");
        if modern {
            pairing::until(|| !active());
        }
        s.end_call(attempt);
        pairing::until(|| !room.has_active_room_call());
    }
    probe.quit();
    assert!(web.wait().unwrap().success());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires scripts/test-matrixrtc-native.sh --sticky"]
fn matrix_rtc_native_sticky() {
    let dir = tempfile::tempdir().unwrap();
    let owner = device(18708, "native", dir.path(), "fixture", None);
    wait(&owner);
    use crate::calls::native::{
        Format,
        keys::{Inbox, Key},
        sticky,
    };
    let peer = device(18708, "peer", &dir.path().join("peer"), "fixture", None);
    wait(&peer);
    let id = owner
        .start_chat("@peer:localhost:8448".into(), None)
        .unwrap();
    pairing::until(|| {
        peer.cached_chats()
            .unwrap()
            .iter()
            .any(|c| c.id == id && c.invited)
    });
    peer.respond_to_invite(id.clone(), true).unwrap();
    let sides = [&owner, &peer];
    let rooms = sides.map(|s| s.joined(&id).unwrap());
    let user = |i: usize| sides[i].client.user_id().unwrap();
    let device = |i: usize| sides[i].client.device_id().unwrap();
    let active = |i: usize, j: usize| sticky::active(&rooms[i], user(j), device(j));
    for i in 0..2 {
        pairing::until(|| {
            sides[i]
                .runtime
                .block_on(sides[i].check_call_room(&rooms[i]))
                .is_some()
                && sides[i]
                    .runtime
                    .block_on(rooms[i].get_member(user(1 - i)))
                    .unwrap()
                    .is_some_and(|m| {
                        *m.membership() == ruma::events::room::member::MembershipState::Join
                    })
        });
    }
    let mut previous = [None, None];
    for caller in 0..2 {
        let callee = 1 - caller;
        let (a, first) = sides[caller]
            .prepare_native_call(id.clone(), false, None, Format::Sticky)
            .unwrap();
        pairing::until(|| {
            sides[callee]
                .call_info()
                .is_some_and(|c| c.room == id && c.phase == CallPhase::Incoming)
        });
        let answer = sides[callee].call_info().unwrap().id;
        let (b, second) = sides[callee]
            .prepare_native_call(id.clone(), false, Some(answer), Format::Sticky)
            .unwrap();
        let attempts = if caller == 0 { [a, b] } else { [b, a] };
        let grants = if caller == 0 {
            [first, second]
        } else {
            [second, first]
        };
        let mut probes = [audio::Probe::new(), audio::Probe::new()];
        let rx = [0, 1].map(|i| {
            let j = 1 - i;
            pairing::until(|| active(i, i).is_some() && active(i, j).is_some());
            assert!(!rooms[i].has_active_room_call());
            let (inbox, rx) =
                Inbox::open(rooms[i].clone(), user(j).to_owned(), device(j).to_owned()).unwrap();
            sides[i].sync_feed().line().native_inbox = Some(inbox);
            let identity = |n| sticky::identity(&rooms[i], user(n), device(n)).unwrap();
            probes[i].connect(
                &grants[i].url,
                &grants[i].jwt,
                &rooms[i],
                &identity(i),
                &identity(j),
            );
            rx
        });
        drop(grants);
        for i in 0..2 {
            let Some(old) = previous[i].replace(active(i, i).unwrap()) else {
                continue;
            };
            let j = 1 - i;
            assert_ne!(Some(&old), previous[i].as_ref());
            // A delayed Olm event from the right device, but its previous membership.
            // Reuse slot zero so accepting it would suppress the new key below.
            let stale = serde_json::json!({
                "room_id":id, "member_id":old, "member":{"claimed_device_id":device(i)},
                "media_key":{"index":0,"key":ruma::serde::Base64::<ruma::serde::base64::Standard>::new(vec![7;32]).encode()}
            });
            let failures = sides[i]
                .runtime
                .block_on(sides[i].client.send_encrypted_to_device(
                    &"m.rtc.encryption_key".into(),
                    std::collections::BTreeMap::from([(
                        user(j).to_owned(),
                        vec![device(j).to_owned().into()],
                    )]),
                    ruma::serde::Raw::from_json(serde_json::value::to_raw_value(&stale).unwrap()),
                ))
                .unwrap();
            assert!(failures.is_empty());
        }
        let send = |i: usize, attempt: &str, key: &Key| {
            sides[i].runtime.block_on(sides[i].send_media_key(
                attempt,
                &rooms[i],
                user(1 - i),
                device(1 - i),
                0,
                key,
            ))
        };
        assert_eq!(probes[caller].command("share"), -5);
        for i in 0..2 {
            let mut key = Key::new(vec![0; 32]);
            getrandom::fill(key.as_mut()).unwrap();
            probes[i].install("local", 0, &key);
            assert_eq!(probes[i].command("publish"), 0);
            assert!(send(i, "stale", &key).is_none());
            send(i, &attempts[i], &key).unwrap();
            send(i, &attempts[i], &key).unwrap();
        }
        assert_eq!(probes[caller].command("share"), 0);
        pairing::until(|| probes[callee].command("screen") == 1);
        std::thread::sleep(Duration::from_secs(2));
        assert_eq!(probes[callee].command("changes"), 0);
        for i in 0..2 {
            assert_eq!(probes[i].command("heard"), 0);
            let index = rx[i].recv_timeout(Duration::from_secs(8)).unwrap();
            assert!(rx[i].try_recv().is_err());
            assert!(sides[i].take_media_key("stale", index).is_none());
            let key = sides[i].take_media_key(&attempts[i], index).unwrap();
            assert!(key.as_slice() != [7; 32]);
            assert!(sides[i].take_media_key(&attempts[i], index).is_none());
            probes[i].install("remote", index, &key);
        }
        std::thread::sleep(Duration::from_secs(3));
        for probe in &mut probes {
            assert!(probe.command("heard") > 10);
        }
        let changes = probes[callee].command("changes");
        assert!(changes >= 3);
        let heard = probes[callee].command("heard");
        assert_eq!(probes[callee].command("window"), 0);
        assert!(probes[callee].command("heard") > heard);
        assert_eq!(probes[caller].command("reconnect"), 0);
        let before = probes.each_mut().map(|p| p.command("heard"));
        std::thread::sleep(Duration::from_secs(4));
        assert!(probes[callee].command("changes") > changes + 2);
        for i in 0..2 {
            assert!(probes[i].command("heard") > before[i] + 10);
        }
        assert_eq!(probes[callee].command("screen"), 1);
        assert_eq!(probes[caller].command("unshare"), 0);
        pairing::until(|| probes[callee].command("screen") == 0);
        let stopped = probes[callee].command("changes");
        let audio = probes[callee].command("heard");
        std::thread::sleep(Duration::from_secs(2));
        assert_eq!(probes[callee].command("changes"), stopped);
        assert!(probes[callee].command("heard") > audio + 10);
        // Hold a delivery across hangup. Neither side may consume it afterwards.
        for i in 0..2 {
            let mut pending = Key::new(vec![0; 32]);
            getrandom::fill(pending.as_mut()).unwrap();
            sides[i]
                .runtime
                .block_on(sides[i].send_media_key(
                    &attempts[i],
                    &rooms[i],
                    user(1 - i),
                    device(1 - i),
                    1,
                    &pending,
                ))
                .unwrap();
        }
        for inbox in &rx {
            assert_eq!(inbox.recv_timeout(Duration::from_secs(5)).unwrap(), 1);
        }
        assert_eq!(probes[caller].command("cancel"), 0);
        assert_eq!(probes[caller].command("heard"), -2);
        for mut probe in probes {
            assert_eq!(probe.command("stop"), 0);
            probe.quit();
        }
        sides[caller].end_call(attempts[caller].clone());
        pairing::until(|| active(callee, caller).is_none());
        assert!(send(callee, &attempts[callee], &Key::new(vec![0; 32])).is_none());
        for i in 0..2 {
            assert!(sides[i].take_media_key(&attempts[i], 1).is_none());
        }
        sides[callee].end_call(attempts[callee].clone());
    }
}
