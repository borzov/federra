//! Opening direct chats, groups and invitations.
use super::*;
use gpui_kit::base::Disableable;

#[derive(Debug, PartialEq, Eq)]
enum Target {
    Direct,
    Room,
    Link,
}

impl Target {
    fn parse(value: &str) -> Option<Self> {
        if element_native::linked_target(value).is_some() {
            return Some(Self::Link);
        }
        if value.contains(char::is_whitespace) || value.as_bytes().get(1) == Some(&b':') {
            return None;
        }
        if ruma::UserId::parse(value).is_ok() {
            return Some(Self::Direct);
        }
        // Ruma treats room IDs as opaque. Check both server-qualified IDs and v12 hashes.
        if let Ok(room) = ruma::RoomId::parse(value) {
            let hash = room.strip_sigil();
            if room.server_name().is_none()
                && !(hash.len() == 43
                    && hash
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'))
            {
                return None;
            }
        }
        ruma::RoomOrAliasId::parse(value).ok().map(|_| Self::Room)
    }
}

type MemberStatus = Result<&'static str, &'static str>;

fn members(
    values: impl IntoIterator<Item = impl AsRef<str>>,
) -> (Vec<MemberStatus>, Option<String>) {
    let mut ids = Vec::new();
    let mut rows = Vec::new();
    for value in values {
        let id = value.as_ref().trim();
        rows.push(if id.is_empty() {
            Ok("")
        } else if id.starts_with(['#', '!']) {
            Err(tr(
                "Это комната. Нужен ID пользователя.",
                "This is a room. Enter a user ID.",
            ))
        } else if id.contains(',') || Target::parse(id) != Some(Target::Direct) {
            Err(tr(
                "Укажите один ID вида @имя:сервер.",
                "Enter one ID in the form @user:server.",
            ))
        } else if ids.iter().any(|other| other == id) {
            Ok(tr("Уже в списке", "Already listed"))
        } else {
            ids.push(id.to_owned());
            Ok(tr("Готово к приглашению", "Ready to invite"))
        });
    }
    let invite = rows.iter().all(Result::is_ok).then(|| ids.join(","));
    (rows, invite)
}

impl Messenger {
    pub(super) fn new_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.panel = Panel::Start;
        self.room_review = None;
        self.creating_group = false;
        self.error = None;
        self.address.update(cx, |f, cx| f.focus(w, cx));
        cx.notify();
    }

    fn add_member(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let field =
            cx.new(|cx| InputState::new(w, cx).placeholder(tr("@имя:сервер", "@user:server")));
        Self::form_input(&field, w, cx);
        field.update(cx, |f, cx| f.focus(w, cx));
        self.group_members.push(field);
        cx.notify();
    }

    fn invitees(&self, cx: &App) -> (Vec<MemberStatus>, Option<String>) {
        members(
            self.group_members
                .iter()
                .map(|field| field.read(cx).value()),
        )
    }

    pub(super) fn start_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let card = div().flex().flex_col().gap_2();
        if let Some(chat) = &self.invitation {
            return card
                .items_center()
                .child(self.avatar(chat, 84., cx))
                .child(chat.title.clone())
                .child(
                    div()
                        .text_sm()
                        .text_color(tone(0x718196))
                        .child(chat.id.clone()),
                )
                .child(
                    Button::new("join")
                        .primary()
                        .label(tr("Принять", "Accept"))
                        .on_click(cx.listener(|v, _, w, cx| v.start(false, w, cx))),
                )
                .child(
                    Button::new("decline")
                        .label(tr("Отклонить", "Decline"))
                        .on_click(cx.listener(|v, _, w, cx| v.start(true, w, cx))),
                );
        }
        if self.creating_group {
            let (rows, invite) = self.invitees(cx);
            return card
                .px_2()
                .child(drawer::heading(tr("Название группы", "Group name")))
                .child(Input::new(&self.group_name).aria_label(tr("Название группы", "Group name")))
                .child(drawer::heading(tr("Участники", "Members")))
                .children(self.group_members.iter().zip(rows).map(|(field, status)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            Input::new(field)
                                .aria_label(tr("Matrix ID участника", "Member Matrix ID")),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(tone(if status.is_err() { 0xc43749 } else { 0x718196 }))
                                .child(status.unwrap_or_else(|error| error)),
                        )
                }))
                .child(
                    Button::new("add-member")
                        .label(tr("Добавить участника", "Add member"))
                        .on_click(cx.listener(|v, _, w, cx| v.add_member(w, cx))),
                )
                .child(div().text_sm().text_color(tone(0x718196)).child(tr(
                    "Закрытая группа со сквозным шифрованием.",
                    "Invite-only group with end-to-end encryption.",
                )))
                .child(
                    Button::new("group")
                        .primary()
                        .disabled(
                            invite.is_none() || self.group_name.read(cx).value().trim().is_empty(),
                        )
                        .label(tr("Создать группу", "Create group"))
                        .on_click(cx.listener(|v, _, w, cx| v.start(true, w, cx))),
                );
        }
        if let Some(room) = &self.room_review {
            return card
                .px_2()
                .child(drawer::heading(tr(
                    "Проверьте адрес комнаты",
                    "Check the room address",
                )))
                .child(room.clone())
                .child(tr(
                    "После вступления участники увидят ваш Matrix ID.",
                    "After joining, members will see your Matrix ID.",
                ))
                .child(
                    Button::new("join-room")
                        .primary()
                        .label(tr("Вступить в комнату", "Join room"))
                        .on_click(cx.listener(|v, _, w, cx| v.submit(false, true, w, cx))),
                )
                .child(
                    Button::new("edit-room")
                        .label(tr("Изменить адрес", "Edit address"))
                        .on_click(cx.listener(|v, _, w, cx| v.escape(w, cx))),
                );
        }
        let value = self.address.read(cx).value();
        let target = Target::parse(value.trim());
        let (label, hint) = match target {
            Some(Target::Direct) => (
                tr("Открыть диалог", "Open conversation"),
                tr("Сообщение не отправится.", "No message will be sent."),
            ),
            Some(Target::Room) => (
                tr("Проверить комнату", "Review room"),
                tr(
                    "Вступление нужно будет подтвердить.",
                    "You will be asked to confirm joining.",
                ),
            ),
            Some(Target::Link) => (
                tr("Открыть ссылку", "Open link"),
                tr(
                    "Только для комнат, в которых вы состоите.",
                    "Only for rooms you have joined.",
                ),
            ),
            None => (
                tr("Продолжить", "Continue"),
                tr(
                    "Введите @имя:сервер, адрес комнаты или ссылку Matrix.",
                    "Enter @user:server, a room address or a Matrix link.",
                ),
            ),
        };
        let recent = self
            .rooms
            .iter()
            .filter(|c| c.direct && !c.archived && !c.invited && !c.space)
            .take(12);
        card.child(
            drawer::row(
                "new-group",
                include_bytes!("icons/users.svg"),
                tr("Создать группу", "Create group"),
                false,
            )
            .on_click(cx.listener(|v, _, w, cx| {
                v.creating_group = true;
                if v.group_members.is_empty() {
                    v.add_member(w, cx);
                }
                v.error = None;
                v.group_name.update(cx, |f, cx| f.focus(w, cx));
                cx.notify();
            })),
        )
        .child(
            drawer::row(
                "directory",
                include_bytes!("icons/globe.svg"),
                tr("Найти комнату", "Find a room"),
                false,
            )
            .on_click(cx.listener(|v, _, w, cx| {
                v.manage(
                    element_native::Manage::Directory {
                        query: String::new(),
                        next: None,
                    },
                    String::new(),
                    w,
                    cx,
                )
            })),
        )
        .child(drawer::heading(tr(
            "Пользователь или комната",
            "User or room",
        )))
        .child(
            div()
                .px_2()
                .flex()
                .flex_col()
                .gap_3()
                .child(Input::new(&self.address).aria_label(tr(
                    "Matrix ID или адрес комнаты",
                    "Matrix ID or room address",
                )))
                .child(
                    div()
                        .text_sm()
                        .text_color(tone(if target.is_none() && !value.is_empty() {
                            0xc43749
                        } else {
                            0x718196
                        }))
                        .child(hint),
                )
                .child(
                    Button::new("direct")
                        .primary()
                        .disabled(target.is_none())
                        .label(label)
                        .on_click(cx.listener(|v, _, w, cx| v.start(false, w, cx))),
                ),
        )
        .when(recent.clone().next().is_some(), |d| {
            d.child(drawer::heading(tr(
                "Недавние диалоги",
                "Recent conversations",
            )))
        })
        .children(recent.map(|chat| {
            let room = chat.clone();
            div()
                .id(format!("recent-{}", chat.id))
                .tab_index(0)
                .role(Role::Button)
                .aria_label(chat.title.clone())
                .flex()
                .items_center()
                .cursor_pointer()
                .gap_3()
                .rounded_lg()
                .px_3()
                .py_2()
                .hover(|d| d.bg(tone(0xeff4f9)))
                .focus_visible(|d| d.bg(tone(0xe6f2ff)))
                .child(self.avatar(chat, 40., cx))
                .child(div().flex_1().truncate().child(chat.title.clone()))
                .on_click(cx.listener(move |v, _, w, cx| {
                    if !v.busy {
                        v.panel = Panel::Chats;
                        v.open(room.clone(), w, cx);
                    }
                }))
        }))
    }

    pub(super) fn start(&mut self, secondary: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.submit(secondary, false, w, cx);
    }

    fn submit(&mut self, secondary: bool, confirmed: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if confirmed && (self.invitation.is_some() || self.creating_group) {
            return;
        }
        let invite = self.invitation.clone();
        let mut address = self.address.read(cx).value().trim().to_owned();
        let mut group = None;
        if invite.is_none() {
            if self.creating_group {
                let name = self.group_name.read(cx).value();
                let Some(ids) = self.invitees(cx).1 else {
                    return;
                };
                if name.trim().is_empty() {
                    return;
                }
                group = Some(name.to_string());
                address = ids;
            } else {
                let Some(target) = Target::parse(&address) else {
                    return;
                };
                if target == Target::Room && !confirmed {
                    self.room_review = Some(address);
                    self.error = None;
                    self.drawer_focus.focus(w, cx);
                    cx.notify();
                    return;
                }
                if confirmed && self.room_review.as_ref() != Some(&address) {
                    return;
                }
            }
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let event = if invite.is_none() && group.is_none() {
            element_native::linked_target(address.trim()).and_then(|(_, event)| event)
        } else {
            None
        };
        self.run(
            w,
            cx,
            move || {
                let target = if let Some(invite) = invite {
                    session.respond_to_invite(invite.id.clone(), !secondary)?;
                    (!secondary).then_some(invite.id)
                } else {
                    Some(session.start_chat(address, group)?)
                };
                Ok((target, session.cached_chats()?))
            },
            move |v, (target, rooms), w, cx| {
                v.replace_rooms(rooms);
                v.panel = Panel::Chats;
                v.invitation = None;
                v.creating_group = false;
                v.group_members.clear();
                v.room_review = None;
                v.filter = 0;
                for field in [&v.address, &v.group_name, &v.search] {
                    field.update(cx, |field, cx| field.set_value("", w, cx));
                }
                if let Some(chat) = v
                    .rooms
                    .iter()
                    .find(|c| Some(&c.id) == target.as_ref() && !c.invited)
                    .cloned()
                {
                    v.open_linked(chat, event, w, cx)
                } else {
                    v.refresh(w, cx)
                }
            },
        )
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Messenger, Panel, Target, TestAppContext, members};
    use gpui_kit::test::TestWindowExt;

    #[test]
    fn only_a_raw_room_address_needs_join_confirmation() {
        assert_eq!(Target::parse("@anna:example.org"), Some(Target::Direct));
        for room in ["#hiking:example.org", "!room:example.org"] {
            assert_eq!(Target::parse(room), Some(Target::Room));
        }
        assert_eq!(
            Target::parse("https://matrix.to/#/!room:example.org/$event"),
            Some(Target::Link)
        );
        for bad in [
            "@:example.org",
            "#:example.org",
            "!room",
            "!room:bad server",
            "",
            "@anna",
            "#room",
            "!",
            "!bad id",
            "https://matrix.to/#/#room:example.org",
        ] {
            assert_eq!(Target::parse(bad), None);
        }
    }

    #[test]
    fn group_checks_each_row_and_invites_each_person_once() {
        let mut ids = [
            " @anna:example.org ",
            "#leo:example.org",
            "@anna:example.org",
            "",
        ];
        let (rows, invite) = members(ids);
        assert!(rows[1].is_err());
        assert!(rows[2].is_ok());
        assert_eq!(invite, None);
        ids[1] = "@leo:example.org";
        assert_eq!(
            members(ids).1.as_deref(),
            Some("@anna:example.org,@leo:example.org")
        );
        assert!(members(["@a,b:example.org"]).1.is_none());
    }

    #[test]
    fn pressing_enter_twice_cannot_confirm_membership() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut view = Messenger::new(w, cx);
            view.new_chat(w, cx);
            view.address
                .update(cx, |f, cx| f.set_value("#hiking:example.org", w, cx));
            view
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.press("enter", cx);
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("join-room").is_some());
            w.press("enter", cx);
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).room_review.as_deref(),
                Some("#hiking:example.org")
            );
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(view.read(cx).room_review.is_none());
            assert!(view.read(cx).panel == Panel::Start);
        });
    }

    #[test]
    fn escape_dismisses_start_without_sending_or_losing_the_draft() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut view = Messenger::new(w, cx);
            view.panel = Panel::Start;
            view.draft
                .update(cx, |field, cx| field.set_value("draft", w, cx));
            view.address.update(cx, |field, cx| field.focus(w, cx));
            view
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(view.read(cx).panel == Panel::Chats);
            assert_eq!(view.read(cx).draft.read(cx).value().as_ref(), "draft");
        });
    }
}
