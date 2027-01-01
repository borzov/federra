//! Incoming sync updates never take the composer or navigation lock.
use super::*;

impl Messenger {
    pub(super) fn watch_drafts(
        &mut self,
        session: &Session,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.draft_watch.is_some() {
            return;
        }
        let mut status = session.draft_status();
        self.draft_watch = Some(cx.spawn_in(window, async move |this, cx| {
            while status.changed().await.is_ok() {
                if this.update_in(cx, |_, _, cx| cx.notify()).is_err() {
                    break;
                }
            }
        }));
    }

    pub(super) fn listen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        let feed = session.sync_feed();
        let client = session.clone();
        self.desktop.ready = false;
        cx.spawn_in(window, async move |this, cx| {
            let prefs = cx
                .background_spawn(async move {
                    #[cfg(target_os = "macos")]
                    {
                        client.mac_notice_settings()
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        client.notice_settings()
                    }
                })
                .await;
            let _ = this.update_in(cx, |v, w, cx| {
                let Some(session) = v
                    .session
                    .clone()
                    .filter(|s| Arc::ptr_eq(&s.sync_feed(), &feed))
                else {
                    return;
                };
                v.desktop.settings = prefs.unwrap_or_else(|error| {
                    v.error = Some(error);
                    Default::default()
                });
                #[cfg(target_os = "macos")]
                if v.desktop.settings.delivery != element_native::Delivery::Off {
                    v.check_notification_access(true, w, cx);
                }
                v.watch_feed(feed, w, cx);
                v.load_background(session, w, cx);
            });
        })
        .detach();
    }

    pub(super) fn watch_feed(
        &self,
        feed: Arc<element_native::SyncFeed>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let mut checked = false;
            while let Some(state) = feed.next().await {
                let active = this.update_in(cx, |view, window, cx| {
                    let Some(session) = &view.session else {
                        return false;
                    };
                    if !Arc::ptr_eq(&session.sync_feed(), &feed) {
                        return view.background_update(&feed, state, window, cx);
                    }
                    if state == Connection::Online && !checked {
                        checked = true;
                        view.check_recovery(session.clone(), window, cx);
                    }
                    view.connection = Some(state);
                    if state == Connection::Expired {
                        view.desktop.reset();
                        view.clear_transient_state(window, cx);
                    }
                    if state != Connection::Expired {
                        let active = view
                            .reading_latest(window.is_window_active())
                            .map(|chat| chat.id.clone());
                        view.deliver(
                            &view.desktop.settings.tag,
                            feed.take_notices(
                                element_native::protected_delivery(
                                    view.desktop.settings.delivery,
                                    view.privacy.locked,
                                ),
                                active,
                            ),
                            window,
                            cx,
                        );
                        view.refresh(window, cx);
                    }
                    cx.notify();
                    true
                });
                if !matches!(active, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn reading_latest(&self, active: bool) -> Option<&Chat> {
        self.current.as_ref().filter(|_| {
            active
                && !self.privacy.locked
                && self.panel == Panel::Chats
                && !self.rooms_only
                && !self.timeline_obscured()
                && self.scroll.is_following_tail()
        })
    }

    pub(super) fn receipt_target(&self) -> Option<(usize, &str)> {
        let index = self
            .posts
            .iter()
            .rposition(|p| matches!(p.system, None | Some(element_native::SystemEvent::Call)))?;
        Some((
            index,
            self.call_end.as_deref().unwrap_or(&self.posts[index].id),
        ))
    }

    fn auto_read_target(&self, active: bool) -> Option<&str> {
        if self.connection != Some(Connection::Online)
            || self.loading_history
            || self.query.is_some()
            || self.read_target.is_some()
        {
            return None;
        }
        let chat = self.reading_latest(active)?;
        let (index, target) = self.receipt_target()?;
        if index + 1 < self.posts.len()
            && self
                .scroll
                .bounds_for_item(index + usize::from(self.older))
                .is_none_or(|bounds| !bounds.intersects(&self.scroll.viewport_bounds()))
        {
            return None;
        }
        // The server can count notifications even without a loaded receipt boundary.
        let start = if let Some(unread) = &self.first_unread {
            unread.index
        } else {
            if chat.unread == 0 {
                return None;
            }
            0
        };
        (!self.posts.get(start..)?.iter().any(|p| p.undecrypted)).then_some(target)
    }

    fn should_load_older(&mut self) -> bool {
        // Rearm only after leaving the top, even if a page was empty or failed.
        if self.scroll.is_following_tail() || self.scroll.logical_scroll_top().item_ix > 5 {
            self.auto_older = false;
            return false;
        }
        if self.auto_older
            || !self.older
            || self.loading_older
            || self.loading_history
            || self.panel != Panel::Chats
            || self.rooms_only
            || self.timeline_obscured()
            || self.connection == Some(Connection::Expired)
        {
            return false;
        }
        self.auto_older = true;
        true
    }

    pub(super) fn schedule_older(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.should_load_older() {
            self.load_older(w, cx);
        }
    }

    pub(super) fn schedule_read(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.auto_read_target(w.is_window_active()) else {
            self.auto_read = None;
            return;
        };
        if self.auto_read.as_deref() == Some(target) {
            return;
        }
        let (Some(session), Some(chat), Some(timeline)) =
            (self.session.clone(), &self.current, self.timeline.clone())
        else {
            return;
        };
        let target = target.to_owned();
        let id = chat.id.clone();
        #[cfg(target_os = "macos")]
        let tag = self.desktop.settings.tag.clone();
        self.auto_read = Some(target.clone());
        let visibility = if self.appearance.public_receipts {
            element_native::ReadVisibility::Public
        } else {
            element_native::ReadVisibility::Private
        };
        let delay = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(500));
        cx.spawn_in(w, async move |this, cx| {
            delay.await;
            let visible = this.update_in(cx, |v, w, _| {
                v.timeline
                    .as_ref()
                    .is_some_and(|t| Arc::ptr_eq(t, &timeline))
                    && v.auto_read_target(w.is_window_active()) == Some(target.as_str())
                    && v.scroll.viewport_bounds().size.height > px(0.)
            });
            if matches!(visible, Ok(true)) {
                let event = target.clone();
                let result = cx
                    .background_spawn(async move {
                        #[cfg(target_os = "macos")]
                        let before = std::time::SystemTime::now();
                        let result = session.mark_read(id.clone(), event, visibility);
                        #[cfg(target_os = "macos")]
                        if result.is_ok() {
                            desktop_notifications::clear_read(&id, &tag, before);
                        }
                        result
                    })
                    .await;
                if result.is_ok() {
                    return;
                }
            }
            // Let the next sync or redraw retry, without blocking the composer.
            let _ = this.update_in(cx, |v, _, _| {
                if v.timeline
                    .as_ref()
                    .is_some_and(|t| Arc::ptr_eq(t, &timeline))
                    && v.auto_read.as_ref() == Some(&target)
                {
                    v.auto_read = None;
                }
            });
        })
        .detach();
    }

    pub(super) fn offer_recovery(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.recovery_deferred = self.busy;
        if !self.busy
            && self.panel == Panel::Chats
            && !self.has_modal_overlay()
            && self.connection != Some(Connection::Expired)
        {
            self.panel = Panel::Recover;
            self.recovery.update(cx, |f, cx| f.focus(w, cx));
            cx.notify();
        }
    }

    pub(super) fn check_recovery(
        &self,
        session: Arc<Session>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let epoch = self.account_epoch;
        let client = session.clone();
        let task = cx.background_spawn(async move {
            let needed = client.needs_recovery();
            let trusted = matches!(needed, Ok(true))
                && client
                    .devices()
                    .is_ok_and(|devices| devices.iter().any(|d| !d.current && d.verified));
            (needed, trusted)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (needed, trusted) = task.await;
            let _ = this.update_in(cx, |v, w, cx| {
                if epoch != v.account_epoch
                    || !v.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, &session))
                    || v.connection == Some(Connection::Expired)
                {
                    return;
                }
                v.trusted_device = trusted;
                v.recovery_pending = !matches!(needed, Ok(false));
                if matches!(needed, Ok(true)) {
                    v.offer_recovery(w, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_rooms(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rooms_loading.is_some() {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let revision = self.revision;
        self.rooms_loading = Some(revision);
        let online = self.connection == Some(Connection::Online);
        let task = cx.background_spawn(async move { session.cached_chats() });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |view, w, cx| {
                if view.rooms_loading != Some(revision) {
                    return;
                }
                view.rooms_loading = None;
                match result {
                    Ok(rooms) => {
                        if online
                            && revision == view.revision
                            && view.connection == Some(Connection::Online)
                        {
                            view.desktop.rooms_updated(&rooms);
                        }
                        if let Some(chat) = &mut view.current {
                            chat.unread = rooms
                                .iter()
                                .find(|r| r.id == chat.id)
                                .map_or(0, |r| r.unread);
                        }
                        view.replace_rooms(rooms);
                        if revision == view.revision && online {
                            view.sync_space_page(w, cx);
                        }
                        view.follow_notice(w, cx);
                    }
                    Err(ChatError::Cancelled) => return view.refresh_rooms(w, cx),
                    Err(error) => view.error = Some(error),
                }
                if revision != view.revision {
                    view.refresh_rooms(w, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.is_none() || self.connection == Some(Connection::Expired) {
            return;
        }
        self.recent_history = None;
        self.revision += 1;
        self.refresh_search_blocks(window, cx);
        self.refresh_rooms(window, cx);
        self.refresh_history(None, window, cx);
    }

    pub(super) fn begin_history(&mut self, cx: &mut Context<Self>) {
        self.loading_history = true;
        if self.posts.is_empty() {
            let timer = cx
                .background_executor()
                .timer(std::time::Duration::from_millis(100));
            self.history_delay = Some(cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |v, cx| {
                    v.history_delay = None;
                    cx.notify();
                });
            }));
        }
    }

    pub(super) fn refresh_history(
        &mut self,
        saved: Option<(String, Pixels)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading_history || self.connection == Some(Connection::Expired) {
            return;
        }
        let (Some(timeline), Some(session)) = (self.timeline.clone(), self.session.clone()) else {
            return;
        };
        self.begin_history(cx);
        let revision = self.revision;
        let current = timeline.clone();
        let anchor = saved.as_ref().map(|(id, _)| id.clone()).or_else(|| {
            self.posts
                .first()
                .filter(|_| !self.scroll.is_following_tail())
                .map(|p| p.id.clone())
        });
        let discussion = self
            .thread
            .as_ref()
            .map(|t| (t.room.clone(), t.root.clone()));
        let task = cx.background_spawn(async move {
            let history = timeline.load_with_transactions(false, anchor);
            let replies = discussion.map(|(room, root)| {
                let posts = session.thread_history(room, root.clone());
                (root, posts)
            });
            (history, replies)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |view, w, cx| {
                if view.connection == Some(Connection::Expired)
                    || !view
                        .timeline
                        .as_ref()
                        .is_some_and(|t| Arc::ptr_eq(t, &current))
                {
                    return;
                }
                view.loading_history = false;
                view.history_delay = None;
                if revision != view.revision {
                    view.refresh_history(saved, w, cx);
                    return;
                }
                let (history, replies) = result;
                if let Some((root, posts)) = replies
                    && let Some(t) = &mut view.thread
                    && t.root == root
                {
                    match posts {
                        Ok(posts) => t.update(posts),
                        Err(error) => {
                            view.thread = None;
                            view.error = Some(error);
                        }
                    }
                }
                match history {
                    Ok((page, delivered)) => {
                        if let Some(send) = &mut view.motion.outgoing
                            && let Some(event) = delivered.get(&send.id)
                        {
                            send.id = event.clone();
                        }
                        view.show(page);
                        view.maybe_fetch_pinned(cx);
                        if let Some((id, offset)) = saved {
                            view.return_to = Some(chat_header::ReadingPosition::Event(id, offset));
                            view.return_to_reading(cx);
                        }
                    }
                    Err(ChatError::MissingRoom) => {
                        view.player = None;
                        view.current = None;
                        view.recent_history = None;
                        view.media = None;
                        if let Some(request) = &view.transfer {
                            request.cancel();
                        }
                        view.poll_draft = None;
                        view.pins = Default::default();
                        view.close_search();
                        view.suggestions = Default::default();
                        view.thread = None;
                        view.timeline = None;
                        view.clear_selection_state();
                        base::TextSelection::clear(w, cx);
                        view.people = Default::default();
                        view.posts.clear();
                        view.pending.clear();
                    }
                    Err(error) => view.error = Some(error),
                }
                view.follow_notice(w, cx);
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Connection, Messenger, Panel, Unread};
    use gpui_kit::{FollowMode, ListOffset, TestAppContext};

    #[test]
    fn scroll_requests_one_page_per_visit_to_the_top() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.update(|_, cx| {
            view.update(cx, |v, _| {
                v.panel = Panel::Chats;
                v.connection = Some(Connection::Online);
                v.show(crate::scroll::page(50..52, true));
                assert!(!v.should_load_older());

                v.show(crate::scroll::page(50..100, true));
                v.scroll.scroll_to(ListOffset::default());
                v.loading_history = true;
                assert!(!v.should_load_older());
                v.loading_history = false;
                v.loading_older = true;
                assert!(!v.should_load_older());
                v.loading_older = false;
                assert!(v.should_load_older());
                assert!(!v.should_load_older());

                v.show(crate::scroll::page(49..100, true));
                assert!(!v.should_load_older());
                v.show(crate::scroll::page(20..100, true));
                assert!(!v.should_load_older());
                v.scroll.scroll_to(ListOffset::default());
                assert!(v.should_load_older());
                v.show(crate::scroll::page(0..100, false));
                assert!(!v.should_load_older());
                v.scroll.scroll_to(ListOffset::default());
                assert!(!v.should_load_older());
            })
        });
    }

    #[test]
    fn auto_read_requires_visible_tail_and_includes_our_reply() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.update(|_, cx| {
            view.update(cx, |v, _| {
                let mut room = crate::view::tests::room();
                room.unread = 1;
                v.current = Some(room);
                v.connection = Some(Connection::Online);
                v.panel = Panel::Chats;
                v.show(crate::scroll::page(0..3, false));
                assert_eq!(v.auto_read_target(true), Some("$2"));
                assert_eq!(v.auto_read_target(false), None);
                v.rooms_only = true;
                assert_eq!(v.auto_read_target(true), None);
                v.rooms_only = false;
                v.panel = Panel::Account;
                assert_eq!(v.auto_read_target(true), None);
                v.panel = Panel::Chats;
                v.scroll.scroll_to(ListOffset::default());
                assert_eq!(v.auto_read_target(true), None);
                v.scroll.set_follow_mode(FollowMode::Tail);
                v.posts[2].system = Some(element_native::SystemEvent::Call);
                assert_eq!(v.auto_read_target(true), Some("$2"));
                v.call_end = Some("$end".into());
                assert_eq!(v.auto_read_target(true), Some("$end"));
                v.posts[1].undecrypted = true;
                assert_eq!(v.auto_read_target(true), None);
                v.posts[1].undecrypted = false;
                v.call_end = None;
                v.posts[2].system = Some(element_native::SystemEvent::Membership { target: None });
                assert_eq!(v.auto_read_target(true), None);
                v.posts[2].system = None;
                v.posts[2].mine = true;
                assert_eq!(v.auto_read_target(true), Some("$2"));
                v.posts[1].undecrypted = true;
                assert_eq!(v.auto_read_target(true), None);
                v.posts[1].undecrypted = false;
                v.current.as_mut().unwrap().unread = 0;
                assert_eq!(v.auto_read_target(true), None);
                v.first_unread = Some(Unread { index: 1, count: 1 });
                assert_eq!(v.auto_read_target(true), Some("$2"));
            });
        });
    }

    #[test]
    fn run_discards_callbacks_after_mid_flight_expiry_but_allows_account_change() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        let applied = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let applied_copy = applied.clone();
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.connection = Some(Connection::Online);
                v.run(
                    w,
                    cx,
                    || Ok(()),
                    move |_, (), _, _| {
                        applied_copy.store(true, std::sync::atomic::Ordering::SeqCst);
                    },
                );
                assert!(v.busy);
                v.connection = Some(Connection::Expired);
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let v = view.read(cx);
            assert!(!v.busy);
            assert!(!applied.load(std::sync::atomic::Ordering::SeqCst));
        });

        let cleared = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cleared_copy = cleared.clone();
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.connection = Some(Connection::Online);
                v.run_account_change(
                    w,
                    cx,
                    || Ok(()),
                    move |_, (), _, _| {
                        cleared_copy.store(true, std::sync::atomic::Ordering::SeqCst);
                    },
                );
                assert!(v.changing_account);
                v.connection = Some(Connection::Expired);
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let v = view.read(cx);
            assert!(!v.busy);
            assert!(!v.changing_account);
            assert!(cleared.load(std::sync::atomic::Ordering::SeqCst));
        });
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.connection = Some(Connection::Online);
                v.run(
                    w,
                    cx,
                    || Ok(()),
                    |_, _, _, _| panic!("old generation applied"),
                );
                v.account_epoch += 2;
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert!(view.read(cx).busy));
    }

    #[test]
    fn clear_transient_state_resets_menus_spoilers_edits_and_room_settings() {
        use gpui_kit::{AppContext, Point};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                let edit = cx.new(|cx| Messenger::message_input(w, cx));
                v.editing = Some(("$e1".into(), edit));
                v.action_menu = Some(("$e1".into(), Point::default()));
                v.room_menu = Some(("!r:ex".into(), Point::default()));
                v.pending_delete = Some("$e1".into());
                v.reaction_target = Some("$e1".into());
                v.reader_list = Some(("$e1".into(), true));
                v.revealed_spoilers.insert("$e1:0".into());
                v.pins.total = 3;
                v.pins.allowed = true;
                v.first_unread = Some(Unread { index: 0, count: 2 });
                v.recovery
                    .update(cx, |f, cx| f.set_value("secret-key", w, cx));

                v.clear_transient_state(w, cx);

                assert!(v.room_settings.is_none());
                assert!(v.editing.is_none());
                assert!(v.action_menu.is_none());
                assert!(v.room_menu.is_none());
                assert!(v.pending_delete.is_none());
                assert!(v.reaction_target.is_none());
                assert!(v.reader_list.is_none());
                assert!(v.revealed_spoilers.is_empty());
                assert_eq!(v.pins.total, 0);
                assert!(!v.pins.allowed);
                assert!(v.first_unread.is_none());
                assert_eq!(v.recovery.read(cx).value().as_ref(), "");
            });
        });
    }

    #[test]
    fn opening_action_menu_clears_other_popups_and_forward_obscures_timeline() {
        use gpui_kit::Point;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.room_menu = Some(("!r:ex".into(), Point::default()));
                v.reaction_target = Some("$e1".into());
                v.reader_list = Some(("$e1".into(), true));
                v.pending_delete = Some("$e1".into());
                v.show_actions("$e2", Point::default(), cx);
                assert!(v.room_menu.is_none());
                assert!(v.reaction_target.is_none());
                assert!(v.reader_list.is_none());
                assert!(v.pending_delete.is_none());
                assert_eq!(
                    v.action_menu.as_ref().map(|(id, _)| id.as_str()),
                    Some("$e2")
                );

                assert!(!v.has_modal_overlay());
                assert!(!v.timeline_obscured());
                v.archive = Some(element_native::ArchiveHit {
                    posts: vec![],
                    target: "$e1".into(),
                });
                assert!(!v.has_modal_overlay());
                assert!(v.timeline_obscured());
            });
        });
    }
}
