use super::*;
use element_native::AccountSummary;

fn profile_title<'a>(user: &str, alias: &'a str, name: Option<&'a str>) -> &'a str {
    if user.trim_start_matches('@').split(':').next() == Some(alias) {
        name.map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(alias)
    } else {
        alias
    }
}

#[derive(Default)]
pub(super) struct Picker {
    rows: Vec<AccountSummary>,
    previous: Option<FocusHandle>,
    selected: usize,
    manage: bool,
    edit: Option<usize>,
}
impl Picker {
    pub(super) fn visible(&self) -> bool {
        !self.rows.is_empty()
    }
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
                filter: self.sidebar.filter,
                folder: self.sidebar.selected_folder.take(),
                positions: std::mem::take(&mut self.positions),
            },
        );
    }

    pub(super) fn restore_location(&mut self, open: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        let Some(location) = self.locations.remove(&session.account_slot()) else {
            return;
        };
        self.sidebar.select(location.filter, location.folder);
        self.validate_folder();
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
            || self.busy
            || self.in_settings
            || (self.panel != Panel::Chats && !self.show_space_workspace())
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
            |v, rows, w, cx| {
                if !v.privacy.locked {
                    let previous = w.focused(cx);
                    v.focus.focus(w, cx);
                    v.profiles = Picker {
                        previous,
                        rows,
                        ..Default::default()
                    };
                    cx.notify();
                }
            },
        );
    }

    fn dismiss_profiles(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Picker {
        let picker = std::mem::take(&mut self.profiles);
        picker.previous.as_ref().unwrap_or(&self.focus).focus(w, cx);
        picker
    }

    fn pick_profile(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let n = self.profiles.rows.len();
        if index == n + 1 {
            self.profiles.manage = !self.profiles.manage;
            self.profiles.selected = 0;
            cx.notify();
            return;
        }
        if self.profiles.manage && index < n {
            self.profiles.edit = Some(index);
            let name = self.profiles.rows[index].name.clone();
            self.profile_name.update(cx, |field, cx| {
                field.set_value(name, w, cx);
                field.focus(w, cx);
            });
            cx.notify();
            return;
        }
        let picker = self.dismiss_profiles(w, cx);
        cx.notify();
        let Some(session) = self.session.clone() else {
            return;
        };
        let slot = picker
            .rows
            .get(index)
            .filter(|p| !p.expired)
            .map(|p| p.slot.clone());
        if slot.as_ref() == Some(&session.account_slot()) {
            return;
        }
        self.request_profile(slot, false, w, cx);
    }

    pub(super) fn request_profile(
        &mut self,
        slot: Option<String>,
        notices: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.session.clone() else {
            return;
        };
        if let Some(call) = s.call_info().filter(|_| s.switch_blocked()) {
            let epoch = self.account_epoch;
            let reply = w.prompt(
                PromptLevel::Warning,
                tr::switch_call_prompt(),
                None,
                &[tr::cancel(), tr::end_call()],
                cx,
            );
            cx.spawn_in(w, async move |this, cx| {
                if !matches!(reply.await, Ok(1)) {
                    return;
                }
                let _ = this.update_in(cx, |v, w, cx| {
                    if v.account_epoch != epoch
                        || v.privacy.locked
                        || v.busy
                        || v.inline_recording()
                        || s.call_info().is_none_or(|c| c.id != call.id)
                    {
                        return;
                    }
                    s.end_call(call.id);
                    if !s.switch_blocked() {
                        v.request_profile(slot, notices, w, cx);
                    }
                });
            })
            .detach();
            return;
        }
        match slot {
            Some(slot) => self.select_profile(slot, notices, w, cx),
            None => self.sign_out(true, w, cx),
        }
    }

    fn edit_profiles(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&Session) -> Result<(), ChatError> + Send + 'static,
    ) {
        let Some(s) = self.session.clone() else {
            return;
        };
        self.run(
            w,
            cx,
            move || {
                edit(&s)?;
                s.account_profiles()
            },
            |v, rows, w, cx| {
                if v.profiles.visible() && !v.privacy.locked {
                    v.focus.focus(w, cx);
                    v.profiles = Picker {
                        rows,
                        previous: v.profiles.previous.take(),
                        manage: true,
                        ..Default::default()
                    };
                    cx.notify();
                }
            },
        );
    }

    fn leave_profile(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.session.clone() else {
            return;
        };
        let profile = self.profiles.rows[index].clone();
        self.profiles = Default::default();
        cx.notify();
        if profile.slot == s.account_slot() {
            if s.switch_blocked() {
                self.error = Some(ChatError::Call);
            } else {
                self.panel = Panel::Logout;
            }
            return;
        }
        let epoch = self.account_epoch;
        let message = format!(
            "{} · {}\n{}",
            profile.user,
            profile.device,
            tr::local_keys_will_be_removed_you_may()
        );
        let reply = w.prompt(
            PromptLevel::Warning,
            tr::sign_out_on_this_computer(),
            Some(&message),
            &[tr::cancel(), tr::sign_out_action()],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(reply.await, Ok(1)) {
                return;
            }
            let _ = this.update_in(cx, |v, w, cx| {
                if v.account_epoch != epoch || v.privacy.locked {
                    return;
                }
                v.run(
                    w,
                    cx,
                    move || {
                        s.logout_parked(profile.slot.clone())?;
                        Ok(profile.slot)
                    },
                    |v, slot, _, cx| {
                        v.remove_background(&slot, cx);
                        cx.notify();
                    },
                );
            });
        })
        .detach();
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
        if self.profiles.edit.is_some() {
            if key != "escape" {
                return false;
            }
            self.focus.focus(w, cx);
            self.profiles.edit = None;
            cx.notify();
            return true;
        }
        let count = self.profiles.rows.len() + 2;
        match key {
            "escape" => {
                self.dismiss_profiles(w, cx);
            }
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
        if let Some(i) = self.profiles.edit {
            let p = &rows[i];
            let slot = p.slot.clone();
            let active = p.slot == current;
            menu = menu.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .child(div().truncate().child(p.user.clone()))
                    .child(div().text_sm().child(tr::profile_local_name()))
                    .child(Input::new(&self.profile_name))
                    .child(
                        Button::new("save-profile")
                            .label(tr::save())
                            .on_click(cx.listener(move |v, _, w, cx| {
                                let name = v.profile_name.read(cx).value().to_string();
                                let slot = slot.clone();
                                v.edit_profiles(w, cx, move |s| s.rename_account(slot, name));
                            })),
                    )
                    .when(!p.expired, |d| {
                        d.child(
                            Button::new("profile-notices")
                                .ghost()
                                .label(if active {
                                    tr::notifications()
                                } else {
                                    tr::profile_notices()
                                })
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    let slot = v.profiles.rows[i].slot.clone();
                                    v.profiles = Default::default();
                                    if active {
                                        v.open_notification_settings(w, cx);
                                    } else {
                                        v.request_profile(Some(slot), true, w, cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new("leave-profile")
                                .ghost()
                                .label(tr::sign_out_action())
                                .on_click(
                                    cx.listener(move |v, _, w, cx| v.leave_profile(i, w, cx)),
                                ),
                        )
                    })
                    .child(
                        Button::new("back-profiles")
                            .ghost()
                            .label(tr::cancel())
                            .on_click(cx.listener(|v, _, w, cx| {
                                v.focus.focus(w, cx);
                                v.profiles.edit = None;
                                cx.notify();
                            })),
                    ),
            );
        } else {
            for i in 0..rows.len() + 2 {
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
                    let label = if p.expired {
                        format!("{} · {}", p.user, tr::sign_in_again())
                    } else if rows.iter().filter(|r| r.user == p.user).count() > 1 {
                        format!("{} · {}", p.user, p.device)
                    } else {
                        p.user.clone()
                    };
                    let name = if active {
                        self.settings_name.as_deref()
                    } else {
                        self.images.profile_names.get(&p.slot).map(String::as_str)
                    };
                    let title = profile_title(&p.user, &p.name, name);
                    let initial = title.chars().take(1).collect::<String>().to_uppercase();
                    row = row
                        .aria_label(format!("{title} · {label}"))
                        .child(
                            self.account_photo(initial, (!active).then_some(p.slot.as_str()), cx)
                                .size(px(34.))
                                .text_base()
                                .flex_none(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(title.to_owned()),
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
                                    .child(
                                        svg()
                                            .data(include_bytes!("icons/bell-off.svg"))
                                            .size(px(15.))
                                            .text_color(tone(0x718196)),
                                    )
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
                    if self.profiles.manage {
                        for (up, j, glyph, title) in [
                            (true, i.checked_sub(1), "↑", tr::profile_up()),
                            (false, Some(i + 1), "↓", tr::profile_down()),
                        ] {
                            let Some(j) = j.filter(|j| *j < rows.len()) else {
                                continue;
                            };
                            row = row.child(
                                Button::new((if up { "profile-up" } else { "profile-down" }, i))
                                    .compact()
                                    .ghost()
                                    .label(glyph)
                                    .accessibility_label(title)
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        cx.stop_propagation();
                                        let a = v.profiles.rows[i].slot.clone();
                                        let b = v.profiles.rows[j].slot.clone();
                                        v.edit_profiles(w, cx, move |s| s.reorder_accounts(a, b));
                                    })),
                            );
                        }
                    }
                } else if i == rows.len() {
                    row = row
                        .aria_label(tr::add_account())
                        .text_color(tone(0x348eda))
                        .child("＋")
                        .child(tr::add_account());
                } else {
                    let title = if self.profiles.manage {
                        tr::done()
                    } else {
                        tr::manage_accounts()
                    };
                    row = row.aria_label(title).child(title);
                }
                menu = menu.child(row);
            }
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|v, _, w, cx| {
                        v.dismiss_profiles(w, cx);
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
        w.click(("account-choice", 3usize), cx);
        w.render_frame(cx);
        assert!(view.read(cx).profiles.manage);
        w.click(("account-choice", 1usize), cx);
        w.render_frame(cx);
        assert_eq!(view.read(cx).profiles.edit, Some(1));
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(view.read(cx).profiles.edit.is_none());
        w.press("down", cx);
        assert_eq!(view.read(cx).profiles.selected, 1);
        w.press("escape", cx);
        assert!(view.read(cx).profiles.rows.is_empty());
        assert!(view.read(cx).current.is_some());
    });
}

#[cfg(test)]
mod tests {
    use super::profile_title;
    #[test]
    fn profile_title_prefers_a_local_alias_then_the_matrix_name() {
        let user = "@boris:example.org";
        assert_eq!(
            profile_title(user, "boris", Some("Борис Петров")),
            "Борис Петров"
        );
        assert_eq!(
            profile_title(user, "Работа", Some("Борис Петров")),
            "Работа"
        );
        assert_eq!(profile_title(user, "boris", Some("  ")), "boris");
        assert_eq!(profile_title(user, "boris", None), "boris");
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
#[::core::prelude::v1::test]
fn cancel_profile_picker_keeps_space_card_and_chat_route() {
    use gpui_kit::{TestAppContext, test::TestWindowExt};
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (view, cx) = app.add_window_view(Messenger::new);
    cx.simulate_resize(size(px(1110.), px(795.)));
    cx.update(|w, cx| {
        for scene in ["empty", "chat"] {
            view.update(cx, |v, cx| {
                v.space_sample(scene, w, cx);
                v.profiles.previous = w.focused(cx);
                v.focus.focus(w, cx);
                v.profiles.rows.push(AccountSummary {
                    slot: "test".into(),
                    muted: false,
                    expired: false,
                    unread: None,
                    name: "Bob".into(),
                    user: "@bob:test".into(),
                    device: "ONE".into(),
                });
            });
            w.render_frame(cx);
            assert!(w.try_find(("account-choice", 0usize)).is_some());
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(!view.read(cx).profiles.visible());
            if scene == "chat" {
                assert!(view.read(cx).space_return.is_some());
                w.press("escape", cx);
                w.render_frame(cx);
            } else {
                assert!(w.try_find("empty-space").is_some());
            }
            assert!(view.read(cx).show_space_workspace());
        }
    });
}
