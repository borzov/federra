use super::*;
use component::Sizable;
use element_native::QueueAction;
use gpui_kit::base::Disableable;

pub(super) fn menu_item(
    id: (&'static str, usize),
    icon: &'static [u8],
    label: impl Into<SharedString>,
) -> Button {
    let label = label.into();
    let danger = matches!(id.0, "delete" | "room-leave");
    Button::new(id)
        .ghost()
        .compact()
        .h(px(24.))
        .rounded(px(7.))
        .accessibility_label(label.clone())
        .child(
            appearance::menu_label()
                .flex()
                .items_center()
                .gap_2()
                .w_full()
                .text_color(tone(if danger { 0xc43749 } else { 0x18191c }))
                .child(
                    svg()
                        .data(icon)
                        .size(px(15.))
                        .flex_none()
                        .text_color(tone(if danger { 0xc43749 } else { 0x18191c })),
                )
                .child(div().truncate().child(label)),
        )
}

impl Messenger {
    pub(super) fn local_echo(
        &mut self,
        room: &str,
        id: String,
        body: String,
        thread_root: Option<String>,
    ) {
        if self.connection != Some(Connection::Expired)
            && self.current.as_ref().is_some_and(|chat| chat.id == room)
            && !self.pending.iter().any(|item| item.id == id)
        {
            self.pending.push(element_native::PendingMessage {
                id,
                body,
                failed: false,
                reason: None,
                thread_root,
            });
        }
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(session), Some(chat)) = (self.session.clone(), self.current.clone()) else {
            return;
        };
        let body = self.draft.read(cx).value();
        if !element_native::can_submit(&body, self.busy) {
            return;
        }
        self.clear_typing(cx);
        let sent = body.clone();
        let revision = self.draft_revision;
        let html = self.format_html(&self.draft, cx);
        let snapshot = html.clone();
        let echo = self.format_echo(&self.draft, cx);
        let target = self.reply.clone();
        let owner = session.clone();
        let room = chat.id.clone();
        let reply = self.reply.clone();
        self.run(
            window,
            cx,
            move || session.enqueue_message_rich(chat.id, body.to_string(), reply, html),
            move |view, txn, window, cx| {
                if !view
                    .session
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(s, &owner))
                    || view.current.as_ref().is_none_or(|c| c.id != room)
                {
                    return;
                }
                view.local_echo(&room, txn.clone(), echo.clone(), None);
                if revision == view.draft_revision
                    && element_native::submission_matches(
                        &sent,
                        target,
                        &view.draft.read(cx).value(),
                        view.reply.clone(),
                    )
                    && snapshot == view.format_html(&view.draft, cx)
                {
                    let source = view.motion.pill.get();
                    if source.size.width > px(0.) && view.scroll.is_following_tail() {
                        view.motion.outgoing = Some(motion::Outgoing::new(txn, echo, source));
                    }
                    view.formatting.forget(&view.draft);
                    view.reply = None;
                    view.draft
                        .update(cx, |field, cx| field.set_value("", window, cx));
                }
                view.save_draft(cx);
                view.refresh(window, cx);
            },
        );
    }

    pub(super) fn mention_button(
        &self,
        post: &Post,
        index: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let sender = post.sender.clone();
        let input = self.composer().clone();
        let label = tr::mention();
        let button = if self.thread.is_some() {
            Button::new(("mention", index))
                .compact()
                .ghost()
                .label(label)
        } else {
            menu_item(
                ("mention", index),
                include_bytes!("icons/at-sign.svg"),
                label,
            )
        };
        button.on_click(cx.listener(move |v, _, w, cx| {
            if v.busy || &input != v.composer() {
                return;
            }
            v.action_menu = None;
            let text =
                element_native::append_mention(input.read(cx).value().to_string(), sender.clone());
            v.apply_mention(text, w, cx);
        }))
    }

    pub(super) fn clear_selection_state(&mut self) {
        self.selected_posts.clear();
        self.last_selected = None;
        self.confirm_bulk_delete = false;
    }

    pub(super) fn toggle_post(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.toggle_post_with_range(id, false, w, cx);
    }

    pub(super) fn toggle_post_with_range(
        &mut self,
        id: &str,
        range: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inline_recording() {
            return;
        }
        self.action_menu = None;
        self.confirm_bulk_delete = false;
        base::TextSelection::clear(w, cx);
        let range_applied = if range
            && let Some(anchor) = self.last_selected.as_deref()
            && let Some(a) = self.posts.iter().position(|p| p.id == anchor)
            && let Some(b) = self.posts.iter().position(|p| p.id == id)
        {
            let (start, end) = if a <= b { (a, b) } else { (b, a) };
            for post in &self.posts[start..=end] {
                if post.system.is_none() && !post.undecrypted {
                    self.selected_posts.insert(post.id.clone());
                }
            }
            self.last_selected = Some(id.to_owned());
            true
        } else {
            false
        };
        if !range_applied {
            if !self.selected_posts.remove(id) {
                self.selected_posts.insert(id.to_owned());
                self.last_selected = Some(id.to_owned());
            } else if self.last_selected.as_deref() == Some(id) {
                self.last_selected = None;
            }
        }
        if self.selected_posts.is_empty() {
            self.last_selected = None;
            self.focus_composer(w, cx);
        } else {
            self.focus.focus(w, cx);
        }
        cx.notify();
    }

    pub(super) fn open_event_inspector(
        &mut self,
        event_id: String,
        show_source: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let (Some(session), Some(chat)) = (self.session.clone(), &self.current) else {
            return;
        };
        let room_id = chat.id.clone();
        self.clear_popups();
        self.run(
            w,
            cx,
            move || session.inspect_event(room_id, event_id),
            move |v, info, w, cx| {
                let default_source = show_source || info.versions.len() <= 1;
                v.inspected_event = Some((info, default_source));
                v.drawer_focus.focus(w, cx);
                cx.notify();
            },
        );
    }

    pub(super) fn end_selection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.clear_selection_state();
        self.focus_composer(w, cx);
        cx.notify();
    }

    pub(super) fn deletable_selection(&self) -> impl Iterator<Item = &Post> {
        self.posts.iter().filter(|p| {
            p.mine && p.system.is_none() && !p.undecrypted && self.selected_posts.contains(&p.id)
        })
    }

    pub(super) fn delete_selected_posts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (Some(session), Some(chat)) = (self.session.clone(), &self.current) else {
            return;
        };
        let ids: Vec<String> = self.deletable_selection().map(|p| p.id.clone()).collect();
        if ids.is_empty() {
            self.confirm_bulk_delete = false;
            cx.notify();
            return;
        }
        let room = chat.id.clone();
        self.confirm_bulk_delete = false;
        self.run(
            w,
            cx,
            move || {
                let mut deleted = Vec::with_capacity(ids.len());
                let mut last_err = None;
                for id in ids {
                    match session.delete_message(room.clone(), id.clone()) {
                        Ok(()) => deleted.push(id),
                        Err(err) => last_err = Some(err),
                    }
                }
                if deleted.is_empty()
                    && let Some(err) = last_err
                {
                    return Err(err);
                }
                Ok((deleted, last_err))
            },
            |v, (deleted, last_err), w, cx| {
                for id in &deleted {
                    if v.reply.as_ref() == Some(id) {
                        v.reply = None;
                        v.save_draft(cx);
                    }
                    v.selected_posts.remove(id);
                }
                if let Some(err) = last_err {
                    v.error = Some(err);
                    if v.selected_posts.is_empty() {
                        v.end_selection(w, cx);
                    }
                } else {
                    v.end_selection(w, cx);
                }
            },
        );
    }

    pub(super) fn copy_posts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let text = self
            .posts
            .iter()
            .filter(|p| !p.undecrypted && self.selected_posts.contains(&p.id))
            .map(crate::rich_text::displayed)
            .collect::<Vec<_>>()
            .join("\n");
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        if cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref()
            == Some(&text)
        {
            self.end_selection(w, cx);
        }
    }

    pub(super) fn selection_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let deletable_count = self.deletable_selection().count();
        let bar = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_wrap()
            .p_3()
            .bg(tone(0xffffff))
            .border_t_1()
            .border_color(tone(0xe6ecf2));
        if self.confirm_bulk_delete && deletable_count > 0 {
            return bar
                .child(
                    Button::new("cancel-bulk-delete")
                        .disabled(self.busy)
                        .label(crate::tr::cancel())
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.confirm_bulk_delete = false;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .text_sm()
                        .text_color(tone(0x18191c))
                        .child(format!(
                            "{} ({})",
                            crate::tr::delete_for_everyone(),
                            deletable_count
                        )),
                )
                .child(
                    Button::new("confirm-bulk-delete")
                        .danger()
                        .disabled(self.busy)
                        .label(format!("{} ({})", crate::tr::delete(), deletable_count))
                        .on_click(cx.listener(|v, _, w, cx| v.delete_selected_posts(w, cx))),
                );
        }
        let single_forward = (self.selected_posts.len() == 1)
            .then(|| {
                self.selected_posts
                    .iter()
                    .next()
                    .and_then(|id| self.posts.iter().find(|p| &p.id == id))
                    .filter(|p| p.forwardable || p.filename.is_some())
                    .map(|p| p.id.clone())
            })
            .flatten();
        let delete_label = if deletable_count < self.selected_posts.len() {
            format!("{} ({})", crate::tr::delete_own(), deletable_count)
        } else if deletable_count > 1 {
            format!("{} ({})", crate::tr::delete(), deletable_count)
        } else {
            crate::tr::delete().to_owned()
        };
        bar.child(
            Button::new("cancel-selection")
                .label(crate::tr::cancel())
                .on_click(cx.listener(|v, _, w, cx| v.end_selection(w, cx))),
        )
        .child(div().flex_1().child(format!(
            "{} {}",
            crate::tr::selected(),
            self.selected_posts.len()
        )))
        .child(
            Button::new("delete-selection")
                .danger()
                .disabled(self.busy || deletable_count == 0)
                .tooltip(crate::tr::delete_my_messages())
                .label(delete_label)
                .on_click(cx.listener(|v, _, _, cx| {
                    v.confirm_bulk_delete = true;
                    cx.notify();
                })),
        )
        .when_some(single_forward, |d, id| {
            d.child(
                Button::new("forward-selection")
                    .label(crate::tr::forward())
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.clear_selection_state();
                        v.start_forward(&id, w, cx);
                    })),
            )
        })
        .child(
            Button::new("copy-selection")
                .primary()
                .label(crate::tr::copy())
                .on_click(cx.listener(|v, _, w, cx| v.copy_posts(w, cx))),
        )
    }

    pub(super) fn draft_warning(&self, cx: &Context<Self>) -> Option<Div> {
        self.session.as_ref()?.draft_write_failed().then(|| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .p_2()
                .bg(tone(0xffede9))
                .text_color(tone(0xa93324))
                .child(tr::could_not_save_your_draft_on_this())
                .child(
                    Button::new("retry-drafts")
                        .compact()
                        .label(tr::retry())
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(session) = &v.session
                                && let Err(error) = session.retry_drafts()
                            {
                                v.error = Some(error);
                                cx.notify();
                            }
                        })),
                )
        })
    }

    pub(super) fn editor(&self, cx: &Context<Self>) -> AnyElement {
        let row = div()
            .id("composer-row")
            .test_support()
            .flex()
            .flex_none()
            .gap_2()
            .items_end()
            .px(px(12.))
            .py(px(8.))
            .bg(tone(0xffffff))
            .border_t_1()
            .border_color(tone(0xe6ecf2));
        let Some((edit_id, input)) = &self.editing else {
            let pill = self.motion.pill.clone();
            return row
                .capture_action(cx.listener(|v, _: &component::input::MoveUp, w, cx| {
                    if v.panel == Panel::Chats
                        && !v.has_modal_overlay()
                        && v.action_menu.is_none()
                        && v.reply.is_none()
                        && !v.busy
                        && v.draft.read(cx).focus_handle(cx).is_focused(w)
                        && v.draft.read(cx).value().is_empty()
                        && let Some(post) = v
                            .posts
                            .iter()
                            .rev()
                            .find(|p| p.mine && p.editable && p.thread_root.is_none())
                    {
                        v.begin_edit(post.id.clone(), post.body.clone(), w, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(self.attachment_menu())
                .child(
                    div()
                        .id("composer-pill")
                        .relative()
                        .child(
                            canvas(move |bounds, _, _| pill.set(bounds), |_, _, _, _| ())
                                .absolute()
                                .inset_0(),
                        )
                        .when_some(self.motion.outgoing.as_ref(), |d, send| {
                            let extra = (send.source.size.height - px(32.)).max(px(0.));
                            d.min_h(px(32.) + extra * (1. - send.rise))
                        })
                        .track_focus(&self.draft.read(cx).focus_handle(cx))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_end()
                        .gap_1()
                        .rounded(px(16.))
                        .border_1()
                        .border_color(tone(0xe4e9ef))
                        .in_focus(|d| d.border_color(tone(0x2484e8)))
                        .bg(tone(0xf7f7f8))
                        .pl_2()
                        .pr_1()
                        .child(
                            div().flex_1().min_w_0().child(
                                format_ui::field(&self.draft, cx)
                                    .text_size(rems(1.))
                                    .appearance(false)
                                    .aria_label(crate::tr::message())
                                    .w_full(),
                            ),
                        )
                        .child(
                            div().pb(px(3.)).flex_none().child(
                                view::tool(
                                    "composer-emoji",
                                    include_bytes!("icons/smile.svg"),
                                    tr::insert_emoji(),
                                )
                                .when(self.emoji_picker, |b| b.bg(tone(0xe6f2ff)))
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        let open = !v.emoji_picker;
                                        v.clear_popups();
                                        v.emoji_picker = open;
                                        cx.notify();
                                    },
                                )),
                            ),
                        ),
                )
                .child({
                    let mic = self.draft.read(cx).value().trim().is_empty();
                    let (id, label) = if mic {
                        ("record", tr::record_voice_message())
                    } else {
                        ("send", tr::send())
                    };
                    let send = self.motion.send;
                    let icon = |data: &'static [u8], opacity: f32, sending: bool| {
                        let size = 17.25 * (0.75 + 0.25 * opacity);
                        let inset = (32. - size) / 2.;
                        svg()
                            .data(data)
                            .absolute()
                            .top(px(inset))
                            .left(px(inset + if sending { 1. } else { 0. }))
                            .size(px(size))
                            .opacity(opacity)
                            .text_color(if !sending {
                                tone(0x536980)
                            } else {
                                rgb(0xffffff)
                            })
                    };
                    Button::new(id)
                        .ghost()
                        .compact()
                        .with_size(px(23.))
                        .size(px(32.))
                        .p_0()
                        .rounded_full()
                        .disabled(self.busy)
                        .accessibility_label(label)
                        .tooltip(label)
                        .child(
                            div()
                                .relative()
                                .size(px(32.))
                                .rounded_full()
                                .bg(tone(0xe6ecf2).blend(tone(0x0064ce).alpha(send)))
                                .hover(|d| d.bg(tone(0xe4e9ef).blend(tone(0x0057ad).alpha(send))))
                                .when(send < 1., |d| {
                                    d.child(icon(include_bytes!("icons/mic.svg"), 1. - send, false))
                                })
                                .when(send > 0., |d| {
                                    d.child(icon(
                                        include_bytes!("icons/send-horizontal.svg"),
                                        send,
                                        true,
                                    ))
                                }),
                        )
                        .on_click(cx.listener(
                            move |v, _, w, cx| {
                                if mic { v.record(w, cx) } else { v.send(w, cx) }
                            },
                        ))
                })
                .into_any_element();
        };
        let original = self
            .posts
            .iter()
            .find(|p| &p.id == edit_id)
            .map(|p| p.body.clone())
            .unwrap_or_default();
        let current_val = input.read(cx).value();
        let can_save =
            !self.busy && !current_val.trim().is_empty() && current_val.as_ref() != original;
        div()
            .flex()
            .flex_col()
            .flex_none()
            .bg(tone(0xffffff))
            .border_t_1()
            .border_color(tone(0xe6ecf2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px(px(12.))
                    .pt(px(6.))
                    .child(
                        svg()
                            .data(include_bytes!("icons/pencil.svg"))
                            .size(px(14.))
                            .flex_none()
                            .text_color(tone(0x146fc8)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .border_l(px(2.))
                            .border_color(tone(0x2484e8))
                            .pl_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tone(0x146fc8))
                                    .child(crate::tr::edit_message()),
                            )
                            .when(!original.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(tone(0x536980))
                                        .truncate()
                                        .child(original),
                                )
                            }),
                    )
                    .child(
                        view::tool(
                            "cancel-edit",
                            include_bytes!("icons/x.svg"),
                            crate::tr::cancel(),
                        )
                        .on_click(cx.listener(|v, _, w, cx| {
                            if !v.busy {
                                v.editing = None;
                                v.focus_composer(w, cx);
                                cx.notify();
                            }
                        })),
                    ),
            )
            .child(
                row.border_t_0()
                    .child(
                        div()
                            .id("edit-pill")
                            .track_focus(&input.read(cx).focus_handle(cx))
                            .flex_1()
                            .min_w_0()
                            .rounded(px(16.))
                            .border_1()
                            .border_color(tone(0x2484e8))
                            .bg(tone(0xf7f7f8))
                            .px_2()
                            .child(
                                format_ui::field(input, cx)
                                    .text_size(rems(1.))
                                    .appearance(false)
                                    .aria_label(crate::tr::edit_message())
                                    .w_full(),
                            ),
                    )
                    .child(
                        Button::new("save-edit")
                            .primary()
                            .compact()
                            .size(px(32.))
                            .p_0()
                            .rounded_full()
                            .disabled(!can_save)
                            .accessibility_label(crate::tr::save())
                            .tooltip(crate::tr::save())
                            .child(
                                svg()
                                    .data(include_bytes!("icons/check.svg"))
                                    .size(px(16.))
                                    .text_color(rgb(0xffffff)),
                            )
                            .on_click(cx.listener(|v, _, w, cx| {
                                v.save_edit(w, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn begin_edit(
        &mut self,
        edit: String,
        text: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let input = cx
            .new(|cx| Self::message_input(w, cx).submit_on_enter(!self.appearance.modified_enter));
        let runs = self
            .posts
            .iter()
            .find(|p| p.id == edit)
            .map(|p| p.spans.clone())
            .unwrap_or_default();
        let text = if runs.is_empty() {
            text
        } else {
            runs.iter().map(|r| r.text.as_str()).collect()
        };
        input.update(cx, |field, cx| {
            let end = text.len();
            field.set_value(text, w, cx);
            field.set_selected_range(end..end, cx);
            field.focus(w, cx);
        });
        self.set_runs(&input, runs, cx);
        self.action_menu = None;
        self.pending_delete = None;
        Self::watch_format(&input, cx);
        cx.subscribe_in(&input, w, |view, source, event: &InputEvent, w, cx| {
            if view.appearance.sends(event)
                && view.panel == Panel::Chats
                && view
                    .editing
                    .as_ref()
                    .is_some_and(|(_, field)| field == source)
            {
                if view.consume_mention_enter() {
                    return;
                }
                view.save_edit(w, cx);
            }
            if matches!(event, InputEvent::Change) {
                view.sync_format(source, w, cx);
                view.suggest(w, cx);
            }
        })
        .detach();
        self.editing = Some((edit, input));
        cx.notify();
    }

    fn save_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some((id, input)), Some(chat), Some(session)) =
            (&self.editing, &self.current, self.session.clone())
        else {
            return;
        };
        let (room, event, body) = (
            chat.id.clone(),
            id.clone(),
            input.read(cx).value().to_string(),
        );
        if !element_native::can_submit(&body, self.busy) {
            return;
        }
        let snapshot = (room.clone(), event.clone(), body.clone(), session.clone());
        let html = self.format_html(input, cx);
        let original = html.clone();
        self.run(
            w,
            cx,
            move || session.edit_message_rich(room, event, body, html),
            move |v, _, w, cx| {
                let (room, event, body, owner) = snapshot;
                if !v.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, &owner))
                    || v.current.as_ref().is_none_or(|c| c.id != room)
                    || !v.editing.as_ref().is_some_and(|(id, input)| {
                        original == v.format_html(input, cx)
                            && element_native::submission_matches(
                                &body,
                                Some(event),
                                &input.read(cx).value(),
                                Some(id.clone()),
                            )
                    })
                {
                    return;
                }
                v.editing = None;
                v.focus_composer(w, cx);
                v.refresh(w, cx);
            },
        );
    }

    pub(super) fn save_draft(&mut self, cx: &mut Context<Self>) {
        self.draft_revision += 1;
        if let (Some(session), Some(chat)) = (&self.session, &self.current)
            && let Err(error) = session.save_draft_rich(
                chat.id.clone(),
                self.draft.read(cx).value().to_string(),
                self.reply.clone(),
                self.document(&self.draft, cx).draft_html(),
            )
        {
            self.error = Some(error);
            cx.notify();
        }
    }

    fn change_pending(
        &mut self,
        transaction: String,
        action: QueueAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(session), Some(chat)) = (self.session.clone(), &self.current) else {
            return;
        };
        if matches!(action, QueueAction::Cancel)
            && self
                .motion
                .outgoing
                .as_ref()
                .is_some_and(|s| s.id == transaction)
        {
            self.motion.outgoing = None;
        }
        let room = chat.id.clone();
        self.run(
            w,
            cx,
            move || session.change_pending(room, transaction, action),
            |v, _, w, cx| v.refresh(w, cx),
        );
    }

    pub(super) fn pending_messages(&self, cx: &Context<Self>) -> impl IntoElement {
        let pending = self.pending.iter().filter(|item| {
            self.thread
                .as_ref()
                .is_none_or(|t| item.thread_root.as_ref() == Some(&t.root))
        });
        div()
            .id("outbox")
            .max_h(px(144.))
            .overflow_y_scroll()
            .children(pending.enumerate().map(|(i, item)| {
                let cancel = item.id.clone();
                let retry = cancel.clone();
                let mut row = div().flex().gap_2().items_center().px(px(10.)).pt(px(5.));
                if item.failed || item.thread_root.is_some() {
                    let label = if item.failed {
                        tr::not_sent()
                    } else {
                        tr::queued()
                    };
                    let thread = if item.thread_root.is_some() {
                        tr::thread()
                    } else {
                        ""
                    };
                    row = row
                        .bg(tone(0xeff6ff))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .when_some(item.reason.clone(), |d, reason| {
                                    d.child(
                                        div().text_sm().text_color(tone(0xa93324)).child(reason),
                                    )
                                })
                                .child(
                                    div()
                                        .truncate()
                                        .child(format!("{label} · {thread}{}", item.body)),
                                ),
                        )
                        .when(item.failed, |row| {
                            row.child(
                                Button::new(("retry-send", i))
                                    .compact()
                                    .label(tr::retry())
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.change_pending(retry.clone(), QueueAction::Retry, w, cx)
                                    })),
                            )
                        });
                } else {
                    let inline = !item.body.contains('\n');
                    let (bg, fg) = self.appearance.bubble_colors(true);
                    let clock = self
                        .message_status(appearance::dark_fill(bg), inline)
                        .when(inline, |d| d.min_w(px(54.)))
                        .child(
                            svg()
                                .data(include_bytes!("icons/clock.svg"))
                                .size(px(16.))
                                .text_color(fg),
                        );
                    let text = div().line_clamp(5).child(item.body.clone());
                    let bubble = self
                        .bubble(true, false, false, true)
                        .when_some(
                            self.motion.outgoing.as_ref().filter(|s| s.id == item.id),
                            |d, send| send.destination(d),
                        )
                        .id(("pending-bubble", i))
                        .test_support()
                        .aria_label(format!("{} · {}", tr::queued(), item.body))
                        .child(if inline {
                            Self::inline_text(text, clock)
                        } else {
                            div().child(text).child(clock)
                        });
                    row = row.flex_row_reverse().child(bubble);
                }
                let send = self.motion.outgoing.as_ref().filter(|s| s.id == item.id);
                let button = Button::new(("cancel-send", i))
                    .compact()
                    .label(crate::tr::cancel_action())
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.change_pending(cancel.clone(), QueueAction::Cancel, w, cx)
                    }));
                row.child(
                    div()
                        .when_some(send, |d, send| {
                            d.opacity(send.landed())
                                .hover(|d| d.opacity(1.))
                                .in_focus(|d| d.opacity(1.))
                        })
                        .child(button),
                )
            }))
    }

    pub(super) fn can_reply(&self) -> bool {
        self.editing.is_none() && self.poll_draft.is_none() && self.selected_posts.is_empty()
    }

    pub(super) fn reply_to(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.can_reply() {
            return;
        }
        let Some(post) = self.posts.iter().find(|p| p.id == id) else {
            return;
        };
        self.action_menu = None;
        if let Some(root) = &post.thread_root {
            return self.open_discussion(root.clone(), Some(id.to_owned()), w, cx);
        }
        self.reply = Some(id.to_owned());
        self.save_draft(cx);
        self.draft.update(cx, |field, cx| field.focus(w, cx));
        cx.notify();
    }

    pub(super) fn message_actions(&self, post: &Post, index: usize, cx: &Context<Self>) -> Div {
        let id = post.id.clone();
        let row = div().flex().flex_col().gap(px(2.));
        if self.editing.is_some() {
            return row;
        }
        if self.pending_delete.as_ref() == Some(&id) {
            return row
                .p_1()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tone(0x18191c))
                        .child(crate::tr::delete_for_everyone()),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new(("cancel-delete", index))
                                .compact()
                                .disabled(self.busy)
                                .label(crate::tr::cancel())
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.pending_delete = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new(("confirm-delete", index))
                                .compact()
                                .danger()
                                .disabled(self.busy)
                                .label(crate::tr::delete())
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if v.busy || v.pending_delete.as_ref() != Some(&id) {
                                        return;
                                    }
                                    let (Some(session), Some(chat)) =
                                        (v.session.clone(), &v.current)
                                    else {
                                        return;
                                    };
                                    let room = chat.id.clone();
                                    let target = id.clone();
                                    v.pending_delete = None;
                                    v.action_menu = None;
                                    v.run(
                                        w,
                                        cx,
                                        move || {
                                            session.delete_message(room, target.clone())?;
                                            Ok(target)
                                        },
                                        |v, deleted, _, cx| {
                                            if v.reply.as_ref() == Some(&deleted) {
                                                v.reply = None;
                                                v.save_draft(cx);
                                            }
                                        },
                                    );
                                })),
                        ),
                );
        }
        let mut row = row.when(self.quick_allowed(post), |d| {
            d.child(self.quick_reactions(post, cx))
                .child(drawer::separator().my(px(2.)))
        });
        let mut group = 0;
        for entry in self.message_items(post) {
            if group != 0 && group != entry.group {
                row = row.child(drawer::separator().my(px(2.)));
            }
            group = entry.group;
            let command = self.message_command(
                post,
                entry.key,
                self.action_menu.as_ref().map(|m| m.1).unwrap_or_default(),
            );
            row = row.child(
                menu_item((entry.key, index), entry.icon, entry.label)
                    .on_click(cx.listener(move |v, _, w, cx| v.message_action(&command, w, cx))),
            );
        }
        row
    }
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = messenger, no_json)]
pub(super) struct MessageCommand {
    account: u64,
    room: Option<String>,
    event: String,
    key: &'static str,
    position: Point<Pixels>,
    reaction: Option<String>,
}

struct MessageItem {
    group: u8,
    key: &'static str,
    icon: &'static [u8],
    label: String,
    run: fn(&mut Messenger, Post, &mut Window, &mut Context<Messenger>),
}

impl Messenger {
    fn quick_allowed(&self, post: &Post) -> bool {
        !post.undecrypted && self.selected_posts.is_empty()
    }

    fn message_command(
        &self,
        post: &Post,
        key: &'static str,
        position: Point<Pixels>,
    ) -> MessageCommand {
        MessageCommand {
            account: self.account_epoch,
            room: self.current.as_ref().map(|r| r.id.clone()),
            event: post.id.clone(),
            key,
            position,
            reaction: None,
        }
    }

    pub(super) fn open_message_menu(
        &mut self,
        id: &str,
        position: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(not(target_os = "macos"))]
        let _ = w;
        #[cfg(target_os = "macos")]
        if !cfg!(test)
            && let Some(popup) = federra_macos_menu::Popup::for_window(w)
        {
            if self.editing.is_some() || self.privacy.locked {
                return;
            }
            self.clear_popups();
            let Some(post) = self.posts.iter().find(|p| p.id == id) else {
                return;
            };
            let items = self.native_commands(post, position);
            cx.spawn_in(w, async move |this, cx| {
                let cmd = popup.show(
                    items,
                    tr::choose_reaction(),
                    f32::from(position.x).into(),
                    f32::from(position.y).into(),
                );
                let _ = this.update_in(cx, |v, w, cx| {
                    w.refresh();
                    if let Some(cmd) = cmd {
                        v.message_action(&cmd, w, cx);
                    }
                });
            })
            .detach();
            return;
        }
        self.show_actions(id, position, cx);
    }

    #[cfg(target_os = "macos")]
    fn native_commands(
        &self,
        post: &Post,
        position: Point<Pixels>,
    ) -> Vec<federra_macos_menu::Item<MessageCommand>> {
        use federra_macos_menu::{Icon, Item};
        let mut items = Vec::new();
        if self.quick_allowed(post) {
            for key in element_native::reaction_choices() {
                let mine = post.reactions.iter().any(|r| r.key == key && r.mine);
                let mut action = self.message_command(post, "react", position);
                action.reaction = Some(key.clone());
                items.push(Item {
                    title: if mine {
                        tr::remove_reaction_key(&key)
                    } else {
                        tr::react_with_key(&key)
                    },
                    icon: Icon::Emoji(key),
                    checked: mine,
                    group: 0,
                    action,
                });
            }
            items.push(Item {
                title: tr::more_reactions().into(),
                icon: Icon::More,
                checked: false,
                group: 0,
                action: self.message_command(post, "picker", position),
            });
        }
        items.extend(self.message_items(post).into_iter().map(|entry| Item {
            title: entry.label,
            icon: Icon::Svg(entry.icon),
            checked: false,
            group: entry.group,
            action: self.message_command(post, entry.key, position),
        }));
        items
    }

    pub(super) fn message_action(
        &mut self,
        cmd: &MessageCommand,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.account_epoch != cmd.account
            || self.current.as_ref().map(|r| &r.id) != cmd.room.as_ref()
            || self.privacy.locked
            || self.editing.is_some()
            || self.panel != Panel::Chats
            || self.has_modal_overlay()
        {
            return;
        }
        let Some(post) = self
            .posts
            .iter()
            .find(|p| p.id == cmd.event && p.system.is_none())
        else {
            return;
        };
        if self.quick_allowed(post) && matches!(cmd.key, "react" | "picker") {
            if let Some(key) = &cmd.reaction {
                let mine = post.reactions.iter().any(|r| r.key == *key && r.mine);
                self.toggle_reaction(cmd.event.clone(), key.clone(), mine, w, cx);
            } else {
                self.reaction_target = Some(cmd.event.clone());
                cx.notify();
            }
            return;
        }
        // Re-evaluate the available actions after sync, redaction or a permissions change.
        let Some(entry) = self
            .message_items(post)
            .into_iter()
            .find(|e| e.key == cmd.key)
        else {
            return;
        };
        let post = post.clone();
        self.action_menu = None;
        (entry.run)(self, post, w, cx);
        if self.pending_delete.as_ref() == Some(&cmd.event) {
            self.action_menu = Some((cmd.event.clone(), cmd.position));
        }
        cx.notify();
    }

    fn message_items(&self, post: &Post) -> Vec<MessageItem> {
        let mut items = Vec::new();
        macro_rules! item {
            ($group:literal,$key:literal,$icon:literal,$label:expr,$run:expr) => {
                items.push(MessageItem {
                    group: $group,
                    key: $key,
                    icon: include_bytes!(concat!("icons/", $icon, ".svg")),
                    label: $label.into(),
                    run: $run,
                })
            };
        }
        if self.can_reply() {
            item!(1, "reply", "reply", tr::reply(), |v, p, w, cx| v
                .reply_to(&p.id, w, cx));
        }
        let thread = if post.thread_root.is_some() {
            tr::go_to_thread().to_owned()
        } else if post.thread_unread > 0 {
            tr::thread_new(post.thread_unread)
        } else if post.thread_replies > 0 {
            tr::thread_reply_count(post.thread_replies)
        } else {
            tr::thread_title().to_owned()
        };
        item!(1, "thread", "messages-square", thread, |v, p, w, cx| v
            .open_discussion(p.thread_root.unwrap_or(p.id), None, w, cx));
        if post.mine && post.editable {
            item!(1, "edit", "pencil", tr::edit(), |v, p, w, cx| v
                .begin_edit(p.id, p.body, w, cx));
        }
        if self.pins.allowed {
            item!(
                1,
                "pin",
                "pin",
                if post.pinned { tr::unpin() } else { tr::pin() },
                |v, p, _, _| v.pins.confirm = Some((p.id, !p.pinned))
            );
        }
        if !post.undecrypted {
            item!(2, "copy", "copy", tr::copy(), |v, p, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(crate::rich_text::displayed(&p)));
                v.mark_copied("toast-copy", cx);
            });
        }
        if post.forwardable || post.filename.is_some() {
            item!(2, "forward", "forward", tr::forward(), |v, p, w, cx| v
                .start_forward(&p.id, w, cx));
        }
        if !post.undecrypted {
            item!(2, "select", "circle-check", tr::select(), |v, p, w, cx| v
                .toggle_post(&p.id, w, cx));
        }
        if let Some(point) = &post.coordinates {
            item!(2, "map", "map-pin", tr::map_point(point), |_, p, _, cx| {
                if let Some(point) = p.coordinates {
                    cx.open_url(&format!(
                        "https://www.google.com/maps/search/?api=1&query={point}"
                    ));
                }
            });
        }
        if post.filename.is_some() {
            if let Some(kind) = post
                .media
                .filter(|k| *k != element_native::MediaKind::Document)
            {
                let (icon, label) = self.preview_label(post, kind);
                items.push(MessageItem {
                    group: 2,
                    key: "preview",
                    icon,
                    label: label.into(),
                    run: |v, p, w, cx| {
                        if let Some(kind) = p.media {
                            v.open_media(p.id, kind, w, cx)
                        }
                    },
                });
            }
            item!(
                2,
                "export",
                "download",
                tr::save_as(),
                |v, p, w, cx| if let Some(name) = p.filename {
                    v.export_file(p.id, &name, w, cx)
                }
            );
        }
        if !post.mine {
            if !self.current.as_ref().is_some_and(|c| c.direct) {
                item!(3, "mention", "at-sign", tr::mention(), |v, p, w, cx| {
                    if !v.busy {
                        let text = element_native::append_mention(
                            v.composer().read(cx).value().to_string(),
                            p.sender,
                        );
                        v.apply_mention(text, w, cx);
                    }
                });
            }
            item!(
                3,
                "message-info",
                "message-circle",
                tr::message_details(),
                |v, p, w, cx| {
                    if let Some(chat) = &v.current {
                        v.manage(
                            element_native::Manage::Message {
                                id: chat.id.clone(),
                                event: p.id,
                                user: p.sender,
                            },
                            String::new(),
                            w,
                            cx,
                        );
                    }
                }
            );
        }
        if post.edited && !post.undecrypted {
            item!(
                3,
                "edit-history",
                "clock",
                tr::edit_history(),
                |v, p, w, cx| v.open_event_inspector(p.id, false, w, cx)
            );
        }
        item!(
            3,
            "view-source",
            "file-text",
            tr::view_source(),
            |v, p, w, cx| v.open_event_inspector(p.id, true, w, cx)
        );
        if post.mine {
            item!(
                4,
                "delete",
                "trash-2",
                tr::delete(),
                |v, p, _, _| if !v.busy {
                    v.pending_delete = Some(p.id)
                }
            );
        }
        items
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::Messenger;
    use gpui_kit::Point;
    #[test]
    fn retyping_the_submitted_text_changes_the_snapshot() {
        use gpui_kit::test::TestWindowExt;
        let mut app = gpui_kit::TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.draft.update(cx, |field, cx| field.focus(w, cx));
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.input("A", cx);
        });
        let sent = cx.update(|_, cx| view.read(cx).draft_revision);
        for text in ["B", "A"] {
            cx.update(|w, cx| {
                let input = view.read(cx).draft.clone();
                input.update(cx, |field, cx| field.set_selected_range(0..1, cx));
                w.input(text, cx);
            });
        }
        cx.update(|_, cx| {
            assert_eq!(view.read(cx).draft.read(cx).value().as_ref(), "A");
            assert_ne!(view.read(cx).draft_revision, sent);
        });
    }

    #[test]
    fn message_command_rechecks_the_active_account_and_target() {
        use gpui_kit::TestAppContext;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.current = Some(crate::view::tests::room());
                v.show(crate::scroll::page(0..2, false));
                #[cfg(target_os = "macos")]
                {
                    v.posts[1].reactions.push(element_native::Reaction {
                        key: "👍".into(),
                        count: 1,
                        mine: true,
                    });
                    let items = v.native_commands(&v.posts[1], Point::default());
                    assert_eq!(
                        items
                            .iter()
                            .filter(|item| item.action.key == "react")
                            .count(),
                        6
                    );
                    assert_eq!(items[0].action.reaction.as_deref(), Some("👍"));
                    assert!(items[0].checked);
                    assert_eq!(items[6].action.key, "picker");
                    assert_eq!(items[6].title, crate::tr::more_reactions());
                    v.posts[1].undecrypted = true;
                    assert!(
                        v.native_commands(&v.posts[1], Point::default())
                            .iter()
                            .all(|i| !matches!(i.action.key, "react" | "picker"))
                    );
                    v.posts[1].undecrypted = false;
                }
                let cmd = v.message_command(&v.posts[1], "picker", Point::default());
                v.account_epoch += 1;
                v.message_action(&cmd, w, cx);
                assert!(v.reaction_target.is_none());
                let cmd = v.message_command(&v.posts[1], "picker", Point::default());
                v.posts[1].undecrypted = true;
                v.message_action(&cmd, w, cx);
                assert!(v.reaction_target.is_none());
                v.posts[1].undecrypted = false;
                v.message_action(&cmd, w, cx);
                assert_eq!(v.reaction_target.as_deref(), Some("$1"));
            })
        });
    }
}
