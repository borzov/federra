//! The demo replaces Matrix replies only. Navigation uses the same events and stack as the app.
use super::sample::{photo, room};
use super::*;

pub(crate) const SCENES: &[&str] = &[
    "search",
    "north",
    "nothing",
    "old",
    "link",
    "back-search",
    "photo",
    "joined",
    "walk",
    "chat-walk",
    "back-photo",
    "bike",
    "requested",
    "invites",
    "invite",
    "accepted",
    "home",
    "add",
    "existing",
    "back-add",
    "sub",
    "chooseSub",
    "newsub",
    "manage",
    "edit",
    "publish",
    "share",
    "links",
    "unlink",
    "contacts",
    "members",
    "member-invite",
    "person",
    "transfer",
    "cancel-transfer",
    "ownerLeave",
    "leave",
    "cancel-leave",
    "offline",
    "limited",
    "sync",
    "linkFail",
    "groupPublish",
    "rejected",
];

const WALK: &str = "Встречаемся на рассвете у озера";
const CLUB: &str = "https://matrix.to/#/#mountains:example.org?via=example.org";
const RESULTS: [(&str, &str, &str, u64); 4] = [
    ("club", "Горный клуб", "public", 128),
    ("reading", "Книжный клуб", "public", 54),
    ("photo", "Школа фотографии", "public", 243),
    ("bike", "Велогород", "knock", 85),
];

fn item(id: &str, title: &str, rule: &str, n: u64) -> Choice {
    choice(
        title,
        SpaceItem {
            id: id.into(),
            title: title.into(),
            is_space: n > 0,
            member_count: n,
            membership: "leave".into(),
            access: rule.into(),
            via: vec!["example.org".into()],
        },
    )
}

pub(super) fn results(server: &str, query: &str) -> Vec<Choice> {
    if server == "old.example" {
        return vec![choice(tr::space_filtered(), SpaceFiltered)];
    }
    if server == "north.example" {
        let mut result = item("travel", "Путешествия", "public", 412);
        if let SpaceItem { via, .. } = &mut result.action {
            *via = vec![server.into()];
        }
        return vec![result];
    }
    if query == "Горный клуб" {
        return vec![item("club", &"Горный клуб · ".repeat(30), "public", 128)];
    }
    RESULTS
        .iter()
        .filter(|(_, t, _, _)| t.to_lowercase().contains(&query.to_lowercase()))
        .map(|&(id, title, rule, n)| item(id, title, rule, n))
        .collect()
}

fn confirmed(label: &str, op: Manage, text: &str) -> Choice {
    let mut row = choice(label, op);
    row.confirmation = Some(text.into());
    row
}
fn preview(id: &str, joined: bool) -> Management {
    let (title, topic, rule, n, items) = match id {
        "photo" => (
            "Школа фотографии",
            "Фотопрогулки, разборы снимков и плёночные камеры.",
            "public",
            243,
            vec![
                item("walk", "Фотопрогулки", "restricted", 0),
                item("lab", "Тёмная комната", "public", 0),
                item("team", "Кураторы", "invite", 0),
            ],
        ),
        "bike" => (
            "Велогород",
            "Городские заезды по вечерам. Заявки проверяет организатор.",
            "knock",
            85,
            vec![],
        ),
        "camp" => (
            "Летний лагерь",
            "Координация поездки и дежурства.",
            "invite",
            17,
            vec![item("kitchen", "Походная кухня", "restricted", 0)],
        ),
        "studio" => (
            "Дизайн-студия",
            "Референсы и обсуждение макетов.",
            "invite",
            9,
            vec![item("ideas", "Идеи", "restricted", 0)],
        ),
        _ => unreachable!(),
    };
    let mut p = page(title, vec![]);
    let via = vec!["example.org".to_owned()];
    p.space = Some(SpaceCard {
        id: id.into(),
        topic: topic.into(),
        access: rule.into(),
        is_space: true,
        member_count: n + u64::from(joined && id != "studio"),
        via: via.clone(),
        membership: if joined {
            "join"
        } else if id == "camp" {
            "invite"
        } else {
            "leave"
        }
        .into(),
        inviter: (id == "camp").then(|| "Ирина Ланская".into()),
        link: format!("https://matrix.to/#/!{id}:example.org?via=example.org"),
        ..Default::default()
    });
    if joined {
        p.rows
            .push(choice(tr::members_title(), Members { id: id.into() }));
        p.rows.push(confirmed(
            tr::spaces_leave(),
            Leave { id: id.into() },
            tr::space_leave(),
        ));
    } else {
        p.rows.push(choice(
            tr::spaces_join(),
            SpaceJoin {
                id: id.into(),
                via,
                knock: rule == "knock",
            },
        ));
    }
    p.rows.extend(items);
    p
}

impl Messenger {
    pub(crate) fn space_stage_prepare(
        &mut self,
        scene: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match scene {
            "search" | "invites" | "home" | "leave" | "offline" | "limited" | "sync"
            | "linkFail" | "groupPublish" => {
                let base = match scene {
                    "search" | "invites" => "list",
                    "sync" | "linkFail" | "groupPublish" => "empty",
                    _ => "home",
                };
                self.error = None;
                self.space_sample(base, w, cx);
                self.manager.workspace.stage_two = true;
                if scene == "search" {
                    self.rooms.clear();
                    self.settings_name = Some("Лев Зорин".into());
                    for (id, pic) in [("profile", "32"), ("photo", "lake"), ("travel", "trail")] {
                        self.manager.workspace.sample.insert(
                            id.into(),
                            (
                                SpaceInfo {
                                    member_count: 0,
                                    has_avatar: true,
                                    access: "public".into(),
                                },
                                Some(photo(pic)),
                            ),
                        );
                    }
                } else if scene == "home" {
                    let (_, p) = self.manager.pages.last_mut().unwrap();
                    let c = p.space.as_mut().unwrap();
                    c.link = CLUB.into();
                    c.role = "Владелец".into();
                    c.last_admin = true;
                    let id = "club".to_owned();
                    p.rows.push(choice(tr::name(), Rename { id: id.clone() }));
                    p.rows
                        .push(choice(tr::description(), SpaceTopic { id: id.clone() }));
                    for (key, name) in [
                        ("news", "Объявления"),
                        ("lobby", "Общий чат"),
                        ("gear", "Снаряжение"),
                        ("hikes", "Походы выходного дня"),
                    ] {
                        p.rows.push(confirmed(
                            name,
                            Link {
                                id: id.clone(),
                                child: key.into(),
                                add: false,
                            },
                            tr::spaces_remove_hint(),
                        ));
                    }
                    for (key, pic) in [
                        ("@anna:example.org", "44"),
                        ("@ira:example.org", "65"),
                        ("@mila:example.org", "68"),
                        ("@lev:example.org", "32"),
                        ("@lisa:example.org", "28"),
                    ] {
                        self.manager.workspace.sample.insert(
                            key.into(),
                            (
                                SpaceInfo {
                                    member_count: 0,
                                    has_avatar: true,
                                    access: String::new(),
                                },
                                Some(photo(pic)),
                            ),
                        );
                    }
                } else if scene == "leave" {
                    self.manager.workspace.cover = None;
                    *self.manager.pages.last_mut().unwrap() = (
                        Manage::SpaceCard {
                            id: "studio".into(),
                        },
                        preview("studio", true),
                    );
                } else if scene == "sync" {
                    let p = &mut self.manager.pages.last_mut().unwrap().1;
                    p.space.as_mut().unwrap().syncing = true;
                    p.rows = vec![
                        choice(tr::space_sync(), Info),
                        choice(
                            tr::refresh(),
                            Manage::SpaceCard {
                                id: "travel".into(),
                            },
                        ),
                    ];
                } else if matches!(scene, "offline" | "limited") {
                    let err = if scene == "offline" {
                        ChatError::Network
                    } else {
                        ChatError::SpaceRateLimited { seconds: 3 }
                    };
                    self.management_failed(&Manage::SpaceCard { id: "club".into() }, err, w, cx);
                }
            }
            "long" | "north" | "nothing" | "old" | "link" | "back-search" => {
                let d = self.manager.workspace.directory.as_ref().unwrap();
                let server = if scene == "north" {
                    "north.example"
                } else if scene == "old" {
                    "old.example"
                } else {
                    "example.org"
                };
                let q = match scene {
                    "long" => "Горный клуб",
                    "nothing" => "Полярные станции",
                    "link" => CLUB,
                    _ => "",
                };
                d.server.update(cx, |f, cx| f.set_value(server, w, cx));
                d.query.update(cx, |f, cx| f.set_value(q, w, cx));
                self.update_directory(w, cx);
            }
            _ => {}
        }
        cx.notify();
    }
    pub(in crate::management) fn stage_response(
        &mut self,
        op: &Manage,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut p = match op {
            PublishSpace { .. } => {
                self.management_failed(op, ChatError::SpaceDirectoryDenied, w, cx);
                return;
            }
            SpaceItem { id, .. } if id == "walk" => {
                let mut p = page(
                    "Фотопрогулки",
                    vec![choice(
                        tr::spaces_join_chat(),
                        SpaceJoin {
                            id: id.clone(),
                            knock: false,
                            via: vec!["example.org".into()],
                        },
                    )],
                );
                p.space = Some(SpaceCard {
                    id: id.clone(),
                    is_space: false,
                    access: "restricted".into(),
                    membership: "leave".into(),
                    ..Default::default()
                });
                p
            }
            SpaceJoin { id, .. } if id == "walk" => {
                let chat = room(id, "Фотопрогулки", false, Some(WALK));
                self.rooms.push(chat.clone());
                self.current = Some(chat);
                page(
                    "Фотопрогулки",
                    vec![choice(tr::open_chat(), Open { id: id.clone() })],
                )
            }
            SpaceItem { id, .. } | PreviewSpace { address: id, .. } => preview(id, false),
            SpaceJoin {
                id, knock: false, ..
            } => {
                let p = preview(id, true);
                self.rooms.retain(|r| &r.id != id);
                let mut chat = room(id, &p.title, true, None);
                chat.invited = false;
                if let Some((info, _)) = self.manager.workspace.sample.get_mut(id) {
                    info.member_count = p.space.as_ref().unwrap().member_count;
                }
                self.rooms.insert(0, chat);
                p
            }
            SpaceJoin { knock: true, .. } => page(tr::spaces_requested(), vec![]),
            Candidates { id } | Subspaces { id } => {
                let sub = matches!(op, Subspaces { .. });
                let options = if sub {
                    vec![("studio", "Дизайн-студия"), ("reading", "Книжный клуб")]
                } else {
                    let mut choices = Vec::new();
                    for (child, name, access) in [
                        ("ideas", "Идеи", "restricted"),
                        ("books", "Что читаем", "public"),
                        ("spare", "Поездка в Карелию", "invite"),
                        ("meetup", "Городские встречи", "public"),
                    ] {
                        if !self.rooms.iter().any(|r| r.id == child) {
                            self.rooms.push(room(child, name, false, None));
                        }
                        self.manager.workspace.sample.insert(
                            child.into(),
                            (
                                SpaceInfo {
                                    member_count: 0,
                                    access: access.into(),
                                    has_avatar: false,
                                },
                                None,
                            ),
                        );
                        choices.push((child, name));
                    }
                    choices
                };
                let mut rows = vec![choice(tr::space_keep_access(), Info)];
                if sub {
                    rows.push(choice(
                        tr::spaces_new_sub(),
                        NewSpace {
                            parent: Some(id.clone()),
                            public: false,
                            alias: String::new(),
                            topic: String::new(),
                        },
                    ));
                }
                rows.extend(options.into_iter().map(|(child, name)| {
                    confirmed(
                        name,
                        Link {
                            id: id.clone(),
                            child: child.into(),
                            add: true,
                        },
                        tr::space_keep_access(),
                    )
                }));
                page(
                    if sub {
                        tr::spaces_pick()
                    } else {
                        tr::space_existing()
                    },
                    rows,
                )
            }
            Members { id } => {
                let mut rows = vec![];
                for (who, name, role) in [
                    ("anna", "Анна Белова", "Владелец"),
                    ("ira", "Ирина Ланская", "Редактор"),
                    ("mila", "Мила Левина", "Участник"),
                ] {
                    let mut r = choice(
                        name,
                        Member {
                            id: id.clone(),
                            user: format!("@{who}:example.org"),
                        },
                    );
                    r.member = Some(element_native::MemberBadge {
                        name: name.into(),
                        role: role.into(),
                        rank: 0,
                        state: None,
                        invited: false,
                    });
                    rows.push(r);
                }
                let mut invite = choice(tr::invite(), Invite { id: id.clone() });
                invite.prompt = Some(tr::user_server().into());
                invite.confirmation = Some(tr::send_invitation().into());
                rows.push(invite);
                page(tr::spaces_rights(), rows)
            }
            Member { id, user } => page(
                "Ирина Ланская",
                vec![
                    choice(user, Info),
                    choice("Редактор", Info),
                    choice(
                        tr::member(),
                        Moderate {
                            id: id.clone(),
                            user: user.clone(),
                            operation: element_native::Moderation::Participant,
                        },
                    ),
                    confirmed(
                        tr::space_transfer(),
                        TransferSpace {
                            id: id.clone(),
                            user: user.clone(),
                        },
                        &tr::space_transfer_warning(user),
                    ),
                ],
            ),
            NewChat { parent, .. } => page(
                "Встречи",
                vec![choice(
                    tr::space_link_failed(),
                    RetryLink {
                        id: parent.clone(),
                        child: "meetings".into(),
                        retry_at: 0,
                    },
                )],
            ),
            _ => return,
        };
        if let Some(c) = &p.space
            && c.is_space
        {
            self.manager.workspace.cover = self
                .manager
                .workspace
                .sample
                .get(&c.id)
                .and_then(|(_, i)| i.clone())
                .map(|pic| (c.id.clone(), pic));
        }
        if !self.commit_space_page(op, &mut p, w, cx) {
            if self.manager.pending.take().is_none() {
                self.manager.push();
            }
            self.manager.pages.push((op.clone(), p));
            self.drawer_focus.focus(w, cx);
        } else if matches!(op, SpaceJoin {id,..} if id == "walk") {
            let mut history = crate::scroll::page(0..1, false);
            let post = &mut history.posts[0];
            post.body = WALK.into();
            post.sender = "@ira:example.org".into();
            post.timestamp = jiff::ZonedDateTime::now()
                .with()
                .time(jiff::civil::time(10, 42, 0, 0))
                .build()
                .unwrap()
                .timestamp()
                .as_millisecond() as u64;
            history
                .people
                .names
                .insert(post.sender.clone(), "Ирина Ланская".into());
            self.show(history);
        }
        cx.notify();
    }
}
impl Messenger {
    pub(crate) fn stage_link_failure(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let input = self.manager.pending.as_ref().unwrap().1.clone().unwrap();
        input.update(cx, |f, cx| f.set_value("Встречи", w, cx));
        self.apply_choice(w, cx);
    }
}

pub(crate) fn transition(scene: &str, w: &mut Window, cx: &mut App) {
    use gpui_kit::test::TestWindowExt;
    w.render_frame(cx);
    let steps: &[&str] = match scene {
        "search" => &["find-space"],
        "north" | "nothing" | "old" | "link" => &["set-server"],
        "photo" => &["2"],
        "joined" | "accepted" | "chat-walk" => &["0"],
        "walk" => &["2"],
        "back-photo" => &["esc"],
        "cancel-transfer" | "cancel-leave" => &["cancel-space"],
        "bike" => &["space-back", "3"],
        "requested" => &["0"],
        "invites" => &["space-invites"],
        "invite" => &["0"],
        "add" => &["space-add"],
        "existing" => &["1"],
        "back-add" => &["esc"],
        "sub" => &["2"],
        "chooseSub" => &["1"],
        "newsub" => &["space-back", "0"],
        "ownerLeave" => &["space-back", "space-back", "admin-leave"],
        "groupPublish" => &["5"],
        "rejected" => &["0"],
        "manage" => &["space-back", "space-back", "space-back", "space-more"],
        "edit" => &["0"],
        "publish" => &["space-back", "2"],
        "share" => &["space-back", "admin-share"],
        "links" => &["space-back", "admin-links"],
        "unlink" => &["0"],
        "contacts" => &["space-back", "space-back", "1"],
        "members" => &["space-back", "3"],
        "member-invite" => &["3"],
        "person" => &["space-back", "1"],
        "transfer" => &["3"],
        "leave" => &["space-more", "1"],
        "linkFail" => &["1"],
        _ => &[],
    };
    for &step in steps {
        if step == "esc" {
            w.press("escape", cx);
        } else if let Ok(i) = step.parse::<usize>() {
            w.click(("manage", i), cx);
        } else {
            w.click(step, cx);
        }
        w.render_frame(cx);
    }

    w.refresh();
}

#[cfg(test)]
mod tests {
    use super::{Manage, Messenger, SCENES, transition};
    use gpui_kit::{TestAppContext, px, size, test::TestWindowExt};
    #[test]
    fn stage_two_navigation_uses_real_buttons_and_back() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.simulate_resize(size(px(1110.), px(795.)));
        cx.update(|w, cx| {
            for &scene in SCENES {
                view.update(cx, |v, cx| v.space_stage_prepare(scene, w, cx));
                transition(scene, w, cx);
                if scene == "linkFail" {
                    view.update(cx, |v, cx| v.stage_link_failure(w, cx));
                }
                w.render_frame(cx);
                let v = view.read(cx);
                if scene == "chat-walk" {
                    assert!(v.space_return.is_some() && w.try_find("timeline").is_some());
                    assert_eq!(v.posts[0].body, super::WALK);
                    continue;
                }
                let (route, p) = v.manager.pages.last().unwrap();
                match scene {
                    "north" => assert!(matches!(route, Manage::SearchSpaces { server, .. } if server == "north.example")),
                    "old" => assert_eq!(p.rows[0].action, Manage::SpaceFiltered),
                    "joined" | "accepted" | "back-photo" => assert_eq!(p.space.as_ref().unwrap().membership, "join"),
                    "requested" => assert_eq!(p.space.as_ref().unwrap().membership, "knock"),
                    "transfer" | "leave" | "unlink" | "edit" | "contacts" | "member-invite" => assert!(v.manager.pending.is_some(), "{scene}"),
                    "cancel-transfer" | "cancel-leave" => assert!(v.manager.pending.is_none()),
                    "newsub" => {
                        let (r, _) = v.manager.pending.as_ref().unwrap();
                        assert!(matches!(&r.action, Manage::NewSpace { parent: Some(id), .. } if id == "club"));
                    }
                    "manage" => assert!(w.try_find("admin-links").is_some()),
                    "chooseSub" => assert!(matches!(route, Manage::Subspaces { .. })),
                    "offline" | "limited" => assert!(w.try_find("space-retry").is_some()),
                    "sync" => assert!(p.space.as_ref().unwrap().syncing),
                    "linkFail" => assert!(matches!(
                        &p.rows[0].action,
                        Manage::RetryLink { id, child, .. } if id == "travel" && child == "meetings"
                    )),
                    _ => {}
                }
            }
        });
    }
}
