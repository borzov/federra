use super::*;

fn one_line(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.chars().count() >= 180 {
            break;
        }
    }
    out
}

#[derive(Default)]
pub(super) struct Pins {
    pub(super) allowed: bool,
    pub(super) total: u64,
    pub(super) expanded: bool,
    pub(super) confirm: Option<(String, bool)>,
    pub(super) ids: Vec<String>,
    pub(super) cached: Vec<Post>,
    pub(super) fetched_key: Option<(String, Vec<String>)>,
    pub(super) fetch_gen: u64,
}

impl Messenger {
    pub(super) fn pin_action(
        &self,
        post: &Post,
        index: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let target = post.id.clone();
        let enable = !post.pinned;
        actions::menu_item(
            ("pin", index),
            include_bytes!("icons/pin.svg"),
            if enable {
                crate::tr::pin()
            } else {
                crate::tr::unpin()
            },
        )
        .on_click(cx.listener(move |v, _, _, cx| {
            v.action_menu = None;
            v.pins.confirm = Some((target.clone(), enable));
            cx.notify();
        }))
    }

    pub(super) fn pin_panel(&self, cx: &Context<Self>) -> impl IntoElement {
        let pane = div().bg(tone(0xffffff));
        if let Some((id, enable)) = self.pins.confirm.clone()
            && self.pins.allowed
            && let Some(post) = self.posts.iter().find(|p| p.id == id && p.pinned != enable)
        {
            return pane
                .border_b_1()
                .border_color(tone(0xe6ecf2))
                .px_4()
                .py_2()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(3.))
                        .h(px(26.))
                        .flex_none()
                        .rounded_full()
                        .bg(tone(0x2484e8)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .child(one_line(&post.protection.preview(&post.body))),
                )
                .child(
                    Button::new("cancel-pin")
                        .compact()
                        .label(crate::tr::cancel())
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.pins.confirm = None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("confirm-pin")
                        .compact()
                        .primary()
                        .label(if enable {
                            crate::tr::pin_for_everyone()
                        } else {
                            crate::tr::unpin_for_everyone()
                        })
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if v.busy {
                                return;
                            }
                            let (Some(s), Some(c)) = (v.session.clone(), &v.current) else {
                                return;
                            };
                            let (room, event) = (c.id.clone(), id.clone());
                            v.pins.confirm = None;
                            v.run(
                                w,
                                cx,
                                move || s.set_pinned(room, event, enable),
                                |v, _, w, cx| v.refresh(w, cx),
                            );
                        })),
                );
        }
        let mut pins: Vec<&Post> = self.posts.iter().rev().filter(|p| p.pinned).collect();
        for cached in &self.pins.cached {
            if !pins.iter().any(|p| p.id == cached.id) {
                pins.push(cached);
            }
        }
        let count = pins.len();
        if self.pins.total == 0 && count == 0 {
            return pane;
        }
        let total = self.pins.total.max(count as u64);
        let latest = pins.first().map(|p| {
            (
                p.id.clone(),
                one_line(&p.protection.preview(&rich_text::displayed(p))),
            )
        });
        let expandable = total > 1 || total > count as u64;
        pane.border_b_1()
            .border_color(tone(0xe6ecf2))
            .child(
                div()
                    .id("pinned-bar")
                    .test_support()
                    .h(px(48.))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .child(
                        div()
                            .w(px(3.))
                            .h(px(28.))
                            .flex_none()
                            .rounded_full()
                            .bg(tone(0x2484e8)),
                    )
                    .child(
                        div()
                            .id("pinned-preview")
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .when_some(latest, |d, (target, preview)| {
                                d.cursor_pointer()
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.pins.expanded = false;
                                        v.jump_to_event(target.clone(), w, cx);
                                    }))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tone(0x146fc8))
                                            .child(crate::tr::pinned_count_of(&count, total)),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .truncate()
                                            .text_color(tone(0x18191c))
                                            .child(preview),
                                    )
                            })
                            .when(count == 0, |d| {
                                d.when(self.older, |d| {
                                    d.cursor_pointer().on_click(
                                        cx.listener(|v, _, w, cx| v.load_older(w, cx)),
                                    )
                                })
                                .child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tone(0x146fc8))
                                        .child(format!("{} · {total}", crate::tr::pinned())),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .truncate()
                                        .text_color(tone(0x536980))
                                        .child(if self.older {
                                            crate::tr::load_another_page_of_history()
                                        } else {
                                            crate::tr::some_pinned_messages_are_unavailable()
                                        }),
                                )
                            }),
                    )
                    .when(expandable, |d| {
                        d.child(
                            view::tool(
                                "pins",
                                if self.pins.expanded {
                                    include_bytes!("icons/chevron-up.svg")
                                } else {
                                    include_bytes!("icons/chevron-down.svg")
                                },
                                crate::tr::pin(),
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.pins.expanded = !v.pins.expanded;
                                cx.notify();
                            })),
                        )
                    }),
            )
            .when(expandable && self.pins.expanded, |d| {
                d.child(
                    div()
                        .id("pinned-posts")
                        .opacity(self.motion.pins)
                        .border_t_1()
                        .border_color(tone(0xe6ecf2))
                        .px_3()
                        .py_1()
                        .max_h(px(160.))
                        .overflow_y_scroll()
                        .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                            v.pins.expanded = false;
                            cx.notify();
                        }))
                        .when(total > count as u64, |d| {
                            if self.older {
                                d.child(
                                    Button::new("earlier-pins")
                                        .compact()
                                        .label(crate::tr::load_another_page_of_history())
                                        .on_click(cx.listener(|v, _, w, cx| {
                                            v.pins.expanded = false;
                                            v.load_older(w, cx);
                                        })),
                                )
                            } else {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(tone(0x536980))
                                        .py_1()
                                        .child(crate::tr::some_pinned_messages_are_unavailable()),
                                )
                            }
                        })
                        .children(pins.into_iter().enumerate().map(|(i, post)| {
                            let target = post.id.clone();
                            let preview =
                                one_line(&post.protection.preview(&rich_text::displayed(post)));
                            div().h(px(34.)).overflow_hidden().child(
                                Button::new(("jump-pin", i))
                                    .ghost()
                                    .w_full()
                                    .h(px(32.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_left()
                                            .truncate()
                                            .child(preview),
                                    )
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.pins.expanded = false;
                                        v.jump_to_event(target.clone(), w, cx);
                                    })),
                            )
                        })),
                )
            })
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::Messenger;
    use gpui_kit::{TestAppContext, px, test::TestWindowExt};

    #[test]
    fn multiline_pinned_message_stays_compact_and_single_line() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            let mut page = crate::scroll::page(0..1, false);
            page.posts[0].pinned = true;
            page.posts[0].body = (1..=15)
                .map(|n| format!("Line {n} https://example.org/item/{n}"))
                .collect::<Vec<_>>()
                .join("\n\n");
            page.pin_count = 1;
            page.pinned_ids = vec![page.posts[0].id.clone()];
            v.show(page);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            let bar = w.find("pinned-bar").bounds();
            assert!(
                bar.size.height <= px(50.),
                "pinned bar height grew unexpectedly: {:?}",
                bar.size
            );
            assert!(w.try_find("pins").is_none());
        });
    }
}
