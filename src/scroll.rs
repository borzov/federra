use super::*;

pub(super) fn new() -> ListState {
    let list = ListState::new(0, ListAlignment::Bottom, px(480.));
    list.set_follow_mode(FollowMode::Tail);
    list
}

pub(super) fn update(list: &ListState, old: &[Post], header: bool, page: &History) {
    update_items(list, old, header, &page.posts, page.has_older);
}

pub(super) fn update_items(
    list: &ListState,
    old: &[Post],
    header: bool,
    next: &[Post],
    has_older: bool,
) {
    if header == has_older && old == next {
        return;
    }
    let top = list.logical_scroll_top();
    let following = list.is_following_tail();
    let count = next.len() + usize::from(has_older);
    if header == has_older && next.starts_with(old) {
        let start = list.item_count();
        list.splice(start..start, next.len() - old.len());
    } else if !old.is_empty() && next.ends_with(old) {
        // Only the first old row can change grouping after a prepend.
        list.splice(0..usize::from(header) + 1, count - old.len() + 1);
    } else {
        list.reset(count);
    }
    if following || next.is_empty() {
        list.set_follow_mode(FollowMode::Tail);
        return;
    }
    let index = top.item_ix.saturating_sub(usize::from(header));
    // If the visible message was redacted, anchor its successor at the top.
    let find = |item: &Post| next.iter().position(|p| p.id == item.id);
    let same = old.get(index).and_then(find);
    let target = same
        .or_else(|| old.get(index + 1).and_then(find))
        .unwrap_or_else(|| index.min(next.len() - 1));
    let keep_offset = same.is_some() && !(header && top.item_ix == 0);
    list.scroll_to(ListOffset {
        item_ix: target + usize::from(has_older),
        offset_in_item: if keep_offset {
            top.offset_in_item
        } else {
            px(0.)
        },
    });
}

#[cfg(any(test, feature = "desktop-tests"))]
pub(crate) fn page(ids: impl IntoIterator<Item = usize>, has_older: bool) -> History {
    let posts = ids
        .into_iter()
        .map(|n| Post {
            id: format!("${n}"),
            body: "same".into(),
            protection: element_native::MessageProtection::Plain,
            system: None,
            undecrypted: false,
            sender: "@a:example.org".into(),
            timestamp: 123,
            mine: false,
            seen: false,
            readers: Vec::new(),
            reader_count: 0,
            activity_count: 0,
            pinned: false,
            edited: false,
            reactions: Vec::new(),
            filename: None,
            file_size: None,
            media: None,
            duration_ms: None,
            coordinates: None,
            editable: false,
            forwardable: true,
            reply_to: None,
            thread_root: None,
            thread_replies: 0,
            thread_unread: 0,
            mentions_me: false,
            spans: vec![],
            poll: None,
        })
        .collect();
    History {
        people: Default::default(),
        first_unread: None,
        call_end: None,
        posts,
        has_older,
        can_pin: false,
        pin_count: 0,
        #[cfg(feature = "desktop")]
        pinned_ids: Vec::new(),
        #[cfg(feature = "desktop")]
        pinned_posts: Vec::new(),
        #[cfg(feature = "desktop")]
        pinned_remote: Vec::new(),
        pending: Vec::new(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    pub(crate) use super::page;
    use super::{History, ListOffset, ListState, new, px, update};
    use proptest::prelude::*;

    fn reading(old: &History, index: usize) -> ListState {
        let list = new();
        update(&list, &[], false, old);
        list.scroll_to(ListOffset {
            item_ix: index + usize::from(old.has_older),
            offset_in_item: px(17.),
        });
        list
    }

    #[test]
    fn follows_latest_until_user_scrolls_away() {
        let list = new();
        let initial = page(0..50, true);
        update(&list, &[], false, &initial);
        update(&list, &initial.posts, true, &page(1..51, true));
        assert!(list.is_following_tail());
        assert_eq!(list.logical_scroll_top().item_ix, 51);
    }

    #[test]
    fn deleted_anchor_moves_to_successor_without_old_pixel_offset() {
        let old = page(0..8, false);
        let list = reading(&old, 3);
        update(
            &list,
            &old.posts,
            false,
            &page([1, 2, 4, 5, 6, 7, 8], false),
        );
        assert_eq!(
            list.logical_scroll_top(),
            ListOffset {
                item_ix: 2,
                offset_in_item: px(0.)
            }
        );
    }

    #[test]
    fn removing_pagination_button_keeps_first_old_message_in_view() {
        let old = page(30..80, true);
        let list = reading(&old, 0);
        list.scroll_to(ListOffset::default());
        update(&list, &old.posts, true, &page(0..80, false));
        assert_eq!(list.logical_scroll_top().item_ix, 30);
    }

    #[cfg(feature = "desktop-tests")]
    use crate::Messenger;
    use gpui_kit::{
        AppContext, Context, Entity, IntoElement, Render, TestAppContext, VisualTestContext,
        Window, point, size, test::TestWindowExt,
    };

    struct TestChat(Entity<Messenger>);
    impl Render for TestChat {
        fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0
                .update(cx, |v, cx| v.timeline_list(w.viewport_size(), cx))
        }
    }

    #[test]
    fn short_history_allows_manual_loading_and_retry_after_failure() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.show(page(0..1, true));
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("older").is_some());
            view.update(cx, |v, cx| {
                v.loading_older = true;
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("older").is_none());
            view.update(cx, |v, cx| {
                v.loading_older = false;
                v.error = Some(crate::ChatError::Network);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("older").is_some());
        });
    }

    #[test]
    fn quote_return_tracks_the_original_event_after_prepend_and_keeps_reply() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.show(page(30..90, true));
                v.reply = Some("$63".into());
                v.scroll.scroll_to(ListOffset {
                    item_ix: 34,
                    offset_in_item: px(17.),
                });
                v.jump_to_event("$31".into(), w, cx);
                assert_eq!(v.scroll.logical_scroll_top().item_ix, 2);
                v.jump_to_event("$44".into(), w, cx);
                v.show(page(0..91, false));
                v.escape(w, cx);
                let restored = v.scroll.logical_scroll_top();
                assert_eq!(restored.item_ix, 63);
                assert_eq!(restored.offset_in_item, px(17.));
                assert_eq!(v.reply.as_deref(), Some("$63"));
                assert!(v.return_to.is_none() && v.found.is_none());
            })
        });
    }

    #[test]
    fn drag_selects_part_of_a_unicode_message_and_copies_it() {
        use gpui_kit::{InteractiveElement, ParentElement, Styled, base, div};
        struct TextScene(gpui_kit::FocusHandle);
        impl Render for TextScene {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let mut post = page(0..1, false).posts.remove(0);
                post.body = "Привет, мир! Доброе утро".into();
                div()
                    .size_full()
                    .track_focus(&self.0)
                    .child(crate::rich_text::body(&post, None, false))
            }
        }
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            let focus = cx.focus_handle();
            focus.focus(w, cx);
            let scene = cx.new(|_| TextScene(focus));
            base::Root::new(scene, w, cx)
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.drag(point(px(1.), px(10.)), point(px(58.), px(10.)), cx);
            w.render_frame(cx);
            let selection = base::TextSelection::selected_text(w, cx);
            assert!(
                selection.starts_with("При") && selection.len() < "Привет, мир! Доброе утро".len(),
                "{selection:?}"
            );
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-c"
                } else {
                    "ctrl-c"
                },
                cx,
            );
            assert_eq!(
                cx.read_from_clipboard().and_then(|item| item.text()),
                Some(selection.trim().to_owned())
            );
        });
    }

    #[test]
    fn selection_uses_timeline_order_and_drops_missing_posts() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (scene, cx) = app.add_window_view(|w, cx| {
            TestChat(cx.new(|cx| {
                let mut view = Messenger::new(w, cx);
                let mut history = page(0..3, false);
                history.posts[0].body = "Первое".into();
                history.posts[2].body = "Последнее".into();
                history.posts[2].mine = true;
                view.show(history);
                view
            }))
        });
        cx.update(|w, cx| {
            let view = scene.read(cx).0.clone();
            w.render_frame(cx);
            let size = w.find(("bubble", 0usize)).bounds().size;
            w.right_click(("bubble", 2usize), cx);
            scene.update(cx, |_, cx| cx.notify());
            w.render_frame(cx);
            w.click(("select", 2usize), cx);
            scene.update(cx, |_, cx| cx.notify());
            w.render_frame(cx);
            assert_eq!(
                w.find(("message-menu", 0usize)).bounds().left(),
                w.find(("message-menu", 2usize)).bounds().left()
            );
            assert_eq!(size, w.find(("bubble", 0usize)).bounds().size);
            w.click(("message-menu", 0usize), cx);
            view.update(cx, |v, cx| {
                assert_eq!(v.selected_posts.len(), 2);
                v.copy_posts(w, cx);
                assert!(v.selected_posts.is_empty());
                assert_eq!(
                    cx.read_from_clipboard()
                        .and_then(|item| item.text())
                        .as_deref(),
                    Some("Первое\nПоследнее")
                );
                v.toggle_post("$2", w, cx);
                v.show(page(0..2, false));
                assert!(v.selected_posts.is_empty());
                v.toggle_post("$1", w, cx);
                v.escape(w, cx);
                assert!(v.selected_posts.is_empty());
            });
        });
    }

    #[test]
    fn shift_range_selection_and_bulk_delete_confirmation() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            let mut history = page(0..5, false);
            history.posts[0].mine = true;
            history.posts[2].undecrypted = true;
            history.posts[3].mine = true;
            v.show(history);
            v
        });
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.toggle_post("$1", w, cx);
                assert_eq!(v.deletable_selection().count(), 0);
                v.end_selection(w, cx);
                v.toggle_post("$0", w, cx);
                assert_eq!(v.deletable_selection().count(), 1);
                assert_eq!(v.last_selected.as_deref(), Some("$0"));
                // Shift-select forward across an undecrypted message skips undecrypted.
                v.toggle_post_with_range("$3", true, w, cx);
                assert_eq!(v.selected_posts.len(), 3);
                assert_eq!(v.deletable_selection().count(), 2);
                assert!(v.selected_posts.contains("$0"));
                assert!(v.selected_posts.contains("$1"));
                assert!(!v.selected_posts.contains("$2"));
                assert!(v.selected_posts.contains("$3"));
                // Shift-select backward from $4 to $1.
                v.end_selection(w, cx);
                assert!(v.last_selected.is_none());
                v.toggle_post("$4", w, cx);
                v.toggle_post_with_range("$1", true, w, cx);
                assert_eq!(v.selected_posts.len(), 3);
                assert!(v.selected_posts.contains("$1"));
                assert!(v.selected_posts.contains("$3"));
                assert!(v.selected_posts.contains("$4"));
                // Escape cancels bulk-delete confirmation before leaving selection mode.
                v.confirm_bulk_delete = true;
                v.escape(w, cx);
                assert!(!v.confirm_bulk_delete);
                assert_eq!(v.selected_posts.len(), 3);
                v.escape(w, cx);
                assert!(v.selected_posts.is_empty());
                assert!(v.last_selected.is_none());
            });
        });
    }

    #[test]
    fn unread_jump_survives_prepend_and_returns_to_reading_after_sync() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            let mut history = page(20..150, true);
            history.first_unread = Some("$100".into());
            history.posts[82].mine = true;
            history.posts[83].thread_root = Some("$101".into());
            v.show(history);
            assert_eq!(v.first_unread.as_ref().unwrap().count, 48);
            v.scroll.scroll_to(ListOffset {
                item_ix: 11,
                offset_in_item: px(7.),
            });
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click("first-unread", cx);
            assert_eq!(view.read(cx).scroll.logical_scroll_top().item_ix, 81);
            view.update(cx, |_, cx| cx.notify());
            w.render_frame(cx);
            assert!(w.try_find("first-unread").is_some());
            view.update(cx, |v, cx| {
                let mut history = page(0..151, false);
                history.first_unread = Some("$100".into());
                v.show(history);
                assert_eq!(v.scroll.logical_scroll_top().item_ix, 100);
                v.escape(w, cx);
                assert_eq!(v.scroll.logical_scroll_top().item_ix, 30);
                assert_eq!(v.scroll.logical_scroll_top().offset_in_item, px(7.));
                cx.notify();
            });
            w.render_frame(cx);
            w.click("latest", cx);
            assert!(view.read(cx).scroll.is_following_tail());
            view.update(cx, |v, cx| {
                let mut history = page(0..152, false);
                history.first_unread = Some("$150".into());
                v.show(history);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("first-unread").is_some());
            view.update(cx, |v, cx| {
                v.show(page(0..152, false));
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("first-unread").is_none());
            assert!(w.try_find("latest").is_none());
        });
    }

    #[test]
    fn long_drafts_grow_wrap_scroll_and_shrink() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            let draft = view.read(cx).draft.clone();
            let original = w.find("record").bounds();
            let mut height = |text: &str| {
                draft.update(cx, |input, cx| input.set_value(text.to_owned(), w, cx));
                w.render_frame(cx);
                assert_eq!(draft.read(cx).value().as_ref(), text);
                let clip = w.find("pick-file").bounds();
                let action = w
                    .find(if text.is_empty() { "record" } else { "send" })
                    .bounds();
                assert_eq!(action.size, original.size);
                assert_eq!(action.center().x, original.center().x);
                assert_eq!(clip.center().y, action.center().y, "{clip:?} {action:?}");
                assert_eq!(clip.size, gpui_kit::size(px(32.), px(32.)));
                w.find("composer-row").bounds().size.height
            };
            let small = height("Привет");
            let large = height(&"абзац ".repeat(600));
            assert!(large > small + px(100.), "{small:?} {large:?}");
            assert_eq!(large, height(&"строка\n".repeat(150)));
            assert_eq!(small, height(""));
            assert!(large < w.viewport_size().height * 0.65);
        });
    }

    #[test]
    fn short_messages_share_a_line_with_time_and_keep_group_spacing() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            let mut history = page(0..3, false);
            history.posts[2].mine = true;
            v.show(history);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            let first = w.find(("bubble", 0usize)).bounds();
            let next = w.find(("bubble", 1usize)).bounds();
            let reply = w.find(("bubble", 2usize)).bounds();
            assert_eq!(next.left(), first.left());
            assert!(next.size.height < first.size.height);
            assert_eq!(reply.size.height, px(30.));
            assert!(
                (w.find("timeline").bounds().right() - reply.right() - px(10.)).abs() <= px(1.)
            );
            assert!((next.top() - first.bottom() - px(3.)).abs() <= px(1.));
            assert!((reply.top() - next.bottom() - px(5.)).abs() <= px(1.));
        });
    }

    #[test]
    fn chat_loading_preserves_geometry_and_tail_has_room_for_reactions() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            let mut history = page(0..100, false);
            let last = &mut history.posts[99];
            last.mine = true;
            last.body = "A message that is considerably wider than its reactions".into();
            last.reactions.push(element_native::Reaction {
                key: "👍".into(),
                count: 1,
                mine: true,
            });
            v.show(history);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            let timeline = w.find("timeline").bounds();
            view.update(cx, |v, cx| {
                v.busy = true;
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(timeline, w.find("timeline").bounds());
            let bubble = w.find(("bubble", 99usize)).bounds();
            let reactions = w.find(("reactions", 99usize)).bounds();
            let delivery = w.find(("delivery", 99usize)).bounds();
            assert!(bubble.bottom() <= timeline.bottom() - px(8.));
            assert!(reactions.size.height >= px(27.));
            assert!(reactions.origin.x <= bubble.origin.x + px(16.));
            assert!(reactions.right() < delivery.origin.x);
            assert!((reactions.center().y - delivery.center().y).abs() <= px(2.));
        });
        cx.simulate_resize(size(px(375.), px(480.)));
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.busy = false;
                let last = &mut v.posts[99];
                last.edited = true;
                last.reactions
                    .extend(["❤️", "🔥", "😂"].map(|key| element_native::Reaction {
                        key: key.into(),
                        count: 42,
                        mine: false,
                    }));
                v.scroll.remeasure();
                cx.notify();
            });
            w.render_frame(cx);
            let delivery = w.find(("delivery", 99usize)).bounds();
            assert!(delivery.right() < w.find(("bubble", 99usize)).bounds().right());
            w.click(("reactions", 99usize), cx);
            assert_eq!(view.read(cx).reaction_target.as_deref(), Some("$99"));
            w.render_frame(cx);
            let first = w.find(("react", 0usize)).bounds();
            let close = w.find("dismiss-reactions").bounds();
            assert!(first.top() >= close.bottom());
            assert!(first.bottom() <= px(480.));
            w.click("dismiss-reactions", cx);
            assert!(view.read(cx).reaction_target.is_none());
        });
    }

    #[test]
    fn full_message_menu_keeps_delete_inside_the_bottom_padding() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            let mut history = page(0..1, false);
            history.can_pin = true;
            history.posts[0].mine = true;
            history.posts[0].editable = true;
            v.show(history);
            v
        });
        cx.simulate_resize(size(px(720.), px(350.)));
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.right_click(("bubble", 0usize), cx);
            w.render_frame(cx);
            let menu = w.find("message-actions").bounds();
            assert!(w.find(("quick-reaction", 5usize)).bounds().right() <= menu.right());
            w.press("down", cx);
            assert!(view.read(cx).menu_focus.contains_focused(w, cx));
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(view.read(cx).action_menu.is_none());
            w.right_click(("bubble", 0usize), cx);
            w.render_frame(cx);
            let delete = w.find(("delete", 0usize)).bounds();
            assert!(
                delete.bottom() <= menu.bottom() - px(4.),
                "{menu:?} {delete:?}"
            );
            assert!(menu.origin.y >= px(0.));
            assert!(menu.bottom() <= w.viewport_size().height);
            w.click(("delete", 0usize), cx);
            assert_eq!(view.read(cx).pending_delete.as_deref(), Some("$0"));
        });
    }

    #[test]
    fn quick_reply_keeps_draft_and_disappears_during_selection() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (scene, cx) = app.add_window_view(|w, cx| {
            TestChat(cx.new(|cx| {
                let mut v = Messenger::new(w, cx);
                let mut history = page(0..2, false);
                history.posts[1].mine = true;
                v.show(history);
                v.draft
                    .update(cx, |f, cx| f.set_value("partly written", w, cx));
                v
            }))
        });
        cx.update(|w, cx| {
            let view = scene.read(cx).0.clone();
            w.render_frame(cx);
            let before = w.find(("bubble", 1usize)).bounds();
            w.hover(("bubble", 1usize), cx);
            w.render_frame(cx);
            assert_eq!(before, w.find(("bubble", 1usize)).bounds());
            let reply_button = w.find(("quick-reply", 1usize)).bounds();
            w.click(("quick-reply", 1usize), cx);
            assert_eq!(view.read(cx).reply.as_deref(), Some("$1"));
            assert_eq!(
                view.read(cx).draft.read(cx).value().as_ref(),
                "partly written"
            );
            view.update(cx, |v, cx| v.toggle_post("$0", w, cx));
            scene.update(cx, |_, cx| cx.notify());
            w.render_frame(cx);
            assert!(w.try_find(("quick-reply", 1usize)).is_none());
            let selector = w.find(("message-menu", 1usize)).bounds();
            assert_eq!(reply_button.size, selector.size);
            assert_eq!(selector.left(), px(10.));
            assert_eq!(
                selector.left(),
                w.find(("message-menu", 0usize)).bounds().left()
            );
            assert_eq!(before, w.find(("bubble", 1usize)).bounds());
        });
    }

    #[test]
    fn only_the_selected_message_exposes_actions() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (scene, cx) = app.add_window_view(|w, cx| {
            TestChat(cx.new(|cx| {
                let mut view = Messenger::new(w, cx);
                let mut history = page(0..2, false);
                history.posts[1].undecrypted = true;
                view.show(history);
                view
            }))
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(("reply", 0usize)).is_none());
            let bounds = window.find(("bubble", 0usize)).bounds();
            window.right_click(("bubble", 0usize), cx);

            scene.update(cx, |_, cx| cx.notify());
            window.render_frame(cx);
            assert!(window.try_find(("reply", 0usize)).is_some());
            assert!(window.try_find(("quick-reaction", 0usize)).is_some());
            assert!(window.try_find(("reply", 1usize)).is_none());
            assert_eq!(bounds, window.find(("bubble", 0usize)).bounds());
            window.click(("copy", 0usize), cx);
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some("same")
            );
            scene.update(cx, |_, cx| cx.notify());
            window.render_frame(cx);
            assert!(window.try_find(("reply", 0usize)).is_none());
            let before = window.find(("bubble", 1usize)).bounds();
            window.hover(("bubble", 1usize), cx);
            window.render_frame(cx);
            let menu = window.find(("message-menu", 1usize)).bounds();
            assert!(menu.left() >= before.right());
            assert_eq!(before, window.find(("bubble", 1usize)).bounds());
            window.click(("message-menu", 1usize), cx);
            scene.update(cx, |_, cx| cx.notify());
            window.render_frame(cx);
            assert!(window.try_find(("reply", 1usize)).is_some());
            assert!(window.try_find(("copy", 1usize)).is_none());
            assert!(window.try_find(("quick-reaction", 0usize)).is_none());
            window.click(("reply", 1usize), cx);
            assert_eq!(scene.read(cx).0.read(cx).reply.as_deref(), Some("$1"));
            assert!(scene.read(cx).0.read(cx).action_menu.is_none());
            window.right_click(("bubble", 1usize), cx);
            scene.read(cx).0.clone().update(cx, |v, _| {
                assert!(v.action_menu.is_some());
                v.pending_delete = Some("$1".into());
                v.show(page(0..1, false));
                assert!(v.action_menu.is_none() && v.pending_delete.is_none());
            });
        });
    }

    #[test]
    fn cancel_button_renders_while_the_message_is_in_flight() {
        struct Outbox(Entity<Messenger>);
        impl Render for Outbox {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.0
                    .update(cx, |v, cx| v.pending_messages(cx).into_any_element())
            }
        }
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            Outbox(cx.new(|cx| {
                let mut v = Messenger::new(w, cx);
                let room = crate::view::tests::room();
                v.current = Some(room.clone());
                v.local_echo(&room.id, "a".into(), "One".into(), None);
                v.motion.outgoing = Some(crate::motion::Outgoing::new(
                    "a".into(),
                    "One".into(),
                    Default::default(),
                ));
                v
            }))
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.hover(("cancel-send", 0usize), cx);
            w.render_frame(cx);
            assert!(w.try_find(("cancel-send", 0usize)).is_some());
        });
    }

    #[test]
    fn queued_text_uses_a_right_aligned_bubble_until_delivery_or_failure() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.appearance.motion = crate::motion::Mode::Off;
            let room = crate::view::tests::room();
            v.current = Some(room.clone());
            v.local_echo(&room.id, "a".into(), "One".into(), None);
            v.local_echo(&room.id, "b".into(), "One\nSecond line\nThree".into(), None);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            let one = w.find(("pending-bubble", 0usize)).bounds();
            let three = w.find(("pending-bubble", 1usize)).bounds();
            assert!(three.size.height > one.size.height);
            assert_eq!(three.right(), w.find("timeline").bounds().right() - px(10.));
            assert!(w.try_find(("cancel-send", 1usize)).is_some());
            view.update(cx, |v, cx| {
                v.pending[1].failed = true;
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find(("retry-send", 1usize)).is_some());
            assert!(w.try_find(("cancel-send", 1usize)).is_some());
            view.update(cx, |v, cx| {
                let mut next = page(0..2, false);
                next.posts[1].mine = true;
                next.posts[1].body.clone_from(&v.pending[1].body);
                v.show(next);
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find(("bubble", 1usize)).bounds(), three);
            assert!(w.try_find(("pending-bubble", 1usize)).is_none());
        });
    }

    #[test]
    fn recent_history_is_scoped_to_the_room_and_account() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, _) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            let mut a = crate::view::tests::room();
            a.id = "a".into();
            let mut b = a.clone();
            b.id = "b".into();
            v.current = Some(a.clone());
            v.show(page(1..3, true));
            v.switch_history("b", true);
            assert!(v.posts.is_empty());
            v.current = Some(b);
            v.show(page(10..11, false));
            v.switch_history("a", true);
            assert_eq!(v.posts[0].id, "$1");
            assert_eq!(v.scroll.item_count(), 3);
            v.current = Some(a);
            v.account_epoch += 1;
            v.switch_history("b", true);
            assert!(v.posts.is_empty());
            v
        });
    }

    #[test]
    fn history_placeholder_waits_for_slow_loads_without_moving_the_timeline() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.begin_history(cx);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("history-placeholder").is_none());
        });
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(110));
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.render_frame(cx);
            let bounds = w.find("timeline").bounds();
            assert!(w.try_find("history-placeholder").is_some());
            view.update(cx, |v, cx| {
                v.show(page(0..1, false));
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(bounds, w.find("timeline").bounds());
            assert!(w.try_find("history-placeholder").is_none());
            assert!(w.try_find(("bubble", 0usize)).is_some());
        });
    }

    #[test]
    fn outgoing_keeps_its_destination_between_queue_and_sync() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.current = Some(crate::view::tests::room());
            v.show(page(0..2, false));
            let room = v.current.as_ref().unwrap().id.clone();
            v.local_echo(&room, "txn".into(), "same".into(), None);
            v.motion.outgoing = Some(crate::motion::Outgoing::new(
                "txn".into(),
                "same".into(),
                Default::default(),
            ));
            v.show(page(0..2, false));
            assert_eq!(v.pending.len(), 1);
            v.motion.outgoing.as_mut().unwrap().id = "$2".into();
            let mut next = page(0..3, false);
            next.posts[2].mine = true;
            v.show(next);
            assert!(v.pending.is_empty());
            v
        });
        cx.update(|_, _| ());
    }

    #[test]
    fn confirming_a_queued_message_does_not_move_history_twice() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut view = Messenger::new(w, cx);
            view.preview = true;
            view.current = Some(crate::view::tests::room());
            view.show(page(0..20, false));
            let id = view.current.as_ref().unwrap().id.clone();
            view.local_echo(&id, "txn".into(), "Тест".into(), None);
            view
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            let before = w.find(("bubble", 19usize)).bounds().top();
            let composer = w.find("composer-row").bounds();
            view.update(cx, |v, cx| {
                let mut next = page(0..21, false);
                next.posts[20].mine = true;
                next.posts[20].body = "Тест\nВторая строка\nТретья строка".into();
                v.show(next);
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(composer, w.find("composer-row").bounds());
            let start = w.find(("bubble", 19usize)).bounds().top();
            if w.is_visible() && !cx.reduce_motion() {
                assert_eq!(before, start);
            }
            view.update(cx, |v, cx| {
                v.appearance.motion = crate::motion::Mode::Off;
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.find(("bubble", 19usize)).bounds().top() < before);
            assert_eq!(composer, w.find("composer-row").bounds());
        });
    }

    #[test]
    fn new_tail_moves_previous_bubbles_by_the_revealed_height() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (scene, cx) = app.add_window_view(|w, cx| {
            TestChat(cx.new(|cx| {
                let mut view = Messenger::new(w, cx);
                view.show(page(0..20, false));
                view
            }))
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            let before = w.find(("bubble", 19usize)).bounds().top();
            let mut draw = |progress: f32| {
                scene.update(cx, |chat, cx| {
                    chat.0.update(cx, |view, _| {
                        if view.posts.len() == 20 {
                            let mut next = page(0..21, false);
                            next.posts[20].body = "Первая строка\nВторая строка".into();
                            view.show(next);
                        }
                        view.motion.tail.progress = progress;
                    });
                    cx.notify();
                });
                w.render_frame(cx);
                w.find(("bubble", 19usize)).bounds().top()
            };
            let start = draw(0.);
            let half = draw(0.5);
            let end = draw(1.);
            assert_eq!(before, start);
            assert!(start > half && half > end, "{start:?} {half:?} {end:?}");
            assert!(((start - half) - (half - end)).abs() <= px(1.));
        });
    }

    #[test]
    fn native_list_only_measures_near_the_viewport_and_keeps_variable_height_rows_stable() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let cx = app.add_empty_window();
        let view = cx.update(|window, cx| cx.new(|cx| Messenger::new(window, cx)));
        let populate = |cx: &mut VisualTestContext, start, end| {
            let mut history = page(start..end, start > 0);
            for (i, post) in history.posts.iter_mut().enumerate() {
                post.mine = (start + i) % 2 == 0;
                post.body = "Строка текста\n".repeat(1 + (start + i) % 4);
            }
            view.update(cx, |v, _| {
                v.show(history);
                v.scroll.clone()
            })
        };
        let scene = cx.new(|_| TestChat(view.clone()));
        let draw = |cx: &mut VisualTestContext| {
            cx.draw(point(px(0.), px(0.)), size(px(480.), px(600.)), |_, _| {
                scene.clone().into_any_element()
            });
        };
        let list = populate(cx, 50, 10050);
        list.scroll_to(ListOffset {
            item_ix: 501,
            offset_in_item: px(17.),
        });
        draw(cx);
        let before = list.bounds_for_item(501).expect("visible row");
        assert!(before.size.height > px(17.));
        assert!(list.bounds_for_item(9000).is_none());
        assert_ne!(
            before.size.height,
            list.bounds_for_item(502).unwrap().size.height
        );
        populate(cx, 0, 10051);
        draw(cx);
        assert_eq!(list.bounds_for_item(550).unwrap(), before);
        assert!(!list.is_following_tail());

        let mut frames = Vec::new();
        for _ in 0..60 {
            let start = std::time::Instant::now();
            list.scroll_by(px(48.));
            draw(cx);
            frames.push(start.elapsed());
        }
        let top = list.logical_scroll_top();
        assert!(top.item_ix > 550 && top.item_ix < 700);
        assert!(list.bounds_for_item(top.item_ix).is_some());
        assert!(list.bounds_for_item(9000).is_none());
        frames.sort();
        eprintln!(
            "GPUI headless 480x600, 60 frames: median={:?}, p95={:?}",
            frames[30], frames[56]
        );
        list.set_follow_mode(gpui_kit::FollowMode::Tail);
        draw(cx);
        assert!(list.is_following_tail());
        assert_eq!(list.logical_scroll_top().item_ix, list.item_count());
    }

    proptest! {
        #[test]
        fn preserves_event_and_offset_during_prepend_and_live_sync(
            index in 0..50usize, count in 0..51usize, appended in 0..30usize, header in any::<bool>()
        ) {
            let old = page(50..100, true);
            let list = reading(&old, index);
            let next = page(50-count..100+appended, header);
            update(&list, &old.posts, true, &next);
            let top = list.logical_scroll_top();
            prop_assert_eq!(list.item_count(), next.posts.len()+usize::from(header));
            prop_assert_eq!(top.item_ix, index+count+usize::from(header));
            prop_assert_eq!(top.offset_in_item,px(17.));
            prop_assert!(!list.is_following_tail());
        }
    }
}
