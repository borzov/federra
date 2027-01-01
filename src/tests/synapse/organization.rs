use super::*;
use Manage::*;
use Moderation::*;

pub(super) fn check(a: &Session, b: &Session, c: &Session, room: &str) {
    fn until(mut condition: impl FnMut() -> bool) {
        for _ in 0..200 {
            if condition() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(condition(), "Matrix sync did not apply management change");
    }
    let id = room.to_string();
    let plain = a.runtime.block_on(async {
        a.client
            .create_room(ruma::api::client::room::create_room::v3::Request::new())
            .await
            .unwrap()
            .room_id()
            .to_string()
    });
    until(|| a.group_permissions(&plain).is_ok_and(|p| p.name));
    let options = a.room_options(plain.clone(), None).unwrap();
    assert!(options.can_encrypt && !options.encrypted);
    assert!(room_confirmation(&options, &RoomChange::EnableEncryption, "").is_some());
    assert!(
        a.room_options(plain.clone(), Some(RoomChange::EnableEncryption))
            .unwrap()
            .encrypted
    );
    assert!(a.room_options(plain, None).unwrap().encrypted);
    let run = |s: &Session, action: Manage, text: &str| {
        s.manage(action.clone(), text.into())
            .unwrap_or_else(|e| panic!("{action:?}: {e}"))
    };
    let chat = |s: &Session| {
        s.cached_chats()
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap()
    };
    let op = |user: &str, operation| Moderate {
        id: id.clone(),
        user: format!("@{user}:localhost"),
        operation,
    };
    let has = |s: &Session, user: &str, operation| {
        s.manage(
            Member {
                id: id.clone(),
                user: format!("@{user}:localhost"),
            },
            String::new(),
        )
        .is_ok_and(|p| p.rows.iter().any(|r| r.action == op(user, operation)))
    };
    run(
        a,
        Tag {
            id: id.clone(),
            name: String::new(),
            add: true,
        },
        "Работа",
    );
    run(
        a,
        Archive {
            id: id.clone(),
            enabled: true,
        },
        "",
    );
    until(|| chat(a).archived && chat(a).folders == ["Работа"]);
    assert!(!chat(b).archived && chat(b).folders.is_empty());
    run(
        a,
        Archive {
            id: id.clone(),
            enabled: false,
        },
        "",
    );
    run(
        a,
        Tag {
            id: id.clone(),
            name: "Работа".into(),
            add: false,
        },
        "",
    );
    until(|| !chat(a).archived && chat(a).folders.is_empty());
    run(
        a,
        Directory {
            query: String::new(),
            next: None,
        },
        "",
    );
    run(c, RenameProfile, "Charlie");
    assert!(
        run(c, Profile, "")
            .rows
            .iter()
            .any(|r| r.label == "Charlie")
    );
    let created = run(a, CreateSpace { public: false }, "Команда");
    let created_id = created.space.unwrap().id;
    let space = || {
        a.cached_chats()
            .unwrap()
            .into_iter()
            .find(|r| r.space && r.title == "Команда")
    };
    until(|| space().is_some());
    let space = space().unwrap().id;
    assert_eq!(space, created_id);
    let read = || Manage::SpaceCard { id: space.clone() };
    until(|| {
        a.manage(read(), String::new()).is_ok_and(|p| {
            p.space
                .is_some_and(|s| !s.syncing && s.access == "invite" && s.can_edit && s.last_admin)
        })
    });
    assert!(
        a.manage(Leave { id: space.clone() }, String::new())
            .is_err()
    );
    assert!(
        b.manage(
            SpaceJoin {
                id: space.clone(),
                via: vec!["localhost".into()],
                knock: false
            },
            String::new()
        )
        .is_err()
    );
    assert!(
        a.manage(
            Link {
                id: space.clone(),
                child: space.clone(),
                add: true
            },
            String::new()
        )
        .is_err()
    );
    let link = |add| Link {
        id: space.clone(),
        child: id.clone(),
        add,
    };
    run(a, link(true), "");
    let children = || {
        run(
            a,
            Children {
                id: space.clone(),
                next: None,
            },
            "",
        )
    };
    assert!(children().rows.iter().any(|r| r.action == link(false)));
    until(|| a.local_space_rooms(&space).unwrap().contains(&id));
    assert!(b.local_space_rooms(&space).is_err());
    let access = |allowed| {
        a.room_options(
            id.clone(),
            Some(RoomChange::Space {
                id: space.clone(),
                allowed,
            }),
        )
        .unwrap()
    };
    assert_eq!(access(true).allowed_spaces, std::slice::from_ref(&space));
    assert_eq!(access(false).access, "invite");
    run(a, link(false), "");
    assert!(!children().rows.iter().any(|r| r.action == link(false)));
    until(|| !a.local_space_rooms(&space).unwrap().contains(&id));
    let edit = || EditSpace {
        id: space.clone(),
        name: "Команда 2".into(),
        topic: "Новости".into(),
    };
    let edited = run(a, edit(), "");
    assert_eq!(edited.title, "Команда 2");
    assert_eq!(edited.space.unwrap().topic, "Новости");
    until(|| {
        a.joined(&space).is_ok_and(|room| {
            room.name().as_deref() == Some("Команда 2")
                && room.topic().as_deref() == Some("Новости")
        })
    });
    let invited = || {
        c.room(&space)
            .is_ok_and(|r| r.state() == matrix_sdk::RoomState::Invited)
    };
    let invite = || {
        run(a, Invite { id: space.clone() }, "@charlie:localhost");
        until(invited);
    };
    invite();
    let preview_invite = |session: &Session| {
        run(
            session,
            PreviewSpace {
                address: space.clone(),
                via: vec![],
            },
            "",
        )
    };
    let invitation = preview_invite(c).space.unwrap();
    assert_eq!(invitation.membership, "invite");
    assert_eq!(invitation.inviter, c.space_inviter(&space));
    assert!(invitation.inviter.unwrap().contains("@alice:localhost"));
    let revoke = |user: &str| RevokeInvite {
        id: space.clone(),
        user: user.into(),
    };
    until(|| {
        run(a, Members { id: space.clone() }, "")
            .rows
            .iter()
            .any(|row| {
                matches!(&row.action, Member { user, .. } if user == "@charlie:localhost")
                    && row.member.as_ref().is_some_and(|badge| badge.invited)
            })
    });
    assert!(
        run(
            a,
            Member {
                id: space.clone(),
                user: "@charlie:localhost".into()
            },
            ""
        )
        .rows
        .iter()
        .any(|row| row.action == revoke("@charlie:localhost"))
    );
    run(a, revoke("@charlie:localhost"), "");
    until(|| !invited());
    invite();
    let decline = || DismissSpace {
        id: space.clone(),
        knock: false,
    };
    run(c, decline(), "");
    until(|| !invited());
    run(a, Invite { id: space.clone() }, "@bob:localhost");
    until(|| b.space_inviter(&space).is_some());
    let transfer = |user: &str| TransferSpace {
        id: space.clone(),
        user: user.into(),
    };
    assert!(a.manage(transfer("@bob:localhost"), String::new()).is_err());
    let accept = preview_invite(b)
        .rows
        .into_iter()
        .find(|r| matches!(r.action, SpaceJoin { knock: false, .. }))
        .unwrap();
    run(b, accept.action, "");
    until(|| b.joined(&space).is_ok_and(|r| r.is_space()));
    assert!(b.manage(decline(), String::new()).is_err());
    assert!(a.manage(revoke("@bob:localhost"), String::new()).is_err());
    assert!(b.joined(&space).is_ok());
    assert!(
        b.manage(
            EditSpace {
                id: space.clone(),
                name: "Нет".into(),
                topic: String::new()
            },
            String::new()
        )
        .is_err()
    );
    until(|| {
        let card = run(b, read(), "").space.unwrap();
        assert_eq!(card.id, space);
        assert!(!card.can_edit);
        !card.syncing
    });
    assert!(
        a.manage(transfer("@alice:localhost"), String::new())
            .is_err()
    );
    run(b, Leave { id: space.clone() }, "");
    let open = run(
        a,
        NewSpace {
            parent: None,
            public: true,
            topic: "Hiking".into(),
            alias: "federra-club".into(),
        },
        "Club",
    );
    let club = open.space.unwrap().id;
    assert!(matches!(
        a.manage(
            NewSpace {
                parent: None,
                public: true,
                topic: String::new(),
                alias: "federra-club".into(),
            },
            "Duplicate".into()
        ),
        Err(ChatError::SpaceAliasTaken)
    ));
    until(|| {
        a.joined(&club)
            .is_ok_and(|r| r.is_space() && r.topic().as_deref() == Some("Hiking"))
    });
    let home = run(a, Manage::SpaceCard { id: club.clone() }, "");
    let card = home.space.unwrap();
    assert!(card.is_empty);
    let count = || {
        a.cached_chats().unwrap();
        a.space_info(&club).unwrap().member_count
    };
    until(|| count() == 1);
    let info = a.space_info(&club).unwrap();
    assert_eq!(info.access, card.access);
    assert!(!info.has_avatar);
    assert!(b.space_info(&club).is_none());
    assert!(a.space_info(&id).is_none());
    assert!(home.rows.iter().any(|row| matches!(
        &row.action, NewChat { parent, access } if parent == &club && access == "restricted"
    )));
    assert_eq!(card.access, "public");
    assert_eq!(card.listed, Some(false));
    let listed = || {
        run(
            b,
            SearchSpaces {
                server: "localhost".into(),
                query: "Club".into(),
                next: None,
            },
            "",
        )
        .rows
        .iter()
        .any(|r| {
            matches!(
                &r.action,
                SpaceItem { id, is_space: true, title, member_count: 1, .. }
                    if id == &club && title == "Club"
            )
        })
    };
    let publish = |listed| PublishSpace {
        id: club.clone(),
        listed,
    };
    assert!(!listed());
    assert!(b.manage(publish(true), String::new()).is_err());
    assert_eq!(run(a, publish(true), "").space.unwrap().listed, Some(true));
    until(listed);
    assert_eq!(
        run(a, publish(false), "").space.unwrap().listed,
        Some(false)
    );
    until(|| !listed());
    let preview = run(
        b,
        PreviewSpace {
            address: card.link,
            via: vec![],
        },
        "",
    );
    let target = preview.space.unwrap();
    assert_eq!(target.id, club);
    assert!(target.is_space && !target.can_edit);
    let join = preview
        .rows
        .into_iter()
        .find(|row| matches!(row.action, SpaceJoin { knock: false, .. }))
        .unwrap();
    assert_eq!(run(b, join.action, "").space.unwrap().id, club);
    until(|| b.joined(&club).is_ok_and(|r| r.is_space()));
    let joined = run(
        b,
        SpaceJoin {
            id: club.clone(),
            via: vec!["localhost".into()],
            knock: true,
        },
        "",
    );
    assert_eq!(joined.space.unwrap().id, club);
    until(|| count() == 2);
    assert!(
        b.manage(
            NewChat {
                parent: club.clone(),
                access: "invite".into()
            },
            "No".into()
        )
        .is_err()
    );
    let created = run(
        a,
        NewChat {
            parent: club.clone(),
            access: "public".into(),
        },
        "Lobby",
    );
    let Open { id: lobby } = created.rows[0].action.clone() else {
        panic!("Expected the newly created chat")
    };
    until(|| a.local_space_rooms(&club).unwrap().contains(&lobby));
    assert!(
        !run(a, Manage::SpaceCard { id: club.clone() }, "")
            .space
            .unwrap()
            .is_empty
    );
    let visible = run(
        b,
        Children {
            id: club.clone(),
            next: None,
        },
        "",
    );
    assert!(visible.rows.iter().any(|row| matches!(
        &row.action,
        SpaceItem { id, is_space: false, via, title, member_count: 1, .. }
            if id == &lobby && title == "Lobby" && !via.is_empty()
    )));
    run(
        b,
        SpaceJoin {
            id: lobby.clone(),
            via: vec!["localhost".into()],
            knock: false,
        },
        "",
    );
    until(|| b.joined(&lobby).is_ok());
    let restricted = run(
        a,
        NewChat {
            parent: club.clone(),
            access: "restricted".into(),
        },
        "Members",
    );
    let Open { id: members } = restricted.rows[0].action.clone() else {
        panic!("Expected a chat for members")
    };
    until(|| {
        a.room_options(members.clone(), None).is_ok_and(|p| {
            p.access == "restricted"
                && p.encrypted
                && p.allowed_spaces == std::slice::from_ref(&club)
        })
    });
    run(
        b,
        SpaceJoin {
            id: members.clone(),
            via: vec!["localhost".into()],
            knock: false,
        },
        "",
    );
    until(|| b.joined(&members).is_ok());
    run(b, Leave { id: club.clone() }, "");
    until(|| b.joined(&club).is_err());
    until(|| count() == 1);
    assert!(b.joined(&lobby).is_ok());
    let child = run(
        a,
        NewSpace {
            parent: Some(club.clone()),
            public: true,
            topic: String::new(),
            alias: String::new(),
        },
        "Nested",
    )
    .space
    .unwrap()
    .id;
    until(|| {
        a.joined(&child).is_ok_and(|r| r.is_space())
            && run(
                a,
                Children {
                    id: club.clone(),
                    next: None,
                },
                "",
            )
            .rows
            .iter()
            .any(|row| matches!(&row.action,SpaceItem{id,is_space:true,..} if id==&child))
    });
    assert!(matches!(
        a.manage(
            PublishSpace {
                id: child.clone(),
                listed: true
            },
            String::new()
        ),
        Err(ChatError::SpaceDirectoryDenied)
    ));
    let unchanged = run(a, Manage::SpaceCard { id: child.clone() }, "")
        .space
        .unwrap();
    assert_eq!(unchanged.access, "public");
    assert_eq!(unchanged.listed, Some(false));
    a.room_options(
        child.clone(),
        Some(RoomChange::Access {
            rule: "knock".into(),
        }),
    )
    .unwrap();
    until(|| {
        a.joined(&child)
            .is_ok_and(|r| r.join_rule().is_some_and(|rule| rule.as_str() == "knock"))
    });
    let request = run(
        b,
        PreviewSpace {
            address: unchanged.link,
            via: vec![],
        },
        "",
    )
    .rows
    .into_iter()
    .find(|row| matches!(row.action, SpaceJoin { knock: true, .. }))
    .expect("Request access from the preview");
    let sent = run(b, request.action, "");
    assert!(matches!(sent.rows[1].action, PreviewSpace { .. }));
    assert!(b.joined(&child).is_err());
    until(|| {
        b.room(&child)
            .is_ok_and(|r| r.state() == matrix_sdk::RoomState::Knocked)
    });
    run(
        b,
        DismissSpace {
            id: child.clone(),
            knock: true,
        },
        "",
    );
    until(|| {
        !b.room(&child)
            .is_ok_and(|r| r.state() == matrix_sdk::RoomState::Knocked)
    });
    assert!(
        a.manage(
            Link {
                id: child,
                child: club,
                add: true
            },
            String::new()
        )
        .is_err()
    );
    assert!(
        b.manage(AddWidget { id: id.clone() }, "https://example.org".into())
            .is_err()
    );
    assert!(
        b.manage(Rename { id: id.clone() }, "Нельзя".into())
            .is_err()
    );
    run(
        a,
        AddWidget { id: id.clone() },
        "https://example.org/calendar",
    );
    let widgets = || run(a, Integrations { id: id.clone() }, "").rows;
    until(|| {
        widgets()
            .iter()
            .any(|r| matches!(r.action, External { .. }))
    });
    run(
        a,
        widgets()
            .into_iter()
            .find(|r| matches!(r.action, RemoveWidget { .. }))
            .unwrap()
            .action,
        "",
    );
    until(|| {
        !widgets()
            .iter()
            .any(|r| matches!(r.action, External { .. }))
    });
    let room_page = run(a, Manage::Room { id: id.clone() }, "");
    assert!(
        !room_page
            .rows
            .iter()
            .any(|r| matches!(r.action, Invite { .. }))
    );
    let members = run(a, Members { id: id.clone() }, "");
    let invite = members.rows.last().unwrap();
    assert_eq!(invite.action, Invite { id: id.clone() });
    assert!(invite.prompt.is_some() && invite.confirmation.is_some());
    run(a, invite.action.clone(), "@charlie:localhost");
    until(|| {
        c.cached_chats()
            .unwrap()
            .iter()
            .any(|r| r.id == id && r.invited)
    });
    c.respond_to_invite(id.clone(), true).unwrap();
    until(|| has(a, "charlie", Kick));
    assert!(b.manage(op("charlie", Ban), String::new()).is_err());
    let incoming = b
        .history(id.clone())
        .unwrap()
        .into_iter()
        .find(|p| !p.mine && p.system.is_none())
        .unwrap();
    let redact = Redact {
        id: id.clone(),
        event: incoming.id.clone(),
    };
    assert!(b.manage(redact.clone(), String::new()).is_err());
    let controls = || {
        run(
            b,
            Message {
                id: id.clone(),
                event: incoming.id.clone(),
                user: incoming.sender.clone(),
            },
            "",
        )
        .rows
    };
    assert!(!controls().iter().any(|r| r.action == redact));
    let report = ReportMessage {
        id: id.clone(),
        event: incoming.id.clone(),
    };
    assert!(b.manage(report.clone(), String::new()).is_err());
    run(b, report, "test");
    // Changing the ignore list invalidates the SDK timeline. Keep Bob's pin target cached.
    let bob = b.client.user_id().unwrap().to_string();
    let known = || {
        c.chat_contacts()
            .unwrap()
            .iter()
            .any(|contact| contact.id == bob)
    };
    until(known);
    for blocked in [true, false] {
        run(
            c,
            Block {
                user: bob.clone(),
                blocked,
            },
            "",
        );
        until(|| known() != blocked);
    }
    run(a, op("bob", Moderator), "");
    until(|| has(b, "charlie", Ban));
    assert!(controls().iter().any(|r| r.action == redact));
    let pin = |enabled| b.set_pinned(id.clone(), incoming.id.clone(), enabled);
    pin(true).unwrap();
    until(|| {
        b.history(id.clone())
            .unwrap()
            .iter()
            .any(|post| post.id == incoming.id && post.pinned)
    });
    pin(false).unwrap();
    assert!(!has(b, "alice", Kick));
    assert!(
        b.manage(op("charlie", Administrator), String::new())
            .is_err()
    );
    run(b, op("charlie", Ban), "");
    until(|| has(b, "charlie", Unban));
    run(b, op("charlie", Unban), "");
    until(|| has(a, "bob", Participant));
    run(a, op("bob", Participant), "");
    until(|| has(a, "bob", Moderator));
    until(|| !controls().iter().any(|r| r.action == redact));
    assert!(matches!(pin(true), Err(ChatError::Pin)));
    assert!(matches!(
        b.room_options(
            id.clone(),
            Some(RoomChange::Access {
                rule: "public".into()
            })
        ),
        Err(ChatError::Membership)
    ));
    assert_eq!(a.room_options(id.clone(), None).unwrap().access, "invite");
    assert!(matches!(
        b.manage(redact, String::new()),
        Err(ChatError::Membership)
    ));
}
