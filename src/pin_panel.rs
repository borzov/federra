use super::*;

#[derive(Default)]
pub(super) struct Pins {
    pub(super) allowed: bool,
    pub(super) total: u64,
    pub(super) expanded: bool,
    pub(super) confirm: Option<(String, bool)>,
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
                .p_2()
                .child(div().truncate().child(post.protection.preview(&post.body)))
                .child(
                    Button::new("confirm-pin")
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
                )
                .child(
                    Button::new("cancel-pin")
                        .label(crate::tr::cancel())
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.pins.confirm = None;
                            cx.notify();
                        })),
                );
        }
        let pins = self
            .posts
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, p)| p.pinned);
        let count = pins.clone().count();
        if self.pins.total == 0 {
            return pane;
        }
        pane.child(
            Button::new("pins")
                .compact()
                .label(crate::tr::pinned_count_of(&count, self.pins.total))
                .on_click(cx.listener(|v, _, _, cx| {
                    v.pins.expanded = !v.pins.expanded;
                    cx.notify();
                })),
        )
        .when(self.pins.expanded, |d| {
            d.child(
                div()
                    .id("pinned-posts")
                    .opacity(self.motion.pins)
                    .max_h(px(150.))
                    .overflow_y_scroll()
                    .when(self.pins.total > count as u64, |d| {
                        if self.older {
                            d.child(
                                Button::new("earlier-pins")
                                    .compact()
                                    .label(crate::tr::load_another_page_of_history())
                                    .on_click(cx.listener(|v, _, w, cx| v.load_older(w, cx))),
                            )
                        } else {
                            d.child(crate::tr::some_pinned_messages_are_unavailable())
                        }
                    })
                    .children(pins.map(|(i, post)| {
                        let target = post.id.clone();
                        div().child(
                            Button::new(("jump-pin", i))
                                .ghost()
                                .label(
                                    post.protection
                                        .preview(&post.body)
                                        .chars()
                                        .take(50)
                                        .collect::<String>(),
                                )
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(index) =
                                        v.posts.iter().position(|p| p.id == target && p.pinned)
                                    {
                                        v.scroll.scroll_to(ListOffset {
                                            item_ix: index + usize::from(v.older),
                                            offset_in_item: px(0.),
                                        });
                                    }
                                    v.pins.expanded = false;
                                    cx.notify();
                                })),
                        )
                    })),
            )
        })
    }
}
