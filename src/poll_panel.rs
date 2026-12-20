use super::*;

pub(super) struct PollDraft {
    question: Entity<InputState>,
    hide_results: bool,
    answers: Vec<Entity<InputState>>,
}

fn input(label: &'static str, w: &mut Window, cx: &mut Context<Messenger>) -> Entity<InputState> {
    cx.new(|cx| InputState::new(w, cx).placeholder(label))
}

impl Messenger {
    pub(super) fn new_poll_button(&self, cx: &Context<Self>) -> impl IntoElement {
        view::tool(
            "new-poll",
            include_bytes!("icons/chart-column.svg"),
            tr("Опрос", "Poll"),
        )
        .on_click(cx.listener(|v, _, w, cx| {
            if v.busy {
                return;
            }
            let question = input(crate::tr("Вопрос", "Question"), w, cx);
            question.update(cx, |f, cx| f.focus(w, cx));
            v.poll_draft = Some(PollDraft {
                question,
                hide_results: false,
                answers: vec![
                    input(crate::tr("Вариант", "Option"), w, cx),
                    input(crate::tr("Вариант", "Option"), w, cx),
                ],
            });
            cx.notify();
        }))
    }

    pub(super) fn poll_editor(&self, cx: &Context<Self>) -> impl IntoElement {
        let draft = self.poll_draft.as_ref().expect("active poll draft");
        div()
            .id("poll-editor")
            .bg(tone(0xffffff))
            .flex()
            .flex_col()
            .p_3()
            .gap_2()
            .max_h(px(320.))
            .overflow_y_scroll()
            .child(crate::tr(
                "Один вариант ответа. Голосование не анонимное.",
                "Single choice. Votes are public.",
            ))
            .child(
                Button::new("poll-visibility")
                    .compact()
                    .label(if draft.hide_results {
                        crate::tr("Результаты после завершения", "Results when closed")
                    } else {
                        crate::tr("Результаты сразу", "Results immediately")
                    })
                    .on_click(cx.listener(|v, _, _, cx| {
                        if !v.busy
                            && let Some(d) = &mut v.poll_draft
                        {
                            d.hide_results = !d.hide_results;
                            cx.notify();
                        }
                    })),
            )
            .child(Input::new(&draft.question).aria_label(crate::tr("Вопрос", "Question")))
            .children(draft.answers.iter().enumerate().map(|(i, field)| {
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Input::new(field)
                            .aria_label(crate::tr("Вариант ответа", "Answer option"))
                            .flex_1(),
                    )
                    .when(draft.answers.len() > 2, |d| {
                        d.child(
                            Button::new(("remove-answer", i))
                                .compact()
                                .label(crate::tr("Убрать", "Remove"))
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
                    .gap_2()
                    .when(draft.answers.len() < 20, |d| {
                        d.child(
                            Button::new("add-answer")
                                .compact()
                                .label(crate::tr("+ Вариант", "+ Option"))
                                .on_click(cx.listener(|v, _, w, cx| {
                                    if !v.busy
                                        && let Some(d) = &mut v.poll_draft
                                        && d.answers.len() < 20
                                    {
                                        let field = input(crate::tr("Вариант", "Option"), w, cx);
                                        field.update(cx, |f, cx| f.focus(w, cx));
                                        d.answers.push(field);
                                        cx.notify();
                                    }
                                })),
                        )
                    })
                    .child(
                        Button::new("cancel-poll")
                            .compact()
                            .label(crate::tr("Отмена", "Cancel"))
                            .on_click(cx.listener(|v, _, _, cx| {
                                if !v.busy {
                                    v.poll_draft = None;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("publish-poll")
                            .primary()
                            .compact()
                            .label(crate::tr("Создать опрос", "Create poll"))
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
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_xs().child(if poll.closed {
                crate::tr("Опрос завершён", "Poll closed")
            } else if poll.hidden {
                crate::tr("Результаты после завершения", "Results when closed")
            } else {
                crate::tr(
                    "Опрос · голоса видны участникам",
                    "Poll · members can see votes",
                )
            }))
            .children(poll.choices.iter().enumerate().map(|(i, choice)| {
                let event = post.id.clone();
                let answer = choice.id.clone();
                let mark = if choice.selected { "✓ " } else { "" };
                let mut label = format!("{mark}{}", choice.text);
                if !poll.hidden {
                    label.push_str(&format!(" · {}", choice.votes));
                }
                Button::new(("poll-choice", index * 20 + i))
                    .compact()
                    .label(label)
                    .when(!poll.closed, |b| {
                        b.on_click(cx.listener(move |v, _, w, cx| {
                            v.submit_poll(event.clone(), Some(answer.clone()), w, cx)
                        }))
                    })
            }))
            .when(post.mine && !poll.closed, |d| {
                d.child(
                    Button::new(("poll-end", index))
                        .ghost()
                        .compact()
                        .label(crate::tr("Завершить опрос", "End poll"))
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
