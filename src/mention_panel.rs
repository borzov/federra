use super::*;
use element_native::{MentionOption, mention_query};

#[derive(Default)]
pub(super) struct Suggestions {
    task: Option<Task<()>>,
    options: Vec<MentionOption>,
    text: String,
    cursor: usize,
    selected: usize,
    just_accepted: Option<std::time::Instant>,
}

impl Messenger {
    pub(super) fn composer(&self) -> &Entity<TextareaState> {
        if let Some(t) = &self.thread {
            &t.input
        } else if let Some((_, input)) = &self.editing {
            input
        } else {
            &self.draft
        }
    }

    pub(super) fn apply_mention(&mut self, text: String, w: &mut Window, cx: &mut Context<Self>) {
        self.suggestions = Default::default();
        self.composer().update(cx, |field, cx| {
            let end = text.len();
            field.replace_all(text, w, cx);
            field.set_selected_range(end..end, cx);
            field.focus(w, cx);
        });
        self.composer_changed(cx);
    }

    pub(super) fn composer_changed(&mut self, cx: &mut Context<Self>) {
        self.suggestions = Default::default();
        if self.thread.is_some() {
            self.save_discussion(cx);
        } else if self.editing.is_none() {
            self.save_draft(cx);
        }
        cx.notify();
    }

    pub(super) fn suggest(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.suggestions.task = None;
        let (Some(s), Some(chat)) = (self.session.clone(), &self.current) else {
            self.suggestions.options.clear();
            cx.notify();
            return;
        };
        let input = self.composer().clone();
        let value = input.read(cx).value();
        let cursor = input.read(cx).cursor();
        if !input.read(cx).selected_range().is_empty() {
            self.suggestions.options.clear();
            cx.notify();
            return;
        }
        let Some(query) = mention_query(value[..cursor].to_owned()) else {
            self.suggestions.options.clear();
            cx.notify();
            return;
        };
        let text = value.to_string();
        // Keep matching options visible during debounce so typing @name never flickers.
        let lower_q = query.to_lowercase();
        self.suggestions.options.retain(|m| {
            lower_q.is_empty()
                || m.name.to_lowercase().contains(&lower_q)
                || m.id.to_lowercase().contains(&lower_q)
        });
        if !self.suggestions.options.is_empty() {
            self.suggestions.cursor = cursor;
            self.suggestions.text = text.clone();
            self.suggestions.selected = self
                .suggestions
                .selected
                .min(self.suggestions.options.len() - 1);
            cx.notify();
        }
        let id = chat.id.clone();
        let room = id.clone();
        let delay = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(120));
        self.suggestions.task = Some(cx.spawn_in(w, async move |this, cx| {
            delay.await;
            let options = cx
                .background_spawn(async move { s.mention_options(id, query) })
                .await;
            let _ = this.update_in(cx, |v, _, cx| {
                if v.composer() == &input
                    && input.read(cx).cursor() == cursor
                    && input.read(cx).value().as_ref() == text
                    && v.current.as_ref().map(|r| &r.id) == Some(&room)
                {
                    v.suggestions.cursor = cursor;
                    v.suggestions.selected = 0;
                    v.suggestions.options = options.unwrap_or_default();
                    v.suggestions.text = text;
                    cx.notify();
                }
            });
        }));
    }

    fn has_suggestions(&self, cx: &App) -> bool {
        let field = self.composer().read(cx);
        !self.suggestions.options.is_empty()
            && field.cursor() == self.suggestions.cursor
            && field.selected_range().is_empty()
            && field.value().as_ref() == self.suggestions.text
    }

    fn choose_mention(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.has_suggestions(cx) {
            return;
        }
        let Some(m) = self.suggestions.options.get(index) else {
            return;
        };
        let cursor = self.suggestions.cursor;
        let text = &self.suggestions.text;
        let Some(start) = text[..cursor].rfind('@') else {
            return;
        };
        let tail = &text[cursor..];
        let end = cursor
            + tail
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
                .map(char::len_utf8)
                .sum::<usize>();
        let end = end + usize::from(text[end..].starts_with(' '));
        let replacement = format!("{} ", m.id);
        self.composer().update(cx, |f, cx| {
            f.set_selected_range(start..end, cx);
            f.replace(replacement, w, cx);
            f.focus(w, cx);
        });
        self.composer_changed(cx);
    }

    pub(super) fn consume_mention_enter(&mut self) -> bool {
        self.suggestions
            .just_accepted
            .take()
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(120))
    }

    pub(super) fn mention_action(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.panel != Panel::Chats
            || self.connection == Some(Connection::Expired)
            || self.has_modal_overlay()
            || self.inline_recording()
            || !self.selected_posts.is_empty()
        {
            return false;
        }
        let field = self.composer().read(cx);
        if !field.focus_handle(cx).is_focused(w) || !field.selected_range().is_empty() {
            return false;
        }
        self.mention_key(key, w, cx)
    }

    pub(super) fn mention_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.has_suggestions(cx) {
            return false;
        }
        let s = &mut self.suggestions;
        let count = s.options.len();
        match key {
            "up" => s.selected = (s.selected + count - 1) % count,
            "down" => s.selected = (s.selected + 1) % count,
            "enter" | "tab" => {
                let i = s.selected;
                self.choose_mention(i, w, cx);
                if key == "enter" {
                    self.suggestions.just_accepted = Some(std::time::Instant::now());
                }
            }
            "escape" => self.suggestions = Default::default(),
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn suggestions(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.has_suggestions(cx) || self.panel != Panel::Chats {
            return None;
        }
        let caret = self.composer().read(cx).prepaint_caret_geometry()?;
        let pos = caret.cursor_bounds().origin;
        let panel = div()
            .id("mention-popup")
            .test_support()
            .occlude()
            .flex()
            .flex_col()
            .rounded(px(10.))
            .border_1()
            .border_color(appearance::surface_border())
            .shadow_lg()
            .w(px(272.))
            .p_1()
            .bg(tone(0xffffff))
            .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                v.suggestions = Default::default();
                cx.notify()
            }))
            .children(self.suggestions.options.iter().enumerate().map(|(i, m)| {
                let room_id = self
                    .current
                    .as_ref()
                    .map(|c| c.id.as_str())
                    .unwrap_or_default();
                let display = if m.name.is_empty() {
                    m.id.clone()
                } else {
                    m.name.clone()
                };
                div()
                    .id(("mention-suggestion", i))
                    .role(Role::Button)
                    .aria_selected(i == self.suggestions.selected)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .when(i == self.suggestions.selected, |d| d.bg(tone(0xe6f2ff)))
                    .hover(|d| d.bg(tone(0xeff4f9)))
                    .child(self.member_photo(room_id, &m.id, &display, 26., cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(display),
                            )
                            .when(!m.name.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(tone(0x536980))
                                        .truncate()
                                        .child(m.id.clone()),
                                )
                            }),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, _, w, cx| {
                            w.prevent_default();
                            cx.stop_propagation();
                            v.choose_mention(i, w, cx)
                        }),
                    )
            }));
        Some(deferred(
            anchored()
                .anchor(Anchor::BottomLeft)
                .position(point(
                    pos.x + px(8.),
                    pos.y + caret.scroll_offset().y - px(3.),
                ))
                .snap_to_window_with_margin(px(6.))
                .child(panel),
        ))
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{MentionOption, Messenger};
    use gpui_kit::{TestAppContext, test::TestWindowExt};
    #[test]
    fn completion_at_caret_keeps_the_rest_of_the_message() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.draft.update(cx, |field, cx| {
                field.set_value("До @an после", w, cx);
                let pos = "До @an".len();
                field.set_selected_range(pos..pos, cx);
                field.focus(w, cx);
            });
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                v.suggestions.text = "До @an после".into();
                v.suggestions.cursor = "До @an".len();
                v.suggestions.options = vec![MentionOption {
                    name: "Anna".into(),
                    id: "@anna:test".into(),
                }];
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("mention-popup").is_some());
            w.press("enter", cx);
            assert_eq!(
                view.read(cx).draft.read(cx).value().as_ref(),
                "До @anna:test после"
            );
            assert_eq!(
                view.read(cx).draft.read(cx).cursor(),
                "До @anna:test ".len()
            );
        });
    }

    #[test]
    fn enter_on_mention_inserts_without_sending() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.draft.update(cx, |field, cx| {
                field.set_value("Привет @an", w, cx);
                let pos = "Привет @an".len();
                field.set_selected_range(pos..pos, cx);
                field.focus(w, cx);
            });
            v
        });
        let entered = std::rc::Rc::new(std::cell::Cell::new(0usize));
        cx.update(|w, cx| {
            let draft = view.read(cx).draft.clone();
            let flag = entered.clone();
            cx.subscribe(
                &draft,
                move |_, event: &gpui_kit::component::input::InputEvent, _| {
                    if matches!(
                        event,
                        gpui_kit::component::input::InputEvent::PressEnter { .. }
                    ) {
                        flag.set(flag.get() + 1);
                    }
                },
            )
            .detach();
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                v.suggestions.text = "Привет @an".into();
                v.suggestions.cursor = "Привет @an".len();
                v.suggestions.options = vec![
                    MentionOption {
                        id: "@alex:test".into(),
                        name: "Alex".into(),
                    },
                    MentionOption {
                        id: "@anna:test".into(),
                        name: "Anna".into(),
                    },
                ];
                cx.notify();
            });
            w.render_frame(cx);
            w.press("down", cx);
            w.press("enter", cx);
            assert_eq!(
                view.read(cx).draft.read(cx).value().as_ref(),
                "Привет @anna:test "
            );
            assert_eq!(
                entered.get(),
                0,
                "Enter on mention must not emit PressEnter"
            );
        });
    }
}
