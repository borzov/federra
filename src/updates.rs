//! Incoming sync updates never take the composer or navigation lock.
use super::*;

impl Messenger {
    pub(super) fn listen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        let feed = session.sync_feed();
        let client = session.clone();
        self.desktop.ready = false;
        cx.spawn_in(window, async move |this, cx| {
            let prefs = cx
                .background_spawn(async move { client.notice_settings() })
                .await;
            let _ = this.update_in(cx, |v, w, cx| {
                let Some(session) = v
                    .session
                    .clone()
                    .filter(|s| Arc::ptr_eq(&s.sync_feed(), &feed))
                else {
                    return;
                };
                v.desktop.settings = prefs.unwrap_or_default();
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
                        view.global = None;
                        view.revision += 1;
                        view.rooms_loading = None;
                        view.selected_posts.clear();
                        base::TextSelection::clear(window, cx);
                        view.images.clear(cx);
                        view.desktop.reset();
                        view.player = None;
                        view.media = None;
                        if let Some(request) = &view.transfer {
                            request.cancel();
                        }
                        view.backup_draft = None;
                        view.recovery
                            .update(cx, |field, cx| field.set_value("", window, cx));
                    }
                    if state != Connection::Expired {
                        let active = if window.is_window_active()
                            && view.panel == Panel::Chats
                            && !view.rooms_only
                            && view.media.is_none()
                            && view.forward.is_none()
                            && view.thread.is_none()
                            && view.global.is_none()
                            && view.archive.is_none()
                            && view.scroll.is_following_tail()
                        {
                            view.current.as_ref().map(|r| r.id.clone())
                        } else {
                            None
                        };
                        view.deliver(
                            &view.desktop.settings.tag,
                            feed.take_notices(view.desktop.settings.delivery, active),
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

    pub(super) fn offer_recovery(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.recovery_deferred = self.busy;
        if !self.busy
            && self.panel == Panel::Chats
            && self.media.is_none()
            && self.global.is_none()
            && self.forward.is_none()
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
        let client = session.clone();
        let task = cx.background_spawn(async move { client.needs_recovery() });
        cx.spawn_in(window, async move |this, cx| {
            let needed = task.await;
            let _ = this.update_in(cx, |v, w, cx| {
                if !v.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, &session))
                    || v.connection == Some(Connection::Expired)
                {
                    return;
                }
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
                        view.replace_rooms(rooms);
                        view.follow_notice(w, cx);
                    }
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
        self.revision += 1;
        self.refresh_rooms(window, cx);
        self.refresh_history(None, window, cx);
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
        self.loading_history = true;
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
            let history = timeline.load_anchored(false, anchor);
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
                    Ok(page) => {
                        view.show(page);
                        if let Some((id, offset)) = saved {
                            view.return_to = Some(chat_header::ReadingPosition::Event(id, offset));
                            view.return_to_reading(cx);
                        }
                    }
                    Err(ChatError::MissingRoom) => {
                        view.player = None;
                        view.current = None;
                        view.media = None;
                        if let Some(request) = &view.transfer {
                            request.cancel();
                        }
                        view.poll_draft = None;
                        view.close_search();
                        view.suggestions = Default::default();
                        view.thread = None;
                        view.timeline = None;
                        view.selected_posts.clear();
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
