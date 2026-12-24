use super::*;

pub(super) struct Discussion {
    pub room: String,
    pub root: String,
    pub(super) posts: Vec<Post>,
    pub input: Entity<TextareaState>,
    reply: Option<String>,
    list: ListState,
    has_older: bool,
    loading: bool,
}

impl Discussion {
    pub fn update(&mut self, posts: Vec<Post>) {
        scroll::update_items(&self.list, &self.posts, false, &posts, false);
        self.posts = posts;
    }
}

impl Messenger {
    pub(super) fn open_discussion(
        &mut self,
        root: String,
        reply: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(s), Some(c)) = (self.session.clone(), &self.current) else {
            return;
        };
        let room = c.id.clone();
        let (id, source) = (room.clone(), root.clone());
        self.run(
            w,
            cx,
            move || {
                let posts = s.thread_history(id.clone(), source.clone())?;
                let draft = s.thread_draft(id, source)?;
                Ok((posts, draft))
            },
            move |v, (posts, draft), w, cx| {
                if v.current.as_ref().map(|c| &c.id) != Some(&room) {
                    return;
                }
                let input = cx.new(|cx| {
                    Self::message_input(w, cx)
                        .submit_on_enter(!v.appearance.modified_enter)
                        .placeholder(crate::tr("Сообщение в ветке", "Message in thread"))
                });
                let reply = reply.or_else(|| draft.as_ref().and_then(|d| d.reply.clone()));
                let html = draft.as_ref().and_then(|d| d.html.clone());
                input.update(cx, |field, cx| {
                    if let Some(draft) = draft {
                        field.set_value(draft.text, w, cx);
                    }
                    field.focus(w, cx);
                });
                v.restore_format(&input, html.as_deref(), cx);
                Self::watch_format(&input, cx);
                cx.subscribe_in(&input, w, |view, source, event: &InputEvent, w, cx| {
                    if !view.thread.as_ref().is_some_and(|t| t.input == *source) {
                        return;
                    }
                    match event {
                        _ if view.appearance.sends(event) => view.send_discussion(w, cx),
                        InputEvent::Change => {
                            view.sync_format(source, w, cx);
                            view.save_discussion(cx);
                            view.suggest(w, cx);
                        }
                        _ => {}
                    }
                })
                .detach();
                let mut t = Discussion {
                    room,
                    root,
                    posts: Vec::new(),
                    input,
                    reply,
                    list: scroll::new(),
                    has_older: true,
                    loading: false,
                };
                t.update(posts);
                v.thread = Some(t);
                v.save_discussion(cx);
                v.refresh(w, cx);
            },
        );
    }

    fn older_replies(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), Some(t)) = (self.session.clone(), &mut self.thread) else {
            return;
        };
        if t.loading || !t.has_older {
            return;
        }
        let (room, root, input) = (t.room.clone(), t.root.clone(), t.input.clone());
        t.loading = true;
        self.error = None;
        cx.notify();
        let task = cx.background_spawn(async move { s.load_older_replies(room, root) });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |view, w, cx| {
                let Some(t) = view.thread.as_mut().filter(|t| t.input == input) else {
                    return;
                };
                t.loading = false;
                match result {
                    Ok(more) => {
                        t.has_older = more;
                        view.refresh(w, cx);
                    }
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn save_discussion(&mut self, cx: &mut Context<Self>) {
        if let (Some(t), Some(s)) = (&self.thread, &self.session)
            && let Err(e) = s.save_thread_draft_rich(
                t.room.clone(),
                t.root.clone(),
                t.input.read(cx).value().to_string(),
                t.reply.clone(),
                self.document(&t.input, cx).draft_html(),
            )
        {
            self.error = Some(e);
        }
        cx.notify();
    }

    fn send_discussion(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), Some(t)) = (self.session.clone(), &self.thread) else {
            return;
        };
        let (id, root, reply) = (t.room.clone(), t.root.clone(), t.reply.clone());
        let sent = t.input.read(cx).value();
        let text = sent.to_string();
        let input = t.input.clone();
        let html = self.format_html(&input, cx);
        let original = html.clone();
        let echo = self.format_echo(&input, cx);
        self.run(
            w,
            cx,
            move || s.enqueue_thread_rich(id, root, reply, text, html),
            move |v, txn, w, cx| {
                let unchanged = original == v.format_html(&input, cx);
                if let Some(t) = &mut v.thread
                    && t.input == input
                {
                    let room = t.room.clone();
                    let root = t.root.clone();
                    if unchanged && input.read(cx).value() == sent {
                        v.formatting.forget(&input);
                        t.reply = None;
                        input.update(cx, |f, cx| f.set_value("", w, cx));
                        v.save_discussion(cx);
                    }
                    v.local_echo(&room, txn, echo, Some(root));
                    v.refresh(w, cx);
                }
            },
        );
    }

    fn discussion_row(&self, i: usize, cx: &Context<Self>) -> AnyElement {
        let Some(t) = &self.thread else {
            return div().into_any_element();
        };
        let Some(post) = t.posts.get(i) else {
            return div().into_any_element();
        };
        let target = post.id.clone();
        self.appearance
            .message_style(div())
            .p_3()
            .bg(tone(if i == 0 { 0xe3f0ff } else { 0xffffff }))
            .mb_1()
            .child(
                div()
                    .text_size(self.appearance.message_caption())
                    .text_color(tone(0x14689e))
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().truncate().child(self.sender_name(&post.sender)))
                    .children(self.unsigned_badge(&post.sender, ("thread-warning", i))),
            )
            .when_some(post.protection.warning(), |d, warning| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(tone(0xa93324))
                        .child(format!("⚠ {warning}")),
                )
            })
            .when_some(post.reply_to.as_ref(), |d, id| {
                let event = id.clone();
                d.child(
                    div()
                        .id(("thread-quote", i))
                        .my(px(3.))
                        .cursor_pointer()
                        .truncate()
                        .text_size(self.appearance.message_caption())
                        .child(quote(&t.posts, id))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(t) = &v.thread
                                && let Some(item_ix) = t.posts.iter().position(|p| p.id == event)
                            {
                                t.list.scroll_to(ListOffset {
                                    item_ix,
                                    offset_in_item: px(0.),
                                });
                                cx.notify();
                            }
                        })),
                )
            })
            .children(self.inline_media(post, cx))
            .when(post.filename.as_ref() != Some(&post.body), |d| {
                d.child(rich_text::body(
                    post,
                    Some(cx.weak_entity()),
                    self.revealed_spoilers.contains(&post.id),
                ))
            })
            .when(!post.mine, |d| d.child(self.mention_button(post, i, cx)))
            .when(post.edited, |d| {
                d.child(
                    div()
                        .text_size(self.appearance.message_caption())
                        .child(crate::tr("изменено", "edited")),
                )
            })
            .child(
                Button::new(("thread-reply", i))
                    .compact()
                    .ghost()
                    .label(crate::tr("Ответить", "Reply"))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if !v.busy
                            && let Some(t) = &mut v.thread
                        {
                            t.reply = Some(target.clone());
                            t.input.update(cx, |f, cx| f.focus(w, cx));
                            v.save_discussion(cx);
                        }
                    })),
            )
            .into_any_element()
    }

    pub(super) fn discussion(&self, cx: &Context<Self>) -> impl IntoElement {
        let t = self.thread.as_ref().expect("active discussion");
        let unread = t.posts.first().map_or(0, |p| p.thread_unread);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .children(self.voice_bar(cx))
            .child(
                div()
                    .p_3()
                    .flex()
                    .gap_3()
                    .flex_wrap()
                    .items_center()
                    .bg(tone(0xffffff))
                    .child(
                        Button::new("thread-back")
                            .label(crate::tr("Назад", "Back"))
                            .on_click(cx.listener(|v, _, _, cx| {
                                if !v.busy {
                                    v.thread = None;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(crate::translated_format!(
                        "Ветка · загружено ответов {}",
                        "Thread · {} replies loaded",
                        t.posts.len().saturating_sub(1)
                    ))
                    .when(unread > 0, |d| {
                        let target = t.posts.last().unwrap().id.clone();
                        let room = t.room.clone();
                        let root = t.root.clone();
                        d.child(
                            Button::new("thread-read")
                                .compact()
                                .label(crate::translated_format!(
                                    "Новых {unread} · Прочитать лично",
                                    "{unread} new · Mark read privately"
                                ))
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    let Some(s) = v.session.clone() else { return };
                                    let (room, root, target) =
                                        (room.clone(), root.clone(), target.clone());
                                    v.run(
                                        w,
                                        cx,
                                        move || s.mark_thread_read(room, root, target),
                                        |v, _, w, cx| v.refresh(w, cx),
                                    );
                                })),
                        )
                    })
                    .when(t.has_older, |d| {
                        d.child(
                            Button::new("earlier-replies")
                                .compact()
                                .label(if t.loading {
                                    crate::tr("Загрузка…", "Loading…")
                                } else {
                                    crate::tr("Загрузить ответы", "Load replies")
                                })
                                .on_click(cx.listener(|v, _, w, cx| v.older_replies(w, cx))),
                        )
                    }),
            )
            .child(
                div().flex_1().min_h_0().child(
                    list(
                        t.list.clone(),
                        cx.processor(|v, i, _, cx| v.discussion_row(i, cx)),
                    )
                    .size_full(),
                ),
            )
            .child(self.pending_messages(cx))
            .children(self.suggestions(cx))
            .when_some(t.reply.as_ref(), |d, id| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .p_2()
                        .child(div().flex_1().truncate().child(quote(&t.posts, id)))
                        .child(
                            Button::new("thread-cancel")
                                .compact()
                                .label(crate::tr("Отменить ответ", "Cancel reply"))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    if let Some(t) = &mut v.thread {
                                        t.reply = None;
                                        v.save_discussion(cx);
                                    }
                                })),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .p_3()
                    .gap_2()
                    .bg(tone(0xffffff))
                    .child(
                        format_ui::field(&t.input, cx)
                            .text_size(rems(1.))
                            .aria_label(crate::tr("Сообщение в ветке", "Message in thread"))
                            .flex_1(),
                    )
                    .child(
                        Button::new("thread-send")
                            .primary()
                            .label(crate::tr("Отправить", "Send"))
                            .on_click(cx.listener(|v, _, w, cx| v.send_discussion(w, cx))),
                    ),
            )
    }
}

fn quote(posts: &[Post], id: &str) -> String {
    posts
        .iter()
        .find(|p| p.id == id)
        .map(|p| format!("↪ {}", p.protection.preview(&p.body)))
        .unwrap_or_else(|| crate::tr("↪ Недоступное сообщение", "↪ Message unavailable").into())
}
