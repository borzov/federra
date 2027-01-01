use super::*;
use gpui_kit::base::Disableable;

pub(super) struct PollDraft {
    question: Entity<InputState>,
    hide_results: bool,
    answers: Vec<Entity<InputState>>,
    scroll: ScrollHandle,
}

fn input(
    label: impl Into<SharedString>,
    w: &mut Window,
    cx: &mut Context<Messenger>,
) -> Entity<InputState> {
    let label = label.into();
    cx.new(|cx| InputState::new(w, cx).placeholder(label))
}

impl Messenger {
    pub(super) fn new_poll(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.inline_recording() {
            return;
        }
        let question = input(crate::tr::question(), w, cx);
        question.update(cx, |f, cx| f.focus(w, cx));
        self.poll_draft = Some(PollDraft {
            question,
            hide_results: false,
            scroll: ScrollHandle::new(),
            answers: vec![
                input(format!("{} 1", crate::tr::option()), w, cx),
                input(format!("{} 2", crate::tr::option()), w, cx),
            ],
        });
        cx.notify();
    }

    pub(super) fn poll_editor(&self, cx: &Context<Self>) -> impl IntoElement {
        let draft = self.poll_draft.as_ref().expect("active poll draft");
        let valid_question = !draft.question.read(cx).value().trim().is_empty();
        let valid_answers = draft
            .answers
            .iter()
            .filter(|f| !f.read(cx).value().trim().is_empty())
            .count()
            >= 2;
        div()
            .id("poll-editor")
            .bg(tone(0xffffff))
            .border_t_1()
            .border_color(tone(0xe6ecf2))
            .flex()
            .flex_col()
            .p_3()
            .gap_2()
            .max_h(px(320.))
            .min_h_0()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(tone(0x536980))
                            .child(crate::tr::single_choice_votes_are_public()),
                    )
                    .child(
                        Button::new("poll-visibility")
                            .compact()
                            .label(if draft.hide_results {
                                crate::tr::results_when_closed()
                            } else {
                                crate::tr::results_immediately()
                            })
                            .on_click(cx.listener(|v, _, _, cx| {
                                if !v.busy
                                    && let Some(d) = &mut v.poll_draft
                                {
                                    d.hide_results = !d.hide_results;
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .child(Input::new(&draft.question).aria_label(crate::tr::question())),
            )
            .child(
                div()
                    .id("poll-answers")
                    .test_support()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&draft.scroll)
                    .children(draft.answers.iter().enumerate().map(|(i, field)| {
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Input::new(field)
                                    .aria_label(crate::tr::answer_option())
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .when(draft.answers.len() > 2, |d| {
                                d.child(
                                    view::tool(
                                        ("remove-answer", i),
                                        include_bytes!("icons/x.svg"),
                                        crate::tr::remove(),
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| {
                                            if !v.busy
                                                && let Some(d) = &mut v.poll_draft
                                                && d.answers.len() > 2
                                                && i < d.answers.len()
                                            {
                                                d.answers.remove(i);
                                                cx.notify();
                                            }
                                        },
                                    )),
                                )
                            })
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .pt_1()
                    .when(draft.answers.len() < 20, |d| {
                        d.child(
                            Button::new("add-answer")
                                .compact()
                                .label(crate::tr::add_poll_option())
                                .on_click(cx.listener(|v, _, w, cx| {
                                    if !v.busy
                                        && let Some(d) = &mut v.poll_draft
                                        && d.answers.len() < 20
                                    {
                                        let field = input(crate::tr::option(), w, cx);
                                        field.update(cx, |f, cx| f.focus(w, cx));
                                        d.answers.push(field);
                                        d.scroll.scroll_to_bottom();
                                        cx.notify();
                                    }
                                })),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new("cancel-poll")
                            .compact()
                            .label(crate::tr::cancel())
                            .on_click(cx.listener(|v, _, w, cx| {
                                if !v.busy {
                                    v.poll_draft = None;
                                    v.focus_composer(w, cx);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("publish-poll")
                            .primary()
                            .compact()
                            .disabled(self.busy || !valid_question || !valid_answers)
                            .label(crate::tr::create_poll())
                            .on_click(cx.listener(|v, _, w, cx| {
                                let (Some(s), Some(c), Some(d)) =
                                    (v.session.clone(), &v.current, &v.poll_draft)
                                else {
                                    return;
                                };
                                let hide_results = d.hide_results;
                                let room = c.id.clone();
                                let question = d.question.read(cx).value().to_string();
                                let answers = d
                                    .answers
                                    .iter()
                                    .map(|f| f.read(cx).value().to_string())
                                    .collect();
                                v.run(
                                    w,
                                    cx,
                                    move || s.create_poll(room, question, answers, hide_results),
                                    |v, _, w, cx| {
                                        v.poll_draft = None;
                                        v.refresh(w, cx);
                                    },
                                );
                            })),
                    ),
            )
    }

    pub(super) fn poll_card(
        &self,
        post: &Post,
        index: usize,
        on_dark: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let poll = post.poll.as_ref().expect("poll card");
        let target = post.id.clone();
        let total: u64 = poll.choices.iter().map(|c| c.votes).sum();
        let confirming = self.confirm_end_poll.as_deref() == Some(post.id.as_str());
        let subtitle_color = if on_dark {
            rgb(0xffffff)
        } else {
            appearance::light_tone(0x536980)
        };
        let track_bg = rgba(if on_dark { 0x001b4444 } else { 0x2484e822 });
        let fill_bg = if on_dark {
            rgb(0xffffff)
        } else {
            appearance::light_tone(0x2484e8)
        };
        div()
            .flex()
            .flex_col()
            .min_w(px(236.))
            .mt(px(4.))
            .gap(px(6.))
            .child(
                div()
                    .text_xs()
                    .text_color(subtitle_color)
                    .child(if poll.closed {
                        crate::tr::poll_closed()
                    } else if poll.hidden {
                        crate::tr::results_when_closed()
                    } else {
                        crate::tr::poll_members_can_see_votes()
                    }),
            )
            .children(poll.choices.iter().enumerate().map(|(i, choice)| {
                let event = post.id.clone();
                let answer = choice.id.clone();
                let pct = if !poll.hidden && total > 0 {
                    ((choice.votes as f32 / total as f32) * 100.).round() as u32
                } else {
                    0
                };
                let mark = if choice.selected { "✓ " } else { "" };
                let row_bg = if on_dark {
                    if choice.selected {
                        rgba(0x001b4452)
                    } else {
                        rgba(0x001b442b)
                    }
                } else if choice.selected {
                    rgba(0x2484e822)
                } else {
                    appearance::subtle_fill()
                };
                let row_hover = if on_dark {
                    rgba(0x001b4466)
                } else {
                    rgba(0x2484e81a)
                };
                let row_border = if on_dark {
                    if choice.selected {
                        rgba(0xffffffcc)
                    } else {
                        rgba(0xffffff44)
                    }
                } else if choice.selected {
                    appearance::light_tone(0x2484e8)
                } else {
                    appearance::surface_border()
                };
                let label_color = if on_dark {
                    rgb(0xffffff)
                } else {
                    appearance::light_tone(0x18191c)
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .id(("poll-choice", index * 20 + i))
                            .role(Role::Button)
                            .aria_label(format!("{mark}{}", choice.text))
                            .when(!poll.closed, |d| {
                                d.tab_index(0)
                                    .cursor_pointer()
                                    .hover(move |d| d.bg(row_hover))
                                    .focus_visible(move |d| d.bg(row_hover))
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.submit_poll(event.clone(), Some(answer.clone()), w, cx)
                                    }))
                            })
                            .w_full()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(row_border)
                            .bg(row_bg)
                            .px(px(10.))
                            .py(px(7.))
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap_2()
                            .text_color(label_color)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_left()
                                    .font_weight(if choice.selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .child(format!("{mark}{}", choice.text)),
                            )
                            .when(!poll.hidden, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .text_xs()
                                        .text_color(subtitle_color)
                                        .child(format!("{} · {pct}%", choice.votes)),
                                )
                            }),
                    )
                    .when(!poll.hidden && total > 0, |d| {
                        d.child(
                            div().h(px(4.)).w_full().rounded_full().bg(track_bg).child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .w(relative(choice.votes as f32 / total as f32))
                                    .bg(fill_bg),
                            ),
                        )
                    })
            }))
            .when(post.mine && !poll.closed, |d| {
                if confirming {
                    let cancel_bg = if on_dark {
                        rgba(0x001b442b)
                    } else {
                        appearance::subtle_fill()
                    };
                    let cancel_hover = if on_dark {
                        rgba(0x001b4448)
                    } else {
                        appearance::light_tone(0xeff4f9)
                    };
                    let cancel_fg = if on_dark {
                        rgb(0xffffff)
                    } else {
                        appearance::light_tone(0x18191c)
                    };
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_2()
                            .pt(px(2.))
                            .child(
                                div()
                                    .id(("poll-end-cancel", index))
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .cursor_pointer()
                                    .rounded(px(8.))
                                    .px(px(10.))
                                    .py(px(5.))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .bg(cancel_bg)
                                    .text_color(cancel_fg)
                                    .hover(move |d| d.bg(cancel_hover))
                                    .child(crate::tr::cancel())
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        v.confirm_end_poll = None;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .id(("poll-end-confirm", index))
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .cursor_pointer()
                                    .rounded(px(8.))
                                    .px(px(10.))
                                    .py(px(5.))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .bg(rgb(0xd93044))
                                    .text_color(rgb(0xffffff))
                                    .hover(|d| d.bg(rgb(0xb82436)))
                                    .child(crate::tr::end_poll())
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.confirm_end_poll = None;
                                        v.submit_poll(target.clone(), None, w, cx);
                                    })),
                            ),
                    )
                } else {
                    let end_bg = if on_dark {
                        rgba(0x001b442b)
                    } else {
                        appearance::subtle_fill()
                    };
                    let end_hover = if on_dark {
                        rgba(0x001b4448)
                    } else {
                        rgba(0x2484e81a)
                    };
                    let end_border = if on_dark {
                        rgba(0xffffff55)
                    } else {
                        appearance::surface_border()
                    };
                    let end_fg = if on_dark {
                        rgb(0xffffff)
                    } else {
                        appearance::light_tone(0x146fc8)
                    };
                    d.child(
                        div()
                            .id(("poll-end", index))
                            .role(Role::Button)
                            .tab_index(0)
                            .cursor_pointer()
                            .mt(px(2.))
                            .w_full()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(end_border)
                            .bg(end_bg)
                            .px(px(10.))
                            .py(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(end_fg)
                            .hover(move |d| d.bg(end_hover))
                            .focus_visible(move |d| d.bg(end_hover))
                            .child(crate::tr::end_poll())
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.confirm_end_poll = Some(target.clone());
                                cx.notify();
                            })),
                    )
                }
            })
    }

    fn submit_poll(
        &mut self,
        event: String,
        answer: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(s), Some(c)) = (self.session.clone(), &self.current) else {
            return;
        };
        let room = c.id.clone();
        self.run(
            w,
            cx,
            move || match answer {
                Some(choice) => s.vote_poll(room, event, choice),
                None => s.end_poll(room, event),
            },
            |v, _, w, cx| v.refresh(w, cx),
        );
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::Messenger;
    use gpui_kit::{TestAppContext, px, size, test::TestWindowExt};
    #[test]
    fn poll_actions_remain_visible_through_twenty_answers() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (v, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.new_poll(w, cx);
            v
        });
        cx.simulate_resize(size(px(420.), px(480.)));
        cx.update(|w, cx| {
            for count in 2..=20 {
                w.render_frame(cx);
                assert_eq!(v.read(cx).poll_draft.as_ref().unwrap().answers.len(), count);
                for id in ["publish-poll", "cancel-poll"] {
                    let b = w.find(id).bounds();
                    assert!(
                        b.bottom() <= w.viewport_size().height
                            && b.right() <= w.viewport_size().width,
                        "{count} {id} {b:?}"
                    );
                }
                if count > 2 {
                    let viewport = w.find("poll-answers").bounds();
                    let last = w.find(("remove-answer", count - 1)).bounds();
                    assert!(
                        last.top() >= viewport.top() && last.bottom() <= viewport.bottom(),
                        "{count} {viewport:?} {last:?}"
                    );
                }
                if count < 20 {
                    w.click("add-answer", cx);
                }
            }
            assert!(w.try_find("add-answer").is_none());
            w.click("cancel-poll", cx);
            assert!(v.read(cx).poll_draft.is_none());
        });
    }
}
