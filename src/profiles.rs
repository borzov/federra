use super::*;
use element_native::AccountSummary;

#[derive(Default)]
pub(super) struct Picker {
    rows: Vec<AccountSummary>,
    selected: usize,
}

pub(super) struct Location {
    room: Option<String>,
    filter: usize,
    folder: Option<String>,
    positions: HashMap<String, (String, Pixels)>,
}

impl Messenger {
    pub(super) fn remember_location(&mut self) {
        let Some(session) = &self.session else { return };
        if let Some(chat) = &self.current {
            if let Some(chat_header::ReadingPosition::Event(event, offset)) =
                self.return_to.take().or_else(|| self.reading_position())
            {
                self.positions.insert(chat.id.clone(), (event, offset));
            } else {
                self.positions.remove(&chat.id);
            }
        }
        self.locations.insert(
            session.account_slot(),
            Location {
                room: self.current.as_ref().map(|r| r.id.clone()),
                filter: self.filter,
                folder: self.selected_folder.take(),
                positions: std::mem::take(&mut self.positions),
            },
        );
    }

    pub(super) fn restore_location(&mut self, open: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        let Some(location) = self.locations.remove(&session.account_slot()) else {
            return;
        };
        self.filter = location.filter;
        self.selected_folder = location.folder;
        self.positions = location.positions;
        if open
            && let Some(chat) = self
                .rooms
                .iter()
                .find(|r| Some(&r.id) == location.room.as_ref() && !r.invited && !r.space)
                .cloned()
        {
            self.open(chat, w, cx);
        }
    }

    pub(super) fn show_profiles(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.session.clone() else {
            return;
        };
        if self.privacy.locked
            || self.in_settings
            || self.panel != Panel::Chats
            || self.has_modal_overlay()
            || self.editing.is_some()
            || self.poll_draft.is_some()
            || self.opening_settings
        {
            return;
        }
        if !self.desktop.ready {
            self.error = Some(ChatError::InUse);
            cx.notify();
            return;
        }
        self.clear_popups();
        self.run(
            w,
            cx,
            move || s.account_profiles(),
            |v, rows, _, cx| {
                if !v.privacy.locked {
                    v.profiles = Picker { rows, selected: 0 };
                    cx.notify();
                }
            },
        );
    }

    fn pick_profile(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let picker = std::mem::take(&mut self.profiles);
        cx.notify();
        let Some(session) = self.session.clone() else {
            return;
        };
        let slot = picker.rows.get(index).map(|p| p.slot.clone());
        if slot.as_ref() == Some(&session.account_slot()) {
            return;
        }
        if session.switch_blocked() {
            self.error = Some(ChatError::Call);
            return;
        }
        match slot {
            Some(slot) => self.select_profile(slot, w, cx),
            None => self.sign_out(true, w, cx),
        }
    }

    pub(super) fn profile_key(
        &mut self,
        key: &str,
        shortcut: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.profiles.rows.is_empty() {
            if shortcut
                && matches!(key, "a" | "ф")
                && self.session.is_some()
                && !self.in_settings
                && !self.privacy.locked
            {
                self.show_profiles(w, cx);
                return true;
            }
            return false;
        }
        let count = self.profiles.rows.len() + 1;
        match key {
            "escape" => self.profiles = Default::default(),
            "up" => self.profiles.selected = (self.profiles.selected + count - 1) % count,
            "down" | "tab" => self.profiles.selected = (self.profiles.selected + 1) % count,
            "enter" => self.pick_profile(self.profiles.selected, w, cx),
            _ => {}
        }
        cx.notify();
        true
    }

    pub(super) fn profile_picker(&self, cx: &Context<Self>) -> Option<impl IntoElement> {
        let rows = &self.profiles.rows;
        if rows.is_empty() {
            return None;
        }
        let current = self
            .session
            .as_ref()
            .map(|s| s.account_slot())
            .unwrap_or_default();
        let mut menu = div()
            .id("account-picker")
            .absolute()
            .bottom(px(64.))
            .left(px(10.))
            .w(px(322.))
            .max_h(relative(0.78))
            .overflow_y_scroll()
            .p_2()
            .bg(tone(0xffffff))
            .shadow_lg()
            .rounded_xl()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px_2()
                    .py_1()
                    .text_sm()
                    .text_color(tone(0x718196))
                    .child(tr::saved_accounts()),
            );
        for i in 0..=rows.len() {
            let mut row = div()
                .id(("account-choice", i))
                .test_support()
                .role(Role::Button)
                .flex()
                .items_center()
                .gap_2()
                .p_2()
                .rounded_lg()
                .cursor_pointer()
                .when(i == self.profiles.selected, |d| d.bg(tone(0xe6f2ff)))
                .hover(|d| d.bg(tone(0xeff4f9)))
                .on_click(cx.listener(move |v, _, w, cx| v.pick_profile(i, w, cx)));
            if let Some(p) = rows.get(i) {
                let active = p.slot == current;
                let label = if rows.iter().filter(|r| r.user == p.user).count() > 1 {
                    format!("{} · {}", p.user, p.device)
                } else {
                    p.user.clone()
                };
                row = row
                    .aria_label(label.clone())
                    .child(
                        div()
                            .size(px(34.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(rgb(0x348eda))
                            .text_color(rgb(0xffffff))
                            .child(p.name.chars().take(1).collect::<String>().to_uppercase()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(p.name.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .text_color(tone(0x718196))
                                    .child(label),
                            ),
                    )
                    .when(p.muted, |d| {
                        d.child(
                            div()
                                .text_sm()
                                .text_color(tone(0x718196))
                                .child("◌")
                                .id(("profile-muted", i))
                                .aria_label(tr::notifications_muted()),
                        )
                    })
                    .when_some(p.unread.filter(|n| *n > 0), |d, n| {
                        d.child(
                            div()
                                .rounded_full()
                                .bg(rgb(0x348eda))
                                .text_color(rgb(0xffffff))
                                .px_2()
                                .text_sm()
                                .child(n.to_string()),
                        )
                    })
                    .when(active, |d| {
                        d.child(div().text_color(tone(0x348eda)).child("✓"))
                    });
            } else {
                row = row
                    .aria_label(tr::add_account())
                    .text_color(tone(0x348eda))
                    .child("＋")
                    .child(tr::add_account());
            }
            menu = menu.child(row);
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|v, _, _, cx| {
                        v.profiles = Default::default();
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child(menu),
        )
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
#[::core::prelude::v1::test]
fn picker_handles_duplicate_users_and_escape_without_changing_the_chat() {
    use gpui_kit::{TestAppContext, test::TestWindowExt};
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (view, cx) = app.add_window_view(|w, cx| {
        let mut v = Messenger::new(w, cx);
        v.preview = true;
        v.current = Some(crate::view::tests::room());
        for device in ["ONE", "TWO"] {
            v.profiles.rows.push(AccountSummary {
                slot: device.into(),
                muted: device == "TWO",
                expired: false,
                unread: Some(3),
                name: "Bob".into(),
                user: "@bob:test".into(),
                device: device.into(),
            });
        }
        v
    });
    cx.update(|w, cx| {
        w.render_frame(cx);
        assert!(w.try_find(("account-choice", 2usize)).is_some());
        w.press("down", cx);
        assert_eq!(view.read(cx).profiles.selected, 1);
        w.press("escape", cx);
        assert!(view.read(cx).profiles.rows.is_empty());
        assert!(view.read(cx).current.is_some());
    });
}
