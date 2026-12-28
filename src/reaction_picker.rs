use super::*;

fn picker_keys(reactions: &[element_native::Reaction]) -> Vec<String> {
    let mut keys: Vec<_> = reactions.iter().map(|r| r.key.clone()).collect();
    for key in element_native::emoji_choices() {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

impl Messenger {
    pub(super) fn reaction_button(
        &self,
        post: &Post,
        index: usize,
        blue: bool,
        changes: Option<&(Vec<element_native::Reaction>, f32)>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let target = post.id.clone();
        if post.reactions.is_empty() {
            return actions::menu_item(
                ("reactions", index),
                include_bytes!("icons/smile.svg"),
                tr::reaction(),
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.clear_popups();
                v.reaction_target = Some(target.clone());
                cx.notify();
            }))
            .into_any_element();
        }
        let open_target = target.clone();
        let extra = post.reactions.len().saturating_sub(4);
        div()
            .id(("reactions", index))
            .test_support()
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .flex_shrink_1()
            .h_6()
            .overflow_hidden()
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, _, cx| {
                v.clear_popups();
                v.reaction_target = Some(open_target.clone());
                cx.notify();
            }))
            .children(post.reactions.iter().take(4).enumerate().map(|(j, r)| {
                let chip_target = target.clone();
                let emoji = r.key.clone();
                let mine = r.mine;
                let tip = if mine {
                    tr::remove_reaction_key(&emoji)
                } else {
                    tr::react_with_key(&emoji)
                };
                div()
                    .id(SharedString::from(format!("reaction-chip-{index}-{j}")))
                    .role(Role::Button)
                    .aria_label(tip.clone())
                    .tooltip(move |w, cx| {
                        component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                    })
                    .cursor_pointer()
                    .flex()
                    .h_6()
                    .flex_none()
                    .gap_1()
                    .items_center()
                    .rounded_full()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .bg(if blue {
                        if mine {
                            rgb(0xffffff)
                        } else {
                            rgba(0xffffff29)
                        }
                    } else {
                        tone(if mine { 0x0057ad } else { 0xe7f1fa })
                    })
                    .text_color(if blue {
                        if mine { rgb(0x0057ad) } else { rgb(0xffffff) }
                    } else if mine {
                        rgb(0xffffff)
                    } else {
                        tone(0x205d92)
                    })
                    .child(
                        div()
                            .max_w(px(54.))
                            .truncate()
                            .when_some(changes, |d, (previous, t)| {
                                d.when(*t < 1. && !previous.contains(r), |d| {
                                    d.relative()
                                        .top(px(-1.5 * (1. - *t)))
                                        .opacity(0.65 + 0.35 * t)
                                })
                            })
                            .child(r.key.clone()),
                    )
                    .child(r.count.to_string())
                    .on_click(cx.listener(move |v, _, w, cx| {
                        cx.stop_propagation();
                        if v.busy {
                            return;
                        }
                        let Some(c) = &v.current else {
                            return;
                        };
                        if let Some(s) = v.session.clone() {
                            let (room, event, key) =
                                (c.id.clone(), chip_target.clone(), emoji.clone());
                            v.run(
                                w,
                                cx,
                                move || s.set_reaction(room, event, key, !mine),
                                |v, _, w, cx| v.refresh(w, cx),
                            );
                        } else {
                            v.clear_popups();
                            v.reaction_target = Some(chip_target.clone());
                            cx.notify();
                        }
                    }))
            }))
            .when(extra > 0, |d| {
                d.child(
                    div()
                        .flex()
                        .h_6()
                        .flex_none()
                        .items_center()
                        .rounded_full()
                        .px(px(6.))
                        .text_xs()
                        .bg(if blue {
                            rgba(0xffffff22)
                        } else {
                            tone(0xe7f1fa)
                        })
                        .text_color(if blue { rgb(0xffffff) } else { tone(0x205d92) })
                        .child(format!("+{extra}")),
                )
            })
            .child(
                div()
                    .flex()
                    .size(px(22.))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(if blue {
                        rgba(0xffffff22)
                    } else {
                        tone(0xe7f1fa)
                    })
                    .text_color(if blue { rgb(0xffffff) } else { tone(0x205d92) })
                    .text_xs()
                    .child("+"),
            )
            .into_any_element()
    }

    pub(super) fn composer_emoji_picker(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let keys = picker_keys(&[]);
        div()
            .id("composer-emoji-picker")
            .test_support()
            .bg(tone(0xffffff))
            .border_t_1()
            .border_color(tone(0xe6ecf2))
            .px_3()
            .py_2()
            .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                v.emoji_picker = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("composer-emoji-grid")
                    .max_h(px(196.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(keys.into_iter().enumerate().map(|(i, emoji)| {
                        let insert = emoji.clone();
                        Button::new(("composer-emoji-item", i))
                            .ghost()
                            .compact()
                            .min_w(px(34.))
                            .h(px(34.))
                            .px_1()
                            .accessibility_label(emoji.clone())
                            .child(div().text_size(px(21.)).child(emoji))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.emoji_picker = false;
                                v.composer().update(cx, |field, cx| {
                                    field.replace(insert.clone(), w, cx);
                                    field.focus(w, cx);
                                });
                                v.composer_changed(cx);
                            }))
                    })),
            )
    }

    pub(super) fn quick_reactions(&self, post: &Post, cx: &Context<Self>) -> Div {
        let target = post.id.clone();
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(2.))
            .children(
                element_native::reaction_choices()
                    .into_iter()
                    .take(6)
                    .enumerate()
                    .map(|(i, key)| self.reaction_option(post, i, key, true, cx)),
            )
            .child(
                Button::new("more-reactions")
                    .ghost()
                    .compact()
                    .min_w_0()
                    .w(px(28.))
                    .px_0()
                    .accessibility_label(tr::choose_reaction())
                    .tooltip(tr::choose_reaction())
                    .child(
                        div()
                            .text_size(px(15.))
                            .text_color(tone(0x536980))
                            .child("+"),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.clear_popups();
                        v.reaction_target = Some(target.clone());
                        cx.notify();
                    })),
            )
    }

    fn reaction_option(
        &self,
        post: &Post,
        index: usize,
        key: String,
        quick: bool,
        cx: &Context<Self>,
    ) -> Button {
        let target = post.id.clone();
        let existing = post.reactions.iter().find(|r| r.key == key);
        let mine = existing.is_some_and(|r| r.mine);
        let label = if mine {
            tr::remove_reaction_key(&key)
        } else {
            tr::react_with_key(&key)
        };
        Button::new((if quick { "quick-reaction" } else { "react" }, index))
            .compact()
            .when(quick, |b| b.min_w_0().w(px(32.)).px_0())
            .when(!quick, |b| b.min_w(px(34.)).h(px(34.)).px_1())
            .child(
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .text_size(px(if quick { 16. } else { 21. }))
                            .max_w(px(64.))
                            .truncate()
                            .child(key.clone()),
                    )
                    .when_some(existing.filter(|_| !quick), |d, r| {
                        d.child(div().text_xs().child(if mine {
                            format!("✓ {}", r.count)
                        } else {
                            r.count.to_string()
                        }))
                    }),
            )
            .accessibility_label(label.clone())
            .tooltip(label)
            .map(|b| if mine { b.primary() } else { b.ghost() })
            .on_click(cx.listener(move |v, _, w, cx| {
                let active = if quick {
                    v.action_menu.as_ref().map(|(id, _)| id)
                } else {
                    v.reaction_target.as_ref()
                };
                if v.busy || active != Some(&target) || v.pending_delete.is_some() {
                    return;
                }
                v.toggle_reaction(target.clone(), key.clone(), mine, w, cx);
            }))
    }

    pub(super) fn toggle_reaction(
        &mut self,
        event: String,
        emoji: String,
        mine: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let (Some(s), Some(c)) = (self.session.clone(), &self.current) else {
            return;
        };
        let room = c.id.clone();
        self.action_menu = None;
        self.reaction_target = None;
        self.run(
            w,
            cx,
            move || s.set_reaction(room, event, emoji, !mine),
            |v, _, w, cx| v.refresh(w, cx),
        );
    }

    pub(super) fn reaction_picker(&self, post: &Post, cx: &Context<Self>) -> impl IntoElement {
        let keys = picker_keys(&post.reactions);
        div()
            .id("reactions")
            .flex()
            .flex_col()
            .px_3()
            .py_2()
            .gap_1()
            .bg(tone(0xf7f7f8))
            .border_t_1()
            .border_color(tone(0xe6ecf2))
            .shadow_md()
            .max_h(px(210.))
            .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                v.reaction_target = None;
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        appearance::menu_label()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(crate::tr::react_to(
                                post.body.chars().take(55).collect::<String>(),
                            )),
                    )
                    .child(
                        Button::new("dismiss-reactions")
                            .ghost()
                            .compact()
                            .label(crate::tr::close())
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.reaction_target = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(tone(0x697383))
                    .child(crate::tr::the_server_sees_the_reaction_and_message()),
            )
            .child(
                div()
                    .id(format!("reaction-grid-{}", post.id))
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div().flex().flex_wrap().gap_1().children(
                            keys.into_iter()
                                .enumerate()
                                .map(|(i, key)| self.reaction_option(post, i, key, false, cx)),
                        ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "desktop-tests")]
    #[test]
    fn emoji_button_inserts_into_the_draft() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = super::Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click("composer-emoji", cx);
            w.render_frame(cx);
            assert!(w.try_find("composer-emoji-picker").is_some());
            w.click(("composer-emoji-item", 0usize), cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert_eq!(
                v.draft.read(cx).value().as_ref(),
                super::picker_keys(&[])[0]
            );
            assert!(!v.emoji_picker);
        });
    }

    #[test]
    fn existing_reactions_come_first_without_duplicates() {
        let reactions = ["🎉", "👍"].map(|key| element_native::Reaction {
            key: key.into(),
            mine: false,
            count: 2,
        });
        let keys = super::picker_keys(&reactions);
        assert_eq!(&keys[..2], ["🎉", "👍"]);
        assert_eq!(keys.iter().filter(|k| *k == "👍").count(), 1);
        assert!(keys.contains(&"👏".to_owned()));
        assert!(keys.len() >= 120);
        assert_eq!(
            keys.iter().collect::<std::collections::HashSet<_>>().len(),
            keys.len()
        );
    }
}
