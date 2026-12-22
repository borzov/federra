//! Opening direct chats, groups and invitations.
use super::*;

impl Messenger {
    pub(super) fn new_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.panel = Panel::Start;
        self.creating_group = false;
        self.error = None;
        self.address.update(cx, |f, cx| f.focus(w, cx));
        cx.notify();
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
        let address = Input::new(&self.address).aria_label(tr(
            "Matrix ID или адрес комнаты",
            "Matrix ID or room address",
        ));
        if self.creating_group {
            return card
                .px_2()
                .child(drawer::heading(tr("Название группы", "Group name")))
                .child(Input::new(&self.group_name).aria_label(tr("Название группы", "Group name")))
                .child(drawer::heading(tr("Участники", "Members")))
                .child(address)
                .child(div().text_sm().text_color(tone(0x718196)).child(tr(
                    "Укажите Matrix ID через запятую. Вступить можно только по приглашению.",
                    "Enter comma-separated Matrix IDs. The group is invite-only.",
                )))
                .child(
                    Button::new("group")
                        .primary()
                        .label(tr("Создать зашифрованную группу", "Create encrypted group"))
                        .on_click(cx.listener(|v, _, w, cx| v.start(true, w, cx))),
                );
        }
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
            "Написать по Matrix ID",
            "Message by Matrix ID",
        )))
        .child(
            div()
                .px_2()
                .flex()
                .flex_col()
                .gap_3()
                .child(address)
                .child(div().text_sm().text_color(tone(0x718196)).child(tr(
                    "Можно также ввести адрес комнаты или ссылку Matrix.",
                    "You can also enter a room address or Matrix link.",
                )))
                .child(
                    Button::new("direct")
                        .primary()
                        .label(tr("Открыть или вступить", "Open or join"))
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
        let Some(session) = self.session.clone() else {
            return;
        };
        let address = self.address.read(cx).value().to_string();
        let group = secondary.then(|| self.group_name.read(cx).value().to_string());
        let invite = self.invitation.clone();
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
    use super::{Messenger, Panel, TestAppContext};
    use gpui_kit::test::TestWindowExt;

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
