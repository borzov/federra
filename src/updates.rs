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
                if v.session
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(&s.sync_feed(), &feed))
                {
                    v.desktop.settings = prefs.unwrap_or_default();
                    v.desktop.ready = true;
                    v.follow_notice(w, cx);
                    cx.notify();
                }
            });
            let mut checked = false;
            while let Some(state) = feed.next().await {
                let active = this.update_in(cx, |view, window, cx| {
                    let Some(session) = &view.session else {
                        return false;
                    };
                    if !Arc::ptr_eq(&session.sync_feed(), &feed) {
                        return false;
                    }
                    if state == Connection::Online && !checked {
                        checked = true;
                        view.check_recovery(session.clone(), window, cx);
                    }
                    view.connection = Some(state);
                    if state == Connection::Expired {
                        view.revision += 1;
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
                            && view.archive.is_none()
                            && view.scroll.is_following_tail()
                        {
                            view.current.as_ref().map(|r| r.id.clone())
                        } else {
                            None
                        };
                        view.deliver(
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
            && self.forward.is_none()
            && self.connection != Some(Connection::Expired)
        {
            self.panel = Panel::Recover;
            self.recovery.update(cx, |f, cx| f.focus(w, cx));
            cx.notify();
        }
    }

    fn check_recovery(&self, session: Arc<Session>, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        self.revision += 1;
        let revision = self.revision;
        let online = self.connection == Some(Connection::Online);
        let timeline = self.timeline.clone();
        let current = timeline.clone();
        let anchor = self
            .posts
            .first()
            .filter(|_| !self.scroll.is_following_tail())
            .map(|p| p.id.clone());
        let discussion = self
            .thread
            .as_ref()
            .map(|t| (t.room.clone(), t.root.clone()));
        let task = cx.background_spawn(async move {
            let rooms = session.cached_chats()?;
            let history = timeline.map(|t| t.load_anchored(false, anchor));
            let replies = discussion.map(|(room, root)| {
                let posts = session.thread_history(room, root.clone());
                (root, posts)
            });
            Ok::<_, ChatError>((rooms, history, replies))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |view, w, cx| {
                if revision != view.revision {
                    return;
                }
                match result {
                    Ok((rooms, history, replies)) => {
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
                        if online {
                            view.desktop.rooms_updated(&rooms);
                        }
                        view.replace_rooms(rooms);
                        if let (Some(active), Some(requested), Some(page)) =
                            (&view.timeline, current, history)
                            && Arc::ptr_eq(active, &requested)
                        {
                            match page {
                                Ok(page) => view.show(page),
                                Err(ChatError::MissingRoom) => {
                                    view.player = None;
                                    view.current = None;
                                    view.player = None;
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
                        }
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
