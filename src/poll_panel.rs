use super::*;
use gpui_kit::base::Disableable;

pub(super) struct PollDraft {
    question: Entity<InputState>,
    hide_results: bool,
    answers: Vec<Entity<InputState>>,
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
        let question = input(crate::tr::question(), w, cx);
        question.update(cx, |f, cx| f.focus(w, cx));
        self.poll_draft = Some(PollDraft {
            question,
            hide_results: false,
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
            .overflow_y_scroll()
            .child(
                div()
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
            .child(Input::new(&draft.question).aria_label(crate::tr::question()))
            .children(draft.answers.iter().enumerate().map(|(i, field)| {
                div()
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
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if !v.busy
                                    && let Some(d) = &mut v.poll_draft
                                    && d.answers.len() > 2
                                    && i < d.answers.len()
                                {
                                    d.answers.remove(i);
                                    cx.notify();
                                }
                            })),
                        )
                    })
            }))
            .child(
                div()
                    .flex()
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
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let poll = post.poll.as_ref().expect("poll card");
        let target = post.id.clone();
        let total: u64 = poll.choices.iter().map(|c| c.votes).sum();
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().text_xs().opacity(0.8).child(if poll.closed {
                crate::tr::poll_closed()
            } else if poll.hidden {
                crate::tr::results_when_closed()
            } else {
                crate::tr::poll_members_can_see_votes()
            }))
            .children(poll.choices.iter().enumerate().map(|(i, choice)| {
                let event = post.id.clone();
                let answer = choice.id.clone();
                let pct = if !poll.hidden && total > 0 {
                    ((choice.votes as f32 / total as f32) * 100.).round() as u32
                } else {
                    0
                };
                let mark = if choice.selected { "✓ " } else { "" };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        Button::new(("poll-choice", index * 20 + i))
                            .compact()
                            .w_full()
                            .disabled(poll.closed)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .w_full()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_left()
                                            .child(format!("{mark}{}", choice.text)),
                                    )
                                    .when(!poll.hidden, |d| {
                                        d.child(
                                            div()
                                                .flex_none()
                                                .text_xs()
                                                .opacity(0.8)
                                                .child(format!("{} · {pct}%", choice.votes)),
                                        )
                                    }),
                            )
                            .when(!poll.closed, |b| {
                                b.on_click(cx.listener(move |v, _, w, cx| {
                                    v.submit_poll(event.clone(), Some(answer.clone()), w, cx)
                                }))
                            }),
                    )
                    .when(!poll.hidden && total > 0, |d| {
                        d.child(
                            div()
                                .h(px(4.))
                                .w_full()
                                .rounded_full()
                                .bg(rgba(if post.mine { 0xffffff2e } else { 0x2484e822 }))
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .w(relative(choice.votes as f32 / total as f32))
                                        .bg(if post.mine {
                                            rgb(0xffffff)
                                        } else {
                                            tone(0x2484e8)
                                        }),
                                ),
                        )
                    })
            }))
            .when(post.mine && !poll.closed, |d| {
                d.child(
                    Button::new(("poll-end", index))
                        .ghost()
                        .compact()
                        .label(crate::tr::end_poll())
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.submit_poll(target.clone(), None, w, cx)
                        })),
                )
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
