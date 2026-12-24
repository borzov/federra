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
    run(a, CreateSpace { public: false }, "Команда");
    let space = || {
        a.cached_chats()
            .unwrap()
            .into_iter()
            .find(|r| r.space && r.title == "Команда")
    };
    until(|| space().is_some());
    let space = space().unwrap().id;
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
    run(a, link(false), "");
    assert!(!children().rows.iter().any(|r| r.action == link(false)));
    until(|| !a.local_space_rooms(&space).unwrap().contains(&id));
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
        .find(|p| !p.mine)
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
        b.manage(redact, String::new()),
        Err(ChatError::Membership)
    ));
}
