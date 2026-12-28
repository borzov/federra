use super::*;

pub(super) fn check_preferences(
    alice: &Session,
    bob: &Session,
    id: &str,
    event: &str,
    wait: fn(&Session),
    receive: fn(&Session, &str, &str) -> Post,
) {
    let change = |action| alice.room_options(id.into(), Some(action)).unwrap();
    let before = alice.room_options(id.into(), None).unwrap();
    assert!(before.can_address && before.can_history);
    assert!(before.encrypted);
    assert!(!before.history_rules.iter().any(|r| r == "world_readable"));
    assert!(
        alice
            .room_options(
                id.into(),
                Some(RoomChange::History {
                    visibility: "world_readable".into()
                })
            )
            .is_err()
    );
    assert!(before.access_rules.iter().any(|r| r == "knock"));
    change(RoomChange::Access {
        rule: "knock".into(),
    });
    assert_eq!(bob.room_options(id.into(), None).unwrap().access, "knock");
    change(RoomChange::Access {
        rule: before.access.clone(),
    });
    let address = format!("#room-{}:{}", uuid::Uuid::new_v4(), before.server);
    assert!(matches!(
        bob.room_options(
            id.into(),
            Some(RoomChange::AddLocal {
                address: address.clone()
            })
        ),
        Err(ChatError::Membership)
    ));
    let local = change(RoomChange::AddLocal {
        address: address.clone(),
    });
    assert!(local.local.unwrap().contains(&address));
    let published = change(RoomChange::Publish {
        address: address.clone(),
    });
    assert!(published.public.contains(&address));
    change(RoomChange::Main {
        address: Some(address.clone()),
    });
    assert_eq!(
        alice.room_options(id.into(), None).unwrap().main.as_ref(),
        Some(&address)
    );
    assert!(
        alice
            .room_options(
                id.into(),
                Some(RoomChange::RemoveLocal {
                    address: address.clone()
                })
            )
            .is_err()
    );
    change(RoomChange::Unpublish {
        address: address.clone(),
    });
    let removed = change(RoomChange::RemoveLocal {
        address: address.clone(),
    });
    assert!(!removed.local.unwrap().contains(&address));
    let history = if before.history == "joined" {
        "invited"
    } else {
        "joined"
    };
    change(RoomChange::History {
        visibility: history.into(),
    });
    assert_eq!(bob.room_options(id.into(), None).unwrap().history, history);
    change(RoomChange::History {
        visibility: before.history,
    });

    let settings = |session: &Session| {
        let room = session
            .cached_chats()
            .unwrap()
            .into_iter()
            .find(|c| c.id == id)
            .unwrap();
        (room.favourite, room.alerts, room.marked_unread)
    };
    for (flag, mode) in [
        (true, Alerts::Silent),
        (true, Alerts::All),
        (true, Alerts::Mentions),
        (false, Alerts::Default),
    ] {
        alice.set_favourite(id.into(), flag).unwrap();
        alice.set_unread(id.into(), flag).unwrap();
        if mode == Alerts::Silent {
            alice
                .apply_notice(
                    &alice.notice_settings().unwrap().tag,
                    id.into(),
                    event.into(),
                    NoticeAction::Mute,
                )
                .unwrap();
        } else {
            alice.set_alerts(id.into(), mode).unwrap();
        }
        for _ in 0..10 {
            if settings(alice) == (flag, mode, flag) {
                break;
            }
            wait(alice);
        }
        assert_eq!(settings(alice), (flag, mode, flag));
        assert_eq!(settings(bob), (false, Alerts::Default, false));
        if mode == Alerts::Silent {
            let feed = alice.sync_feed();
            feed.take_notices(Delivery::Off, None);
            bob.send(id.into(), "Без уведомления".into()).unwrap();
            receive(alice, id, "Без уведомления");
            assert!(feed.take_notices(Delivery::Preview, None).is_empty());
        }
    }
}

pub(super) fn check_reactions(
    alice: &Session,
    bob: &Session,
    room: &str,
    target: &str,
    wait: fn(&Session),
) {
    let check = |session: &Session, count, mine| {
        for _ in 0..10 {
            let item = session
                .history(room.into())
                .unwrap()
                .into_iter()
                .find(|p| p.id == target)
                .unwrap();
            assert!(item.edited);
            if item.reactions
                == [Reaction {
                    key: "🔥".into(),
                    count,
                    mine,
                }]
            {
                return;
            }
            wait(session);
        }
        panic!("reaction did not converge: {count} {mine}");
    };
    let set = |session: &Session, enabled| {
        session
            .set_reaction(room.into(), target.into(), "🔥".into(), enabled)
            .unwrap()
    };
    set(alice, true);
    check(bob, 1, false);
    check(alice, 1, true);
    set(alice, true);
    set(bob, false);
    set(bob, true);
    check(alice, 2, true);
    set(alice, false);
    check(bob, 1, true);
    check(alice, 1, false);
}

pub(super) fn check_forward(
    alice: &Session,
    bob: &Session,
    source: &str,
    post: &Post,
    wait: fn(&Session),
) -> String {
    let plain = alice
        .runtime
        .block_on(
            alice
                .client
                .create_room(matrix_sdk::ruma::api::client::room::create_room::v3::Request::new()),
        )
        .unwrap();
    let plaintext = plain.room_id().to_string();
    assert!(matches!(
        alice.forward_text(
            source.into(),
            post.id.clone(),
            post.body.clone(),
            plaintext,
            false
        ),
        Err(ChatError::Forward)
    ));
    assert!(matches!(
        alice.forward_text(
            source.into(),
            post.id.clone(),
            post.body.clone(),
            source.into(),
            true
        ),
        Err(ChatError::Forward)
    ));
    let destination = alice
        .start_chat("@bob:localhost".into(), Some("Тест".into()))
        .unwrap();
    for _ in 0..10 {
        if bob
            .cached_chats()
            .unwrap()
            .iter()
            .any(|r| r.id == destination && r.invited)
        {
            break;
        }
        wait(bob);
    }
    assert!(
        bob.forward_text(
            source.into(),
            post.id.clone(),
            post.body.clone(),
            destination.clone(),
            true
        )
        .is_err()
    );
    bob.respond_to_invite(destination.clone(), true).unwrap();
    for _ in 0..10 {
        if alice
            .cached_chats()
            .unwrap()
            .iter()
            .any(|r| r.id == destination && r.encrypted)
            && alice
                .runtime
                .block_on(
                    alice
                        .room(&destination)
                        .unwrap()
                        .get_member_no_sync(bob.client.user_id().unwrap()),
                )
                .unwrap()
                .is_some_and(|member| {
                    member.membership()
                        == &matrix_sdk::ruma::events::room::member::MembershipState::Join
                })
        {
            break;
        }
        wait(alice);
    }
    let send = |text| {
        alice.forward_text(
            source.into(),
            post.id.clone(),
            text,
            destination.clone(),
            false,
        )
    };
    assert!(send("Привет".into()).is_err());
    send(post.body.clone()).unwrap();
    destination
}

pub(super) fn check_receipts(
    alice: &Session,
    bob: &Session,
    room: &str,
    event: &str,
    wait: fn(&Session),
) {
    use matrix_sdk::ruma::events::receipt::{ReceiptThread, ReceiptType};
    let read = |s: &Session| {
        // A send may reach the recipient before the sender sees its sync echo.
        for _ in 0..10 {
            if let Some(post) = s
                .history(room.into())
                .unwrap()
                .into_iter()
                .find(|p| p.id == event)
            {
                if post.seen {
                    assert_eq!(post.readers, [alice.client.user_id().unwrap().as_str()]);
                } else {
                    assert!(post.readers.is_empty());
                }
                return post.seen;
            }
            wait(s);
        }
        panic!("receipt target missing after sync")
    };
    let private = |s: &Session| {
        s.runtime
            .block_on(s.room(room).unwrap().load_user_receipt(
                ReceiptType::ReadPrivate,
                &ReceiptThread::Unthreaded,
                alice.client.user_id().unwrap(),
            ))
            .unwrap()
            .map(|(id, _)| id.to_string())
    };
    let unread = || {
        alice
            .cached_chats()
            .unwrap()
            .into_iter()
            .find(|r| r.id == room)
            .unwrap()
            .unread
    };
    assert!(!read(bob));
    assert!(
        unread() > 0,
        "incoming message should increment the room badge"
    );
    let marked = || alice.room(room).unwrap().is_marked_unread();
    alice.set_unread(room.into(), true).unwrap();
    for _ in 0..10 {
        if marked() {
            break;
        }
        wait(alice);
    }
    assert!(marked());
    assert!(
        alice
            .mark_read(room.into(), "$unknown".into(), ReadVisibility::Public)
            .is_err()
    );
    assert!(marked(), "a stale receipt must preserve the manual mark");
    alice
        .apply_notice(
            &alice.notice_settings().unwrap().tag,
            room.into(),
            event.into(),
            NoticeAction::Read,
        )
        .unwrap();
    for _ in 0..10 {
        if private(alice).as_deref() == Some(event) && unread() == 0 && !marked() {
            break;
        }
        wait(alice);
    }
    assert_eq!(private(alice).as_deref(), Some(event));
    assert!(!marked(), "private read must also clear the manual mark");
    assert_eq!(unread(), 0, "private read must clear the room badge");
    assert!(!read(bob));
    alice
        .mark_read(room.into(), event.into(), ReadVisibility::Public)
        .unwrap();
    for _ in 0..10 {
        if read(bob) {
            break;
        }
        wait(bob);
    }
    assert!(read(bob));
    assert!(!read(alice));
    assert!(private(bob).is_none());
}

pub(super) fn check_pins(
    alice: &Session,
    bob: &Session,
    id: &str,
    first: &str,
    second: &str,
    wait: fn(&Session),
) {
    let check = |s: &Session, expected: &[&str]| {
        for _ in 0..10 {
            let history = s.history(id.into()).unwrap();
            let pins: Vec<_> = history
                .iter()
                .filter(|p| p.pinned)
                .map(|p| p.id.as_str())
                .collect();
            if pins == expected {
                return;
            }
            wait(s);
        }
        panic!("pins did not converge");
    };
    let set = |s: &Session, target: &str, pin| s.set_pinned(id.into(), target.into(), pin);
    assert!(set(bob, first, true).is_err());
    assert!(set(alice, "$unknown", true).is_err());
    set(alice, first, true).unwrap();
    check(alice, &[first]);
    check(bob, &[first]);
    assert!(set(bob, first, false).is_err());
    set(alice, first, true).unwrap();
    set(alice, second, true).unwrap();
    check(bob, &[first, second]);
    set(alice, first, false).unwrap();
    check(bob, &[second]);
    set(alice, second, false).unwrap();
    check(alice, &[]);
    check(bob, &[]);
}

pub(super) fn check_thread(
    alice: &Session,
    bob: &Session,
    id: &str,
    root: &Post,
    other: &Post,
    receive: fn(&Session, &str, &str) -> Post,
    wait: fn(&Session),
) {
    alice
        .save_thread_draft(
            id.into(),
            root.id.clone(),
            "Текст".into(),
            Some(root.id.clone()),
        )
        .unwrap();
    let draft = alice
        .thread_draft(id.into(), root.id.clone())
        .unwrap()
        .unwrap();
    assert_eq!(draft.text, "Текст");
    assert_eq!(draft.reply.as_ref(), Some(&root.id));
    assert!(
        alice
            .thread_draft(id.into(), other.id.clone())
            .unwrap()
            .is_none()
    );
    alice
        .save_thread_draft(id.into(), root.id.clone(), String::new(), None)
        .unwrap();
    assert!(
        alice
            .thread_draft(id.into(), root.id.clone())
            .unwrap()
            .is_none()
    );
    let history = |s: &Session| s.thread_history(id.into(), root.id.clone()).unwrap();
    assert_eq!(history(alice).len(), 1, "ordinary replies are not a thread");
    assert!(
        alice
            .enqueue_thread(
                id.into(),
                root.id.clone(),
                Some(other.id.clone()),
                "invalid".into()
            )
            .is_err()
    );
    alice
        .enqueue_thread(
            id.into(),
            root.id.clone(),
            None,
            "Обсуждение @bob:localhost".into(),
        )
        .unwrap();
    let first = receive(bob, id, "Обсуждение @bob:localhost");
    assert_eq!(first.thread_root.as_ref(), Some(&root.id));
    assert!(first.reply_to.is_none());
    assert!(first.mentions_me);
    assert!(
        bob.enqueue_thread(id.into(), first.id.clone(), None, "nested".into())
            .is_err()
    );
    bob.enqueue_thread(
        id.into(),
        root.id.clone(),
        Some(first.id.clone()),
        "Внутри ветки".into(),
    )
    .unwrap();
    let second = receive(alice, id, "Внутри ветки");
    assert_eq!(second.thread_root.as_ref(), Some(&root.id));
    assert_eq!(second.reply_to.as_ref(), Some(&first.id));
    let posts = history(alice);
    assert_eq!(
        posts.iter().map(|p| p.body.as_str()).collect::<Vec<_>>(),
        [
            root.body.as_str(),
            "Обсуждение @bob:localhost",
            "Внутри ветки"
        ]
    );
    assert!(posts[0].edited);
    assert_eq!(posts[0].thread_unread, 1);
    bob.enqueue_thread(id.into(), other.id.clone(), None, "Вторая ветка".into())
        .unwrap();
    let another = receive(alice, id, "Вторая ветка");
    let mark = |target: &str| alice.mark_thread_read(id.into(), root.id.clone(), target.into());
    assert!(mark(&first.id).is_err(), "stale target");
    assert!(mark(&another.id).is_err(), "wrong thread");
    let unread = || {
        let room = alice.history(id.into()).unwrap();
        let count = |p: &Post| room.iter().find(|r| r.id == p.id).unwrap().thread_unread;
        (count(root), count(other))
    };
    assert_eq!(unread(), (1, 1));
    mark(&second.id).unwrap();
    for _ in 0..10 {
        if unread() == (0, 1) {
            break;
        }
        wait(alice);
    }
    assert_eq!(unread(), (0, 1));
    assert_eq!(history(alice)[0].thread_unread, 0);
    // Reading the whole room also covers the other discussion.
    alice
        .mark_read(id.into(), another.id.clone(), ReadVisibility::Private)
        .unwrap();
    for _ in 0..10 {
        if unread() == (0, 0) {
            break;
        }
        wait(alice);
    }
    assert_eq!(unread(), (0, 0));
    assert_eq!(
        alice.thread_history(id.into(), other.id.clone()).unwrap()[0].thread_unread,
        0
    );
    assert_eq!(
        history(bob)[0].thread_unread,
        0,
        "my reply is an implicit read boundary"
    );
    alice
        .edit_message(id.into(), first.id.clone(), "**Правка** в ветке".into())
        .unwrap();
    let updated = receive(bob, id, "**Правка** в ветке");
    assert!(updated.spans.iter().any(|r| r.bold && r.text == "Правка"));
    assert_eq!(updated.thread_root.as_ref(), Some(&root.id));
    let thread = history(bob);
    assert_eq!(thread[1].body, updated.body);
    assert!(thread[1].edited);
    assert!(!thread[1].mentions_me, "removed mention survived edit");
    let more = || bob.load_older_replies(id.into(), root.id.clone()).unwrap();
    assert!(!more());
    assert!(
        !more(),
        "reopening a fully loaded discussion must still reach its start"
    );
    assert!(
        history(bob) == thread,
        "overlap with encrypted sync changed the discussion"
    );
    let room_posts = bob.history(id.into()).unwrap();
    assert_eq!(
        room_posts
            .iter()
            .find(|p| p.id == root.id)
            .unwrap()
            .thread_replies,
        2
    );
}
