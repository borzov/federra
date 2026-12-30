use super::*;

pub(super) struct Forward {
    source: String,
    event: String,
    body: String,
    warning: Option<&'static str>,
    attachment: bool,
    caption: Option<String>,
    include_caption: bool,
    recipient: Option<Chat>,
    search: Entity<InputState>,
}

impl Messenger {
    fn destinations<'a>(
        &'a self,
        forward: &'a Forward,
        cx: &App,
    ) -> impl Iterator<Item = &'a Chat> + Clone + use<'a> {
        let query = forward.search.read(cx).value().trim().to_lowercase();
        self.rooms
            .iter()
            .filter(move |c| !c.invited && !c.space && c.id != forward.source)
            .filter(move |c| {
                query.is_empty()
                    || c.title.to_lowercase().contains(&query)
                    || c.id.to_lowercase().contains(&query)
            })
    }

    pub(super) fn choose_destination(
        &mut self,
        input: &Entity<InputState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(f) = &self.forward else { return };
        if self.busy || f.search != *input || f.recipient.is_some() {
            return;
        }
        let first = self.destinations(f, cx).next().cloned();
        if let Some(chat) = first
            && let Some(f) = &mut self.forward
        {
            f.recipient = Some(chat);
            self.focus.focus(w, cx);
            cx.notify();
        }
    }

    pub(super) fn forward_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = &mut self.forward
            && f.recipient.take().is_some()
        {
            f.search.update(cx, |field, cx| field.focus(w, cx));
        } else {
            return self.cancel_forward(w, cx);
        }
        self.error = None;
        cx.notify();
    }

    pub(super) fn cancel_forward(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.forward = None;
        if self.current.is_some() {
            self.composer().update(cx, |field, cx| field.focus(w, cx));
        }
        self.error = None;
        cx.notify();
    }

    pub(super) fn start_forward(&mut self, target: &str, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(source), Some(post)) = (
            &self.current,
            self.posts
                .iter()
                .find(|p| p.id == target && (p.forwardable || p.filename.is_some())),
        ) else {
            return;
        };
        if self.busy {
            return;
        }
        let search = Self::room_search(true, w, cx);
        search.update(cx, |f, cx| f.focus(w, cx));
        self.forward = Some(Forward {
            source: source.id.clone(),
            event: post.id.clone(),
            body: post.filename.clone().unwrap_or_else(|| post.body.clone()),
            warning: post.protection.warning(),
            attachment: post.filename.is_some(),
            caption: post
                .filename
                .as_ref()
                .filter(|name| {
                    **name != post.body
                        && post.media != Some(element_native::MediaKind::Sticker)
                        && !post.body.trim().is_empty()
                })
                .map(|_| post.body.clone()),
            include_caption: true,
            recipient: None,
            search,
        });
        self.action_menu = None;
        self.reaction_target = None;
        cx.notify();
    }

    pub(super) fn forward_panel(&self, forward: &Forward, cx: &Context<Self>) -> impl IntoElement {
        let card =
            div()
                .flex()
                .flex_col()
                .w(px(470.))
                .max_w_full()
                .shadow_lg()
                .max_h(relative(0.9))
                .bg(tone(0xffffff))
                .border_1()
                .border_color(appearance::surface_border())
                .rounded(px(14.))
                .p_5()
                .gap_3()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(
                    if forward.attachment {
                        crate::tr::forward_file()
                    } else {
                        crate::tr::forward_text()
                    },
                ))
                .when_some(forward.warning, |d, warning| {
                    d.child(
                        div()
                            .text_sm()
                            .text_color(tone(0xa93324))
                            .child(format!("⚠ {warning}")),
                    )
                })
                .child(
                    div()
                        .id("quoted")
                        .max_h(px(120.))
                        .overflow_y_scroll()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .border_l(px(3.))
                        .border_color(tone(0x2484e8))
                        .bg(tone(0xf4f8fc))
                        .text_sm()
                        .child(forward.body.clone()),
                )
                .when_some(forward.caption.as_ref(), |d, caption| {
                    d.when(forward.include_caption, |d| {
                        d.child(
                            div()
                                .id("forward-caption")
                                .max_h(px(80.))
                                .overflow_y_scroll()
                                .text_sm()
                                .child(caption.clone()),
                        )
                    })
                    .child(
                        Button::new("toggle-caption")
                            .ghost()
                            .compact()
                            .label(if forward.include_caption {
                                tr::remove_caption()
                            } else {
                                tr::restore_caption()
                            })
                            .on_click(cx.listener(|v, _, _, cx| {
                                if !v.busy
                                    && let Some(f) = &mut v.forward
                                {
                                    f.include_caption = !f.include_caption;
                                    cx.notify();
                                }
                            })),
                    )
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(tone(0x697383))
                        .child(crate::tr::sent_by_you_without_a_link_to()),
                );
        let choices = self.destinations(forward, cx);
        if let Some(chat) = &forward.recipient {
            return card
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .p_3()
                        .rounded_lg()
                        .bg(tone(0xeff4f9))
                        .child(self.avatar(chat, 48., cx))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(chat.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(tone(0x718196))
                                        .truncate()
                                        .child(chat.id.clone()),
                                ),
                        ),
                )
                .when(!chat.encrypted, |d| {
                    d.child(
                        div()
                            .text_sm()
                            .text_color(tone(0xa93324))
                            .child(crate::tr::encryption_is_unconfirmed_the_server_may_see()),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .pt_1()
                        .child(
                            Button::new("change-recipient")
                                .ghost()
                                .label(tr::change_destination())
                                .on_click(cx.listener(|v, _, w, cx| v.forward_back(w, cx))),
                        )
                        .child(div().flex_1())
                        .child(
                            Button::new("cancel-forward")
                                .label(crate::tr::cancel())
                                .on_click(cx.listener(|v, _, w, cx| {
                                    if !v.busy {
                                        v.cancel_forward(w, cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new("confirm-forward")
                                .primary()
                                .label(crate::tr::forward_action())
                                .on_click(cx.listener(|v, _, w, cx| v.confirm_forward(w, cx))),
                        ),
                );
        }
        card.child(
            Input::new(&forward.search)
                .aria_label(crate::tr::search_destination_chats())
                .cleanable(true),
        )
        .child(
            div()
                .id("destinations")
                .flex_1()
                .overflow_y_scroll()
                .min_h_0()
                .when(choices.clone().next().is_none(), |d| {
                    d.child(
                        div()
                            .py_3()
                            .text_sm()
                            .text_color(tone(0x536980))
                            .child(crate::tr::no_other_chats()),
                    )
                })
                .children(choices.enumerate().map(|(i, c)| {
                    let chat = c.clone();
                    div()
                        .id(("to", i))
                        .test_support()
                        .role(Role::Button)
                        .aria_label(c.title.clone())
                        .tab_index(0)
                        .flex()
                        .items_center()
                        .gap_3()
                        .p_2()
                        .rounded_lg()
                        .cursor_pointer()
                        .hover(|d| d.bg(tone(0xeff6ff)))
                        .focus_visible(|d| d.bg(tone(0xe4f0ff)))
                        .child(self.avatar(c, 40., cx))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .child(div().truncate().child(c.title.clone()))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(tone(0x718196))
                                        .truncate()
                                        .child(c.id.clone()),
                                ),
                        )
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if let Some(f) = &mut v.forward {
                                f.recipient = Some(chat.clone());
                                v.focus.focus(w, cx);
                                cx.notify();
                            }
                        }))
                })),
        )
        .child(
            div().flex().justify_end().pt_1().child(
                Button::new("cancel-forward")
                    .label(crate::tr::cancel())
                    .on_click(cx.listener(|v, _, w, cx| {
                        if !v.busy {
                            v.cancel_forward(w, cx);
                        }
                    })),
            ),
        )
    }

    fn confirm_forward(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), Some(f)) = (self.session.clone(), self.forward.as_ref()) else {
            return;
        };
        let Some(chat) = f.recipient.clone() else {
            return;
        };
        let attachment = f.attachment;
        let caption = f.caption.clone().filter(|_| f.include_caption);
        let (source, event, body) = (f.source.clone(), f.event.clone(), f.body.clone());
        self.run(
            w,
            cx,
            move || {
                if attachment {
                    s.forward_with_caption(
                        source,
                        event,
                        body,
                        caption,
                        chat.id.clone(),
                        !chat.encrypted,
                    )?;
                } else {
                    s.forward_text(source, event, body, chat.id.clone(), !chat.encrypted)?;
                }
                Ok(chat)
            },
            |v, recipient, w, cx| {
                v.forward = None;
                v.open(recipient, w, cx);
            },
        );
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Forward, Messenger};
    use gpui_kit::{TestAppContext, test::TestWindowExt};

    #[test]
    fn forwarding_needs_a_destination_and_cancel_discards_the_copy() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|window, cx| {
            let mut view = Messenger::new(window, cx);
            view.restored = true;
            let chat = |id: &str, invited| element_native::Chat {
                id: format!("!{id}:localhost"),
                title: "Тест".into(),
                unread: 0,
                marked_unread: false,
                mentioned: false,
                invited,
                encrypted: true,
                direct: false,
                favourite: false,
                archived: false,
                folders: vec![],
                space: false,
                alerts: element_native::Alerts::Default,
                topic: None,
                preview: None,
                latest_event: None,
                latest: 0,
            };
            view.rooms = vec![
                chat("origin", false),
                chat("invitation", true),
                chat("other", false),
                chat("target", false),
            ];
            let search = Messenger::room_search(true, window, cx);
            search.update(cx, |field, cx| {
                field.set_value("target", window, cx);
                field.focus(window, cx)
            });
            view.forward = Some(Forward {
                source: "!origin:localhost".into(),
                event: "$original".into(),
                body: "notes.txt".into(),
                warning: None,
                attachment: true,
                caption: Some("Заметки".into()),
                include_caption: true,
                recipient: None,
                search,
            });
            view
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("confirm-forward").is_none());
            window.press("enter", cx);
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("confirm-forward").is_some());
            assert!(!view.read(cx).busy && view.read(cx).current.is_none());
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(window.try_find("confirm-forward").is_none());
            assert_eq!(
                view.read(cx)
                    .forward
                    .as_ref()
                    .unwrap()
                    .search
                    .read(cx)
                    .value()
                    .as_ref(),
                "target"
            );
            window.click(("to", 0usize), cx);
            window.render_frame(cx);
            assert!(window.try_find("confirm-forward").is_some());
            assert_eq!(
                view.read(cx)
                    .forward
                    .as_ref()
                    .unwrap()
                    .recipient
                    .as_ref()
                    .unwrap()
                    .id,
                "!target:localhost"
            );
            for expected in [false, true] {
                window.click("toggle-caption", cx);
                window.render_frame(cx);
                assert_eq!(
                    view.read(cx).forward.as_ref().unwrap().include_caption,
                    expected
                );
            }
            window.click("cancel-forward", cx);
            assert!(view.read(cx).forward.is_none());
        });
    }
}
