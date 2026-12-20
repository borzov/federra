use super::*;

impl Messenger {
    pub(super) fn show_rooms(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.busy {
            self.rooms_only = true;
            self.focus.focus(w, cx);
            cx.notify();
        }
    }

    pub(super) fn focus_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.rooms_only = w.viewport_size().width < px(760.);
        self.search_visible = true;
        self.search.update(cx, |field, cx| field.focus(w, cx));
        cx.notify();
    }

    pub(super) fn shortcuts(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        let m = key.modifiers;
        let primary = if cfg!(target_os = "macos") {
            m.platform && !m.control
        } else {
            m.control && !m.platform
        };
        if key.key == "escape" && m == Modifiers::default() {
            if !event.is_held {
                self.escape(w, cx);
            }
        } else if key.key == "enter"
            && m == Modifiers::default()
            && self.focus.is_focused(w)
            && self.media.as_ref().is_some_and(|p| p.upload.is_some())
        {
            if !event.is_held && !self.busy {
                self.confirm_upload(w, cx);
            }
        } else if m == Modifiers::default()
            && self.media.as_ref().is_some_and(|p| p.image.is_some())
            && matches!(key.key.as_str(), "left" | "right" | "f")
        {
            if !event.is_held && !self.busy {
                if key.key == "f" {
                    self.toggle_photo_fullscreen(w, cx);
                } else {
                    self.step_photo(key.key == "right", w, cx);
                }
            }
        } else if m == Modifiers::default()
            && matches!(key.key.as_str(), "up" | "down")
            && self.panel == Panel::Chats
            && self.media.is_none()
            && self.forward.is_none()
            && self
                .query
                .as_ref()
                .is_some_and(|q| q.read(cx).focus_handle(cx).is_focused(w))
        {
            self.search_posts(key.key == "up", w, cx);
        } else if primary
            && !m.alt
            && self.session.is_some()
            && self.panel == Panel::Chats
            && self.media.is_none()
            && self.forward.is_none()
            && self.connection != Some(Connection::Expired)
        {
            match (key.key.as_str(), m.shift) {
                ("f", false) if self.current.is_some() && self.thread.is_none() => {
                    self.find_messages(w, cx)
                }
                ("pageup" | "pagedown", false)
                    if !self.busy
                        && self.editing.is_none()
                        && self.poll_draft.is_none()
                        && self.thread.is_none() =>
                {
                    let rooms: Vec<_> = self
                        .filtered_chats(cx)
                        .enumerate()
                        .filter(|(_, c)| !c.invited)
                        .collect();
                    let index = self
                        .current
                        .as_ref()
                        .and_then(|cur| rooms.iter().position(|(_, c)| c.id == cur.id));
                    let target = match (key.key.as_str(), index) {
                        ("pageup", Some(i)) => i.checked_sub(1),
                        ("pageup", None) => rooms.len().checked_sub(1),
                        (_, Some(i)) => Some(i + 1),
                        (_, None) => Some(0),
                    };
                    if let Some(&(i, chat)) = target.and_then(|i| rooms.get(i)) {
                        self.room_list_scroll(cx)
                            .scroll_to_item(i, ScrollStrategy::Nearest);
                        self.open(chat.clone(), w, cx);
                    }
                }
                ("k", false) | ("f", _) => self.focus_search(w, cx),
                ("n", false) if !event.is_held => self.new_chat(w, cx),
                (",", false) => {
                    self.panel = Panel::Account;
                    self.drawer_focus.focus(w, cx);
                    cx.notify();
                }
                _ => return,
            }
        } else {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
    }

    pub(super) fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.sso.is_some() {
            return self.cancel_sso(cx);
        }
        if self.busy {
            return;
        }
        if self.forward.is_some() {
            return self.forward_back(w, cx);
        }
        if self.media.is_some() {
            return self.leave_viewer(w, cx);
        } else {
            match self.panel {
                Panel::Manage => self.management_back(cx),
                Panel::Shortcuts | Panel::Notifications | Panel::Appearance => {
                    self.panel = Panel::Account
                }
                Panel::Devices => return self.device_back(w, cx),
                Panel::Start if self.creating_group => {
                    self.creating_group = false;
                    self.address.update(cx, |f, cx| f.focus(w, cx));
                }
                Panel::Start => {
                    self.invitation = None;
                    self.panel = Panel::Chats;
                    self.error = None;
                }
                Panel::Chats if self.session.is_none() && self.target.is_some() => {
                    return self.login_back(w, cx);
                }
                Panel::Chats => {
                    if self.pending_delete.take().is_some() || self.action_menu.take().is_some() {
                        cx.notify();
                        return;
                    }
                    if !self.selected_posts.is_empty() {
                        self.selected_posts.clear();
                        cx.notify();
                        return;
                    }
                    if self.search.read(cx).focus_handle(cx).is_focused(w) {
                        self.search.update(cx, |f, cx| f.set_value("", w, cx));
                        self.search_choice = None;
                        self.search_visible = false;
                    } else if self.rooms_only && self.current.is_some() {
                        self.rooms_only = false;
                    } else if self.reaction_target.take().is_some() {
                        cx.notify();
                        return;
                    } else if self.query.is_some() || self.found.is_some() || self.archive.is_some()
                    {
                        self.return_to_reading(cx);
                    } else if self.show_alerts {
                        self.show_alerts = false;
                    } else if self.read_target.is_some() {
                        self.read_target = None;
                    } else if self.editing.is_some() {
                        self.editing = None;
                    } else if self.thread.is_some() {
                        self.thread = None;
                    } else if self.reply.take().is_some() {
                        self.save_draft(cx);
                    } else if w.viewport_size().width < px(760.) && self.current.is_some() {
                        return self.show_rooms(w, cx);
                    } else {
                        return;
                    }
                }
                _ => self.account_back(w, cx),
            }
        }
        if matches!(self.panel, Panel::Manage | Panel::Account) {
            self.drawer_focus.focus(w, cx);
        } else if self.rooms_only && self.panel == Panel::Chats {
            self.focus.focus(w, cx);
        } else if self.panel == Panel::Chats && self.current.is_some() && self.thread.is_none() {
            self.draft.update(cx, |field, cx| field.focus(w, cx));
        }
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Messenger, Panel, TestAppContext};
    use gpui_kit::test::TestWindowExt;

    #[test]
    fn escape_closes_only_the_focused_search_and_preserves_the_composer() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut view = Messenger::new(w, cx);
            view.draft.update(cx, |f, cx| f.set_value("draft", w, cx));
            view.find_messages(w, cx);
            view.search.update(cx, |f, cx| f.set_value("room", w, cx));
            view.focus_search(w, cx);
            view
        });
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.escape(w, cx);
                assert!(!v.search_visible);
                assert!(v.search.read(cx).value().is_empty());
                assert!(v.query.is_some());
                v.find_messages(w, cx);
                v.escape(w, cx);
                assert!(v.query.is_none());
                assert_eq!(v.draft.read(cx).value().as_ref(), "draft");
            })
        });
    }

    use gpui_kit::{
        AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
        Window, div,
    };
    struct Composer(Entity<Messenger>);
    impl Render for Composer {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |v, cx| {
                div()
                    .track_focus(&v.focus)
                    .capture_key_down(cx.listener(Messenger::shortcuts))
                    .child(v.editor(cx))
                    .into_any_element()
            })
        }
    }
    #[test]
    fn shift_enter_adds_a_line_and_plain_enter_does_not() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (scene, cx) = app.add_window_view(|w, cx| {
            Composer(cx.new(|cx| {
                let v = Messenger::new(w, cx);
                v.draft.update(cx, |f, cx| f.focus(w, cx));
                v
            }))
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.input("first", cx);
            w.press("shift-enter", cx);
            w.input("second", cx);
            w.press("enter", cx);
            assert_eq!(
                scene.read(cx).0.read(cx).draft.read(cx).value().as_ref(),
                "first\nsecond"
            );
        });
    }

    #[test]
    fn up_edits_only_from_an_empty_composer_and_escape_preserves_text() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (scene, cx) = app.add_window_view(|w, cx| {
            Composer(cx.new(|cx| {
                let mut v = Messenger::new(w, cx);
                v.posts = crate::scroll::tests::page(1..4, false).posts;
                v.posts[0].mine = true;
                v.posts[0].editable = true;
                v.posts[1].mine = true;
                v.posts[1].editable = false;
                v
            }))
        });
        cx.update(|w, cx| {
            let view = scene.read(cx).0.clone();
            view.update(cx, |v, cx| {
                v.draft.update(cx, |f, cx| {
                    f.set_value("draft", w, cx);
                    f.focus(w, cx);
                });
            });
            w.render_frame(cx);
            w.press("up", cx);
            assert!(view.read(cx).editing.is_none());
            view.update(cx, |v, cx| {
                v.draft.update(cx, |f, cx| {
                    f.set_value("", w, cx);
                    f.focus(w, cx);
                })
            });
            w.render_frame(cx);
            w.press("up", cx);
            assert_eq!(
                view.read(cx).editing.as_ref().map(|(id, _)| id.as_str()),
                Some("$1")
            );
            w.render_frame(cx);
            w.press("escape", cx);
            assert!(view.read(cx).editing.is_none());
        });
    }

    #[test]
    fn settings_shortcuts_go_back_one_level_at_a_time() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut view = Messenger::new(w, cx);
            view.panel = Panel::Account;
            view
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click("appearance", cx);
            w.render_frame(cx);
            assert!(w.try_find("theme-system").is_some());
            w.press("escape", cx);
            assert!(view.read(cx).panel == Panel::Account);
            w.render_frame(cx);
            w.click("notifications", cx);
            w.render_frame(cx);
            assert!(w.try_find(("delivery", 0usize)).is_some());
            w.press("escape", cx);
            assert!(view.read(cx).panel == Panel::Account);
            w.render_frame(cx);
            w.click("shortcuts", cx);
            assert!(view.read(cx).panel == Panel::Shortcuts);
            w.press("escape", cx);
            assert!(view.read(cx).panel == Panel::Account);
            w.press("escape", cx);
            assert!(view.read(cx).panel == Panel::Chats);
        });
    }

    #[test]
    fn enter_in_matrix_id_runs_the_same_check_as_continue() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut view = Messenger::new(w, cx);
            view.restored = true;
            view.account.update(cx, |field, cx| {
                field.set_value("invalid", w, cx);
                field.focus(w, cx);
            });
            view
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.press("enter", cx);
        });
        cx.update(|_, cx| {
            assert!(view.read(cx).busy || view.read(cx).error.is_some());
        });
    }

    #[test]
    fn enter_does_not_confirm_logout_and_escape_returns_to_the_account() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut view = Messenger::new(w, cx);
            view.panel = Panel::Logout;
            view
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.press("enter", cx);
            assert!(view.read(cx).panel == Panel::Logout);
            assert!(!view.read(cx).busy);
            w.press("escape", cx);
            assert!(view.read(cx).panel == Panel::Account);
        });
    }
}
