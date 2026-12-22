use super::*;
use element_native::{Delivery, Notice, NoticeSettings};
use tokio::sync::mpsc::{Receiver, Sender};

#[cfg(any(target_os = "windows", test))]
pub(super) mod instance;

pub(super) enum Request {
    Activate,
    Open(Target),
    Action(QuickRequest),
}

pub(super) struct QuickRequest {
    tag: String,
    room: String,
    event: String,
    action: Quick,
}

enum Quick {
    Reply(String),
    Read,
    Mute,
}

impl Quick {
    fn parse(id: &str, text: Option<String>) -> Option<Self> {
        match id {
            "reply" => text.filter(|s| !s.trim().is_empty()).map(Self::Reply),
            "read" => Some(Self::Read),
            "mute" => Some(Self::Mute),
            _ => None,
        }
    }
}

impl QuickRequest {
    fn apply(self, session: Arc<Session>) -> Result<(), ChatError> {
        let Self {
            tag,
            room,
            event,
            action,
        } = self;
        let prefs = session.notice_settings()?;
        if tag.is_empty() || prefs.tag != tag || prefs.delivery == Delivery::Off {
            return Err(ChatError::Notifications);
        }
        match action {
            Quick::Reply(text) => {
                // Refuse stale replies if the event was deleted or we left the room.
                Timeline::new(session.clone(), room.clone()).archive_event(event.clone())?;
                session.enqueue_message(room, text, Some(event))?;
                Ok(())
            }
            Quick::Read => session.mark_read(room, event, element_native::ReadVisibility::Private),
            Quick::Mute => session.set_alerts(room, element_native::Alerts::Silent),
        }
    }
}

pub(super) struct Target {
    event: Option<String>,
    room: String,
    tag: Option<String>,
}

pub(super) fn link(sender: &Sender<Request>, url: String) {
    if let Some((room, event)) = element_native::linked_target(&url) {
        let _ = sender.try_send(Request::Open(Target {
            room,
            event,
            tag: None,
        }));
    }
}

struct Background {
    session: Arc<Session>,
    settings: NoticeSettings,
    state: Connection,
}

#[derive(Default)]
pub(super) struct Desktop {
    pub settings: NoticeSettings,
    pub ready: bool,
    pending: Option<Target>,
    actions: std::collections::VecDeque<QuickRequest>,
    generation: Arc<()>,
    background: Vec<Background>,
    #[cfg(target_os = "macos")]
    delegate: Option<usernotifications::UserNotificationCenter>,
    #[cfg(target_os = "windows")]
    clicks: Option<Sender<Request>>,
}

impl Desktop {
    pub(super) fn keep_running(&self) -> bool {
        self.settings.delivery != Delivery::Off || !self.background.is_empty()
    }

    pub(super) fn rooms_updated(&mut self, rooms: &[Chat]) {
        if self.pending.as_ref().is_some_and(|target| {
            target
                .tag
                .as_ref()
                .is_none_or(|tag| tag == &self.settings.tag)
                && !rooms.iter().any(|room| room.id == target.room)
        }) {
            self.pending = None;
        }
    }

    pub fn reset(&mut self) {
        self.settings = NoticeSettings::default();
        self.ready = false;
        self.background.clear();
        self.actions.clear();
        self.pending = None;
        self.generation = Arc::new(());
        clear();
    }
}

#[cfg(target_os = "macos")]
fn mac_request(n: Notice, tag: &str) -> usernotifications::NotificationRequest {
    use usernotifications::*;
    let content = NotificationContent::new(n.title, n.body)
        .with_category_identifier("message")
        .with_sound(NotificationSound::Default)
        .with_thread_identifier(format!("{tag}/{}", n.room))
        .with_user_info(NotificationUserInfo::from([
            ("room_id".into(), n.room.into()),
            ("event_id".into(), n.event.into()),
            ("element_device".into(), tag.into()),
        ]));
    NotificationRequest::new(uuid::Uuid::new_v4().to_string(), content, None)
}

#[cfg(target_os = "macos")]
fn belongs_to_read_chat(
    n: &usernotifications::Notification,
    room: &str,
    tag: &str,
    before: std::time::SystemTime,
) -> bool {
    !tag.is_empty()
        && n.date <= before
        && n.request.content.user_info.as_ref().is_some_and(|info| {
            info.get("element_device").and_then(|v| v.as_str()) == Some(tag)
                && info.get("room_id").and_then(|v| v.as_str()) == Some(room)
        })
}

#[cfg(target_os = "macos")]
pub(super) fn clear_read(room: &str, tag: &str, before: std::time::SystemTime) {
    if let Ok(center) = usernotifications::UserNotificationCenter::current()
        && let Ok(items) = center.delivered_notifications()
    {
        let ids: Vec<_> = items
            .iter()
            .filter(|n| belongs_to_read_chat(n, room, tag, before))
            .map(|n| n.request.identifier.as_str())
            .collect();
        if !ids.is_empty() {
            let _ = center.remove_delivered_notifications(&ids);
        }
    }
}

#[cfg(target_os = "macos")]
fn clear() {
    if let Ok(center) = usernotifications::UserNotificationCenter::current() {
        center.remove_all_pending_notification_requests();
        center.remove_all_delivered_notifications();
    }
}
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn clear() {}

#[cfg(target_os = "macos")]
fn authorize() -> Result<(), ChatError> {
    use usernotifications::*;
    let center = UserNotificationCenter::current().map_err(|_| ChatError::Notifications)?;
    if center
        .request_authorization(AuthorizationOptions::ALERT | AuthorizationOptions::SOUND)
        .unwrap_or(false)
    {
        Ok(())
    } else {
        Err(ChatError::Notifications)
    }
}

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows::{authorize, clear};

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn authorize() -> Result<(), ChatError> {
    Err(ChatError::Notifications)
}

impl Messenger {
    pub(super) fn init_notices(
        &mut self,
        tx: Sender<Request>,
        mut rx: Receiver<Request>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.weak_entity();
        w.on_window_should_close(cx, move |window, cx| {
            if !owner
                .upgrade()
                .is_some_and(|v| v.read(cx).desktop.keep_running())
            {
                return true;
            }
            if cfg!(target_os = "macos") {
                cx.hide();
            } else {
                window.minimize_window();
            }
            false
        });
        cx.observe_window_activation(w, |v, w, _| {
            if w.is_window_active() {
                if v.connection == Some(Connection::Offline)
                    && let Some(s) = &v.session
                {
                    s.sync_feed().retry();
                }
                for device in &v.desktop.background {
                    if device.state == Connection::Offline {
                        device.session.sync_feed().retry();
                    }
                }
            }
        })
        .detach();
        #[cfg(target_os = "macos")]
        {
            use usernotifications::*;
            let callbacks = UserNotificationCenterCallbacks::new()
                .on_will_present(|_| {
                    NotificationPresentationOptions::BANNER
                        | NotificationPresentationOptions::LIST
                        | NotificationPresentationOptions::SOUND
                })
                .on_response(move |response| {
                    let open = response.is_default_action();
                    let Some(info) = response.notification.request.content.user_info else {
                        return;
                    };
                    if let (Some(room), Some(tag)) = (
                        info.get("room_id").and_then(NotificationValue::as_str),
                        info.get("element_device")
                            .and_then(NotificationValue::as_str),
                    ) {
                        if open {
                            let _ = tx.try_send(Request::Open(Target {
                                room: room.into(),
                                event: None,
                                tag: Some(tag.into()),
                            }));
                        } else if let Some(action) =
                            Quick::parse(&response.action_identifier, response.user_text)
                            && let Some(event) =
                                info.get("event_id").and_then(NotificationValue::as_str)
                        {
                            let _ = tx.try_send(Request::Action(QuickRequest {
                                tag: tag.into(),
                                room: room.into(),
                                event: event.into(),
                                action,
                            }));
                        }
                    }
                });
            self.desktop.delegate = UserNotificationCenter::with_callbacks(callbacks).ok();
            if let Some(center) = &self.desktop.delegate {
                let auth = NotificationActionOptions::AUTHENTICATION_REQUIRED;
                let actions = vec![
                    NotificationAction::new_text_input(
                        "reply",
                        tr("Ответить", "Reply"),
                        auth,
                        tr("Отправить", "Send"),
                        tr("Сообщение", "Message"),
                    ),
                    NotificationAction::new("read", tr("Прочитано", "Mark as read"), auth),
                    NotificationAction::new("mute", tr("Отключить уведомления", "Mute chat"), auth),
                ];
                let category = NotificationCategory::new(
                    "message",
                    actions,
                    vec![],
                    NotificationCategoryOptions::NONE,
                );
                if center.set_notification_categories(&[category]).is_err() {
                    self.error = Some(ChatError::Notifications);
                }
            }
        }
        #[cfg(target_os = "windows")]
        {
            self.desktop.clicks = Some(tx);
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        drop(tx);
        cx.spawn_in(w, async move |this, cx| {
            while let Some(target) = rx.recv().await {
                if this
                    .update_in(cx, |v, w, cx| {
                        match target {
                            Request::Activate => {
                                cx.activate(true);
                                w.activate_window();
                            }
                            Request::Open(target) => {
                                v.desktop.pending = Some(target);
                                if v.panel != Panel::Chats
                                    || v.media.is_some()
                                    || v.global.is_some()
                                {
                                    cx.activate(true);
                                    w.activate_window();
                                }
                            }
                            Request::Action(action) => v.desktop.actions.push_back(action),
                        }
                        v.follow_notice(w, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn load_background(
        &self,
        owner: Arc<Session>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = Arc::downgrade(&owner);
        let task = cx.background_spawn(async move { owner.notification_sessions() });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |v, w, cx| {
                if v.connection == Some(Connection::Expired)
                    || !v
                        .session
                        .as_ref()
                        .is_some_and(|s| weak.ptr_eq(&Arc::downgrade(s)))
                {
                    return;
                }
                match result {
                    Ok(devices) => {
                        for (session, settings) in devices {
                            v.watch_feed(session.sync_feed(), w, cx);
                            v.desktop.background.push(Background {
                                session,
                                settings,
                                state: Connection::Offline,
                            });
                        }
                    }
                    Err(e) => v.error = Some(e),
                }
                v.desktop.ready = true;
                v.follow_notice(w, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn background_update(
        &mut self,
        feed: &Arc<element_native::SyncFeed>,
        state: Connection,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(i) = self
            .desktop
            .background
            .iter()
            .position(|b| Arc::ptr_eq(&b.session.sync_feed(), feed))
        else {
            return false;
        };
        if state == Connection::Expired {
            self.desktop.background.swap_remove(i);
            self.desktop.generation = Arc::new(());
            clear();
            return false;
        }
        let device = &mut self.desktop.background[i];
        device.state = state;
        let items = feed.take_notices(device.settings.delivery, None);
        self.deliver(&self.desktop.background[i].settings.tag, items, w, cx);
        true
    }

    fn switch_for_notice(&mut self, next: Arc<Session>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = self.session.clone() else {
            return;
        };
        let Some(target) = self.desktop.pending.take() else {
            return;
        };
        self.save_draft(cx);
        self.run(
            w,
            cx,
            move || {
                let rooms = next.cached_chats()?;
                if !rooms
                    .iter()
                    .any(|r| r.id == target.room && !r.invited && !r.space)
                {
                    return Err(ChatError::MissingRoom);
                }
                let drafts = next.saved_drafts()?;

                Ok((next, rooms, drafts, target))
            },
            move |v, (next, rooms, drafts, target), w, cx| {
                let Some(i) = v
                    .desktop
                    .background
                    .iter()
                    .position(|b| Arc::ptr_eq(&b.session, &next))
                else {
                    v.error = Some(ChatError::Revoked);
                    return;
                };
                // Commit the active slot only while both live sessions still belong to this window.
                if !v.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, &current)) {
                    return;
                }
                if let Err(e) = current.switch_device(&next) {
                    v.error = Some(e);
                    return;
                }
                let device = v.desktop.background.swap_remove(i);
                if let Some(session) = v.session.take()
                    && v.desktop.settings.delivery != Delivery::Off
                {
                    v.desktop.background.push(Background {
                        session,
                        settings: std::mem::take(&mut v.desktop.settings),
                        state: v.connection.unwrap_or(Connection::Offline),
                    });
                }
                v.clear_account(w, cx);
                v.session = Some(next.clone());
                v.desktop.settings = device.settings;
                v.connection = Some(device.state);
                v.restore_drafts(drafts);
                v.replace_rooms(rooms);
                v.desktop.pending.get_or_insert(target);
                v.check_recovery(next, w, cx);
                v.refresh(w, cx);
            },
        );
    }

    pub(super) fn follow_notice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.desktop.ready || self.connection == Some(Connection::Expired) {
            return;
        }
        while let Some(action) = self.desktop.actions.pop_front() {
            let session = if action.tag == self.desktop.settings.tag {
                self.session.clone()
            } else {
                self.desktop
                    .background
                    .iter()
                    .find(|b| b.settings.tag == action.tag)
                    .map(|b| b.session.clone())
            };
            if let Some(session) = session {
                self.run(
                    w,
                    cx,
                    move || action.apply(session),
                    |v, _, w, cx| v.refresh(w, cx),
                );
                return;
            }
        }
        let Some(target) = &self.desktop.pending else {
            return;
        };
        let mut switch = None;
        if let Some(tag) = &target.tag {
            if tag != &self.desktop.settings.tag {
                switch = self
                    .desktop
                    .background
                    .iter()
                    .find(|b| b.settings.tag == *tag)
                    .map(|b| b.session.clone());
            }
            if tag.is_empty()
                || (switch.is_none()
                    && (self.desktop.settings.delivery == Delivery::Off
                        || tag != &self.desktop.settings.tag))
            {
                self.desktop.pending = None;
                return;
            }
        }
        // Keep unfinished forms and recordings intact.
        if self.global.is_some()
            || self.media.is_some()
            || self.poll_draft.is_some()
            || self.editing.is_some()
            || self.forward.is_some()
            || self.panel != Panel::Chats
        {
            cx.notify();
            return;
        }
        if let Some(next) = switch {
            self.switch_for_notice(next, w, cx);
            return;
        }
        let Some(room) = self.rooms.iter().find(|r| r.id == target.room).cloned() else {
            // Online can precede the room snapshot containing the tapped notification.
            return;
        };
        if room.invited || room.space {
            self.desktop.pending = None;
            return;
        }
        let event = self.desktop.pending.take().and_then(|target| target.event);
        cx.activate(true);
        w.activate_window();
        self.open_linked(room, event, w, cx);
    }

    pub(super) fn open_linked(
        &mut self,
        room: Chat,
        event: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(event), Some(session)) = (event, self.session.clone()) else {
            return self.open(room, w, cx);
        };
        let timeline = Timeline::new(session.clone(), room.id.clone());
        self.run(
            w,
            cx,
            move || Ok(timeline.archive_event(event)),
            move |v, result, w, cx| {
                if v.connection == Some(Connection::Expired)
                    || !v.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, &session))
                {
                    return;
                }
                if let Some(chat) = v
                    .rooms
                    .iter()
                    .find(|r| r.id == room.id && !r.invited && !r.space)
                    .cloned()
                {
                    let (hit, error) = match result {
                        Ok(hit) => (Some(hit), None),
                        Err(e) => (None, Some(e)),
                    };
                    v.open_at(chat, hit, w, cx);
                    v.error = error;
                }
            },
        );
    }

    pub(super) fn deliver(
        &self,
        tag: &str,
        items: Vec<Notice>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() {
            return;
        }
        let tag = tag.to_owned();
        #[cfg(target_os = "windows")]
        let Some(clicks) = self.desktop.clicks.clone() else {
            return;
        };
        // A pending batch belongs to exactly one session and privacy setting.
        let generation = Arc::downgrade(&self.desktop.generation);
        let task = cx.background_spawn(async move {
            #[cfg(target_os = "macos")]
            {
                use usernotifications::*;
                let Ok(center) = UserNotificationCenter::current() else {
                    return false;
                };
                for n in items {
                    if generation.strong_count() == 0 {
                        return true;
                    }
                    if center
                        .add_notification_request(&mac_request(n, &tag))
                        .is_err()
                    {
                        return false;
                    }
                }
                true
            }
            #[cfg(target_os = "windows")]
            {
                items.into_iter().all(|n| {
                    generation.strong_count() == 0
                        || windows::show(n, tag.clone(), clicks.clone()).is_ok()
                })
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            {
                let _ = (tag, items, generation);
                false
            }
        });
        cx.spawn_in(w, async move |this, cx| {
            if !task.await {
                let _ = this.update_in(cx, |v, _, cx| {
                    v.error = Some(ChatError::Notifications);
                    cx.notify()
                });
            }
        })
        .detach();
    }

    pub(super) fn notice_banner(&self, cx: &Context<Self>) -> impl IntoElement {
        div().when(self.desktop.pending.is_some() && self.desktop.ready, |d| {
            d.flex()
                .gap_2()
                .items_center()
                .p_2()
                .child(crate::tr(
                    "Завершите действие, чтобы перейти в чат",
                    "Finish the current action to open the chat",
                ))
                .child(
                    Button::new("notice-follow")
                        .compact()
                        .label(crate::tr("Перейти", "Go to chat"))
                        .on_click(cx.listener(|v, _, w, cx| v.follow_notice(w, cx))),
                )
                .child(
                    Button::new("notice-dismiss")
                        .compact()
                        .label(crate::tr("Закрыть", "Close"))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.desktop.pending = None;
                            cx.notify()
                        })),
                )
        })
    }
    pub(super) fn notice_controls(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .when(self.desktop.keep_running(), |d| d.child(div().px_3().text_sm().child(tr(
                "После закрытия окна Federra продолжит получать уведомления. Для выхода выберите «Завершить Federra» в настройках.",
                "Federra keeps receiving notifications when you close the window. To exit, choose Quit Federra in Settings.",
            ))))
            .child(drawer::heading(crate::tr(
                "На этом компьютере",
                "On this computer",
            )))
            .child(
                div().flex().flex_col().gap_2().py_3().children(
                    [
                        (Delivery::Off, crate::tr("Выключить уведомления", "Turn off notifications")),
                        (Delivery::Hidden, crate::tr("Скрыть текст", "Hide text")),
                        (Delivery::Preview, crate::tr("Показать текст", "Show text")),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (mode, label))| {
                        Button::new(("delivery", i))
                            .label(label)
                            .when(self.desktop.settings.delivery == mode, |b| b.primary())
                            .on_click(cx.listener(move |v, _, w, cx| {
                                let Some(session) = v.session.clone() else {
                                    return;
                                };
                                if !v.desktop.ready {
                                    return;
                                }
                                v.run(
                                    w,
                                    cx,
                                    move || {
                                        if mode != Delivery::Off {
                                            authorize()?
                                        }
                                        let prefs = session.set_delivery(mode)?;
                                        Ok(prefs)
                                    },
                                    |v, prefs, _, _| {
                                        if v.connection == Some(Connection::Expired) {
                                            return;
                                        }
                                        v.desktop.generation = Arc::new(());
                                        if prefs.delivery != Delivery::Preview {
                                            clear()
                                        }
                                        v.desktop.settings = prefs;
                                    },
                                );
                            }))
                    }),
                ),
            )
            .child(div().px_3().text_sm().text_color(tone(0x567085)).child(crate::tr(
                "Если показывать текст, сообщения могут быть видны на заблокированном экране. Настройки отдельных чатов доступны по значку колокольчика в чате.",
                "Message previews may appear on the lock screen. Use the bell in a chat to change its notification rules.",
            )))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn closing_only_keeps_notification_sessions_running() {
        let mut desktop = super::Desktop::default();
        assert!(!desktop.keep_running());
        desktop.settings.delivery = super::Delivery::Hidden;
        assert!(desktop.keep_running());
        desktop.settings.delivery = super::Delivery::Off;
        assert!(!desktop.keep_running());
    }

    #[test]
    fn quick_actions_reject_unknown_buttons_and_empty_replies() {
        use super::Quick;
        assert!(Quick::parse("reply", Some("  ".into())).is_none());
        assert!(Quick::parse("reply", None).is_none());
        assert!(Quick::parse("open", Some("text".into())).is_none());
        assert!(
            matches!(Quick::parse("reply",Some("ok".into())),Some(Quick::Reply(text)) if text == "ok")
        );
        assert!(matches!(Quick::parse("read", None), Some(Quick::Read)));
        assert!(matches!(Quick::parse("mute", None), Some(Quick::Mute)));
    }

    #[test]
    fn active_snapshot_does_not_discard_a_different_accounts_tap() {
        let mut desktop = super::Desktop::default();
        desktop.settings.tag = "first".into();
        desktop.pending = Some(super::Target {
            room: "!other:server".into(),
            event: None,
            tag: Some("second".into()),
        });
        desktop.rooms_updated(&[]);
        assert!(desktop.pending.is_some());
        desktop.settings.tag = "second".into();
        desktop.rooms_updated(&[]);
        assert!(desktop.pending.is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_request_retains_opaque_route_through_swift_bridge() {
        let n = element_native::Notice {
            event: "$msg".into(),
            room: "!room:server".into(),
            title: "Federra".into(),
            body: "Новое сообщение".into(),
        };
        let result = super::mac_request(n, "device").bridge_roundtrip().unwrap();
        assert_eq!(result.content.body, "Новое сообщение");
        assert_eq!(result.content.thread_identifier, "device/!room:server");
        let now = std::time::SystemTime::now();
        let notice = usernotifications::Notification {
            date: now,
            request: result,
        };
        assert!(super::belongs_to_read_chat(
            &notice,
            "!room:server",
            "device",
            now
        ));
        assert!(!super::belongs_to_read_chat(
            &notice,
            "!room:server",
            "other",
            now
        ));
        assert!(!super::belongs_to_read_chat(
            &notice,
            "!other:server",
            "device",
            now
        ));
        assert!(!super::belongs_to_read_chat(
            &notice,
            "!room:server",
            "device",
            now - std::time::Duration::from_secs(1)
        ));
        let info = notice.request.content.user_info.unwrap();
        assert_eq!(info["event_id"].as_str(), Some("$msg"));
        assert_eq!(info["room_id"].as_str(), Some("!room:server"));
        assert_eq!(info["element_device"].as_str(), Some("device"));
    }

    #[cfg(feature = "desktop-tests")]
    #[test]
    fn stale_taps_and_invited_rooms_cannot_open_another_devices_history() {
        use super::{Connection, Delivery, Messenger, Target};
        use gpui_kit::TestAppContext;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|window, cx| {
            let mut view = Messenger::new(window, cx);
            view.desktop.ready = true;
            view.desktop.settings.delivery = Delivery::Hidden;
            view.desktop.settings.tag = "current".into();
            view.connection = Some(Connection::Online);
            view.rooms.push(element_native::Chat {
                id: "!chat:host".into(),
                title: "Test".into(),
                unread: 1,
                invited: true,
                encrypted: true,
                direct: false,
                favourite: false,
                archived: false,
                folders: vec![],
                space: false,
                alerts: element_native::Alerts::Default,
                topic: None,
                preview: None,
                latest: 0,
            });
            view
        });
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                v.desktop.pending = Some(Target {
                    room: "!new:host".into(),
                    event: None,
                    tag: Some("current".into()),
                });
                v.follow_notice(window, cx);
                assert!(
                    v.desktop.pending.is_some(),
                    "wait for the first online room list"
                );
                v.desktop.rooms_updated(&v.rooms);
                assert!(v.desktop.pending.is_none());
                v.desktop.settings.delivery = Delivery::Off;
                v.rooms[0].invited = false;
                v.desktop.pending = Some(Target {
                    room: "!chat:host".into(),
                    event: None,
                    tag: Some("current".into()),
                });
                v.panel = super::Panel::Account;
                v.follow_notice(window, cx);
                assert!(
                    v.desktop.pending.is_none(),
                    "disabled notifications must not navigate"
                );
                v.desktop.settings.delivery = Delivery::Hidden;
                v.desktop.pending = Some(Target {
                    room: "!chat:host".into(),
                    event: None,
                    tag: Some("current".into()),
                });
                v.desktop.rooms_updated(&v.rooms);
                v.follow_notice(window, cx);
                assert!(
                    v.desktop.pending.is_some(),
                    "keep the target while settings are open"
                );
                v.panel = super::Panel::Chats;
                for (tag, invited) in [("old", false), ("current", true)] {
                    v.rooms[0].invited = invited;
                    v.desktop.pending = Some(Target {
                        room: "!chat:host".into(),
                        event: None,
                        tag: Some(tag.into()),
                    });
                    v.follow_notice(window, cx);
                    assert!(v.desktop.pending.is_none());
                    assert!(v.current.is_none());
                }
            })
        });
    }
}
