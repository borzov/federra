use super::*;

fn period_enabled() -> bool {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        use objc2_foundation::{NSString, NSUserDefaults};
        let settings = NSUserDefaults::standardUserDefaults();
        let key = NSString::from_str("NSAutomaticPeriodSubstitutionEnabled");
        settings.objectForKey(&key).is_none() || settings.boolForKey(&key)
    }
    #[cfg(any(not(target_os = "macos"), test))]
    true
}

impl Messenger {
    pub(super) fn show_rooms(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.busy {
            self.rooms_only = true;
            self.focus.focus(w, cx);
            cx.notify();
        }
    }

    pub(super) fn focus_composer(&self, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel == Panel::Chats
            && self.current.is_some()
            && !self.rooms_only
            && self.poll_draft.is_none()
            && self.selected_posts.is_empty()
        {
            self.composer().update(cx, |field, cx| field.focus(w, cx));
        }
    }

    pub(super) fn focus_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.rooms_only = w.viewport_size().width < px(760.);
        self.search_visible = true;
        self.search.update(cx, |field, cx| field.focus(w, cx));
        cx.notify();
    }

    fn composer_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let previous = self.space_key.take();
        if self.panel != Panel::Chats
            || self.connection == Some(Connection::Expired)
            || self.media.is_some()
            || self.forward.is_some()
            || !self.selected_posts.is_empty()
            || event.keystroke.modifiers != Modifiers::default()
        {
            return false;
        }
        let input = self.composer().clone();
        let field = input.read(cx);
        if !field.focus_handle(cx).is_focused(w) || !field.selected_range().is_empty() {
            return false;
        }
        let key = event.keystroke.key.as_str();
        if self.mention_key(key, w, cx) {
            return true;
        }
        if event.is_held || !matches!(key, "space" | " ") {
            return false;
        }
        let field = input.read(cx);
        let cursor = field.cursor();
        let value = field.value();
        let before = &value[..cursor];
        if previous.is_some_and(|(at, id, pos)| {
            id == input.entity_id()
                && pos + 1 == cursor
                && at.elapsed() < std::time::Duration::from_millis(500)
        }) && before
            .strip_suffix(' ')
            .and_then(|s| s.chars().next_back())
            .is_some_and(char::is_alphanumeric)
            && value[cursor..]
                .chars()
                .next()
                .is_none_or(char::is_whitespace)
            && period_enabled()
        {
            input.update(cx, |field, cx| {
                field.set_selected_range(cursor - 1..cursor, cx);
                field.replace(". ", w, cx);
            });
            self.composer_changed(cx);
            return true;
        }
        self.space_key = Some((std::time::Instant::now(), input.entity_id(), cursor));
        false
    }

    pub(super) fn shortcuts(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.privacy.activity.set(Some(std::time::Instant::now()));
        if self.privacy.enabled
            && event.keystroke.key == "l"
            && (event.keystroke.modifiers.platform || event.keystroke.modifiers.control)
        {
            if self.in_settings {
                cx.emit(settings::Change::Lock);
            } else {
                self.lock_screen(w, cx);
            }
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if self.group_editing() {
            if event.keystroke.key == "escape" && !event.is_held {
                self.cancel_group_edit(w, cx);
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        if self.in_settings
            && event.keystroke.key == "w"
            && event.keystroke.modifiers.platform
            && !self.busy
        {
            w.remove_window();
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if self.formatting.link.is_some() {
            if self.link_key(&event.keystroke.key, w, cx) {
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        if self.menu_focus.contains_focused(w, cx)
            && (self.room_menu.is_some() || self.action_menu.is_some())
        {
            match event.keystroke.key.as_str() {
                "escape" => self.escape(w, cx),
                "down" | "up" | "tab" | "left" | "right" => {
                    let reverse = matches!(event.keystroke.key.as_str(), "up" | "left")
                        || event.keystroke.modifiers.shift;
                    if reverse {
                        w.focus_prev(cx);
                    } else {
                        w.focus_next(cx);
                    }
                    if !self.menu_focus.contains_focused(w, cx) {
                        self.menu_focus.focus(w, cx);
                        w.focus_next(cx);
                    }
                }
                _ => return,
            }
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if event.keystroke.modifiers == Modifiers::default()
            && self.panel == Panel::Chats
            && !self.has_modal_overlay()
            && let Some(q) = &mut self.query
            && !q.authors.is_empty()
            && q.fields[1].read(cx).focus_handle(cx).is_focused(w)
            && matches!(event.keystroke.key.as_str(), "enter" | "down" | "up")
        {
            let n = q.authors.len();
            let i = q.selected;
            match event.keystroke.key.as_str() {
                "enter" => self.select_author(i, w, cx),
                "down" => q.selected = (i + 1) % n,
                _ => q.selected = (i + n - 1) % n,
            }
            cx.notify();
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if self.format_key(event, w, cx) || self.composer_key(event, w, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        let key = &event.keystroke;
        let m = key.modifiers;
        let primary = if cfg!(target_os = "macos") {
            m.platform && !m.control
        } else {
            m.control && !m.platform
        };
        if cfg!(target_os = "windows") && primary && !m.alt && !m.shift && key.key == "q" {
            cx.quit();
        } else if key.key == "escape" && m == Modifiers::default() {
            // Let the calendar handle Cancel first. A closed picker propagates it.
            if self
                .query
                .as_ref()
                .is_some_and(|q| q.date.read(cx).focus_handle(cx).contains_focused(w, cx))
                || self
                    .global
                    .as_ref()
                    .is_some_and(|g| g.date.read(cx).focus_handle(cx).contains_focused(w, cx))
            {
                return;
            }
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
            && !self.has_modal_overlay()
            && self.query.as_ref().is_some_and(|q| {
                q.fields
                    .iter()
                    .any(|q| q.read(cx).focus_handle(cx).is_focused(w))
            })
        {
            self.search_posts(key.key == "up", w, cx);
        } else if primary
            && !m.alt
            && self.session.is_some()
            && self.panel == Panel::Chats
            && !self.has_modal_overlay()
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
                ("f", true) => self.show_global(w, cx),
                ("k", false) | ("f", false) => self.focus_search(w, cx),
                ("n", false) if !event.is_held => self.new_chat(w, cx),
                (",", false) => {
                    self.open_settings(w, cx);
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
        if self.reader_list.take().is_some() {
            cx.notify();
            return;
        }
        if self.cancel_group_edit(w, cx) {
            return;
        }
        if self.room_menu.take().is_some() {
            cx.notify();
            return;
        }

        if self.sso.is_some() {
            return self.cancel_sso(cx);
        }
        if self.busy {
            return;
        }
        if self.connection == Some(Connection::Expired) {
            self.panel = Panel::Chats;
            self.local_data = false;
            self.error = None;
            cx.notify();
            return;
        }
        if self.forward.is_some() {
            return self.forward_back(w, cx);
        }
        if self.media.is_some() {
            return self.leave_viewer(w, cx);
        } else {
            match self.panel {
                Panel::General | Panel::Account if self.in_settings => return w.remove_window(),
                Panel::Manage => return self.management_back(w, cx),
                Panel::Security | Panel::Shortcuts | Panel::Notifications | Panel::Appearance => {
                    self.panel = Panel::Account
                }
                Panel::Devices => return self.device_back(w, cx),
                Panel::Start if self.room_review.take().is_some() => {
                    self.address.update(cx, |f, cx| f.focus(w, cx));
                    return;
                }
                Panel::Start if self.creating_group => {
                    self.creating_group = false;
                    self.address.update(cx, |f, cx| f.focus(w, cx));
                }
                Panel::Start => {
                    self.invitation = None;
                    self.panel = Panel::Chats;
                    self.error = None;
                }
                Panel::Chats
                    if self.session.is_none()
                        && self.target.is_none()
                        && self.parked_slot.is_some() =>
                {
                    return self.cancel_relogin(w, cx);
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
                        return self.end_selection(w, cx);
                    }
                    if let Some(q) = &mut self.query
                        && !q.authors.is_empty()
                    {
                        q.authors.clear();
                        cx.notify();
                        return;
                    }
                    if let Some(g) = &mut self.global
                        && g.choosing
                    {
                        g.choosing = false;
                        cx.notify();
                        return;
                    }
                    if self.search.read(cx).focus_handle(cx).is_focused(w) {
                        self.clear_sidebar_search(w, cx);
                        self.search_visible = false;
                    } else if self.rooms_only && self.current.is_some() {
                        self.rooms_only = false;
                    } else if self.reaction_target.take().is_some() {
                        cx.notify();
                        return;
                    } else if self.global.is_some()
                        && self.archive.is_some()
                        && self.query.is_none()
                    {
                        self.return_to_reading(cx);
                        self.focus_search(w, cx);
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
        if matches!(self.panel, Panel::Manage | Panel::General | Panel::Account) {
            self.drawer_focus.focus(w, cx);
        } else if self.rooms_only && self.panel == Panel::Chats {
            self.focus.focus(w, cx);
        } else {
            self.focus_composer(w, cx);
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
        AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement,
        Render, Window, div,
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
    fn double_space_after_word_inserts_one_period() {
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
            w.input("Привет", cx);
            w.press("space", cx);
            w.press("space", cx);
            assert_eq!(
                scene.read(cx).0.read(cx).draft.read(cx).value().as_ref(),
                "Привет. "
            );
            w.input("  мир", cx);
            assert_eq!(
                scene.read(cx).0.read(cx).draft.read(cx).value().as_ref(),
                "Привет.   мир"
            );
        });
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
    fn modified_send_shortcut_keeps_plain_enter_in_draft() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (scene, cx) = app.add_window_view(|w, cx| {
            Composer(cx.new(|cx| {
                let mut v = Messenger::new(w, cx);
                v.appearance.modified_enter = true;
                v.apply_enter_mode(cx);
                v.draft.update(cx, |f, cx| f.focus(w, cx));
                v
            }))
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.input("first", cx);
            w.press("enter", cx);
            w.input("second", cx);
            let v = scene.read(cx).0.read(cx);
            assert_eq!(v.draft.read(cx).value().as_ref(), "first\nsecond");
            assert!(
                !v.appearance
                    .sends(&gpui_kit::component::input::InputEvent::PressEnter {
                        shift: false,
                        secondary: false
                    })
            );
            assert!(
                v.appearance
                    .sends(&gpui_kit::component::input::InputEvent::PressEnter {
                        shift: false,
                        secondary: true
                    })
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
    fn closing_search_returns_to_edit_and_cancel_resumes_the_original_draft() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.draft.update(cx, |f, cx| {
                f.set_value("До после", w, cx);
                f.set_selected_range(4..4, cx);
            });
            v.begin_edit("$1".into(), "Текст 👋".into(), w, cx);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            view.update(cx, |v, cx| v.find_messages(w, cx));
            w.render_frame(cx);
        });
        let search = cx.update(|_, cx| view.read(cx).query.clone().unwrap());
        cx.update(|w, cx| {
            view.update(cx, |v, _| {
                v.found = Some("$old".into());
                v.people
                    .names
                    .insert("@bob:localhost".into(), "Борис".into());
            });
            search.fields[1].update(cx, |f, cx| f.focus(w, cx));
            w.render_frame(cx);
            w.input("Бор", cx);
        });
        cx.update(|w, cx| {
            assert!(view.read(cx).found.is_none());
            w.render_frame(cx);
            w.press("enter", cx);
            assert_eq!(search.fields[1].read(cx).value().as_ref(), "@bob:localhost");
            search.date.update(cx, |f, cx| {
                f.set_date("2026-12-20".parse::<jiff::civil::Date>().unwrap(), w, cx)
            });
            assert_eq!(
                search.date.read(cx).date_time().format("%Y-%m-%d").unwrap(),
                "2026-12-20"
            );
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click("local-date", cx);
            w.render_frame(cx);
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(view.read(cx).query.is_some());
            w.press("escape", cx);
            w.render_frame(cx);
            w.input("!", cx);
            assert_eq!(
                view.read(cx).composer().read(cx).value().as_ref(),
                "Текст 👋!"
            );
            w.click("cancel-edit", cx);
            w.render_frame(cx);
            w.input("!", cx);
            assert_eq!(view.read(cx).draft.read(cx).value().as_ref(), "До! после");
        });
    }

    #[test]
    fn switching_chats_restores_unicode_draft_selection_and_reply() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                let first = crate::view::tests::room();
                let mut second = first.clone();
                second.id = "!two:example.org".into();
                v.current = Some(first.clone());
                v.reply = Some("$reply".into());
                let text = "Привет 👋\nвторая строка";
                let emoji = "Привет ".len().."Привет 👋".len();
                v.draft.update(cx, |f, cx| {
                    f.set_value(text, w, cx);
                    f.set_selected_range_with_direction(emoji.clone(), true, cx);
                });
                v.drafts.insert(
                    second.id.clone(),
                    crate::Draft {
                        text: "два".into(),
                        ..Default::default()
                    },
                );
                v.switch_draft(&second.id, w, cx);
                assert!(v.reply.is_none());
                assert_eq!(v.draft.read(cx).cursor(), "два".len());
                v.current = Some(second.clone());
                v.draft.update(cx, |f, cx| f.set_selected_range(2..2, cx));
                v.switch_draft(&first.id, w, cx);
                assert_eq!(v.draft.read(cx).value().as_ref(), text);
                assert_eq!(v.draft.read(cx).selected_range(), emoji);
                assert!(v.draft.read(cx).is_selection_reversed());
                assert_eq!(v.reply.as_deref(), Some("$reply"));
                v.current = Some(first);
                v.switch_draft(&second.id, w, cx);
                assert_eq!(v.draft.read(cx).cursor(), 2);
            });
        });
    }

    #[test]
    fn mention_from_menu_is_undoable_and_leaves_the_cursor_after_the_name() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.show(crate::scroll::tests::page(0..1, false));
            v.draft.update(cx, |f, cx| f.focus(w, cx));
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.input("Привет", cx);
            w.right_click(("bubble", 0usize), cx);
            w.render_frame(cx);
            w.click(("mention", 0usize), cx);
            w.render_frame(cx);
            let text = "Привет @a:example.org ";
            assert_eq!(view.read(cx).draft.read(cx).value().as_ref(), text);
            assert_eq!(view.read(cx).draft.read(cx).cursor(), text.len());
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-z"
                } else {
                    "ctrl-z"
                },
                cx,
            );
            assert_eq!(view.read(cx).draft.read(cx).value().as_ref(), "Привет");
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-shift-z"
                } else {
                    "ctrl-y"
                },
                cx,
            );
            assert_eq!(view.read(cx).draft.read(cx).value().as_ref(), text);
        });
    }

    #[test]
    fn leaving_message_selection_resumes_typing() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.show(crate::scroll::tests::page(0..1, false));
            v
        });
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.toggle_post("$missing", w, cx);
                v.copy_posts(w, cx);
                assert!(v.selected_posts.contains("$missing"));
                v.end_selection(w, cx);
            });
            for action in ["escape", "cancel-selection", "copy-selection", "toggle"] {
                view.update(cx, |v, cx| v.toggle_post("$0", w, cx));
                w.render_frame(cx);
                match action {
                    "escape" => w.press("escape", cx),
                    "toggle" => w.click(("message-menu", 0usize), cx),
                    button => w.click(button, cx),
                }
                w.render_frame(cx);
                assert!(
                    view.read(cx).draft.read(cx).focus_handle(cx).is_focused(w),
                    "{action}"
                );
            }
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
            assert!(w.try_find("theme-choice").is_some());
            w.press("escape", cx);
            assert!(view.read(cx).panel == Panel::Account);
            w.render_frame(cx);
            w.click("notifications", cx);
            w.render_frame(cx);
            assert!(w.try_find("delivery-enabled").is_some());
            assert!(w.try_find("delivery-preview").is_some());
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

    #[test]
    fn local_echo_uses_transaction_identity_and_is_cleared_on_account_change() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.current = Some(crate::view::tests::room());
                let id = v.current.as_ref().unwrap().id.clone();
                for txn in ["a", "a", "b"] {
                    v.local_echo(&id, txn.into(), "same".into(), None);
                }
                v.local_echo("!other:test", "c".into(), "hidden".into(), None);
                assert_eq!(v.pending.len(), 2);
                v.rooms_loading = Some(7);
                v.clear_account(w, cx);
                assert!(v.pending.is_empty() && v.rooms_loading.is_none());
                v.local_echo(&id, "late".into(), "hidden".into(), None);
                assert!(v.pending.is_empty());
            })
        });
    }

    #[test]
    fn typing_with_large_chat_list_keeps_all_input() {
        use super::Chat;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.replace_rooms(
                (0..10000)
                    .map(|i| Chat {
                        id: format!("!{i}:test"),
                        ..crate::view::tests::room()
                    })
                    .collect(),
            );
            v.show(crate::scroll::page(0..10000, true));
            v.draft.update(cx, |input, cx| input.focus(w, cx));
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            let mut times = Vec::new();
            for _ in 0..40 {
                let start = std::time::Instant::now();
                w.input("я", cx);
                w.render_frame(cx);
                times.push(start.elapsed());
            }
            assert_eq!(
                view.read(cx).draft.read(cx).value().as_ref(),
                "я".repeat(40)
            );
            times.sort();
            eprintln!(
                "GPUI input and draw median={:?} p95={:?}",
                times[20], times[37]
            );
        });
    }
}
