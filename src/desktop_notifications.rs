use super::*;
use element_native::{Delivery, Notice, NoticeAction as Quick, NoticeSettings};
use tokio::sync::mpsc::{Receiver, Sender};

#[cfg(any(target_os = "windows", test))]
pub(super) mod instance;

pub(super) enum Request {
    Activate,
    Open(Target),
    Preview(element_native::Manage),
    Action(QuickRequest),
}

pub(super) struct QuickRequest {
    tag: String,
    room: String,
    event: String,
    action: Quick,
}

pub(super) struct Target {
    event: Option<String>,
    room: String,
    tag: Option<String>,
}

pub(super) fn link(sender: &Sender<Request>, url: String) {
    if let Some(action) = element_native::Manage::preview_link(&url) {
        let _ = sender.try_send(Request::Preview(action));
    } else if let Some((room, event)) = element_native::linked_target(&url) {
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
    pub keywords: Vec<String>,
    pub keywords_loaded: bool,
    #[cfg(target_os = "macos")]
    pub sound: crate::room_sound::Sound,
    pub ready: bool,
    pending: Option<Target>,
    pub(super) preview: Option<element_native::Manage>,
    actions: std::collections::VecDeque<QuickRequest>,
    generation: Arc<()>,
    background: Vec<Background>,
    #[cfg(target_os = "macos")]
    delegate: Option<usernotifications::UserNotificationCenter>,
    #[cfg(target_os = "macos")]
    dock_count: Option<u64>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    access_warning: Option<&'static str>,
    #[cfg(target_os = "windows")]
    clicks: Option<Sender<Request>>,
}

impl Desktop {
    pub(super) fn background_profile(&self, slot: &str) -> Option<Arc<Session>> {
        self.background
            .iter()
            .find(|b| b.state != Connection::Expired && b.session.account_slot() == slot)
            .map(|b| b.session.clone())
    }

    pub(super) fn apply_delivery(&mut self, delivery: Delivery, tag: String) {
        self.generation = Arc::new(());
        self.settings = NoticeSettings { delivery, tag };
    }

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

    #[cfg(target_os = "macos")]
    pub(super) fn update_dock(&mut self, rooms: &[Chat]) {
        use objc2_app_kit::NSApplication;
        use objc2_foundation::{MainThreadMarker, NSString};
        let count = dock_count(rooms);
        if self.dock_count == Some(count) {
            return;
        }
        if let Some(main) = MainThreadMarker::new() {
            let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
            NSApplication::sharedApplication(main)
                .dockTile()
                .setBadgeLabel(label.as_deref());
            self.dock_count = Some(count);
        }
    }

    pub(super) fn protect(&mut self) {
        self.actions.clear();
        self.generation = Arc::new(());
        clear();
    }

    pub fn reset(&mut self) {
        #[cfg(target_os = "macos")]
        self.update_dock(&[]);
        self.settings = NoticeSettings::default();
        self.keywords.clear();
        self.keywords_loaded = false;
        self.ready = false;
        self.background.clear();
        self.actions.clear();
        self.preview = None;
        self.pending = None;
        self.generation = Arc::new(());
        clear();
    }
}

#[cfg(target_os = "macos")]
fn dock_count(rooms: &[Chat]) -> u64 {
    rooms
        .iter()
        .filter(|room| !room.space && !room.invited)
        .fold(0u64, |total, room| total.saturating_add(room.unread))
}

#[cfg(target_os = "macos")]
fn icon_check_request() -> usernotifications::NotificationRequest {
    use usernotifications::*;
    let content = NotificationContent::new(
        "Federra",
        format!(
            "{} · {}",
            tr::notifications_title(),
            env!("CARGO_PKG_VERSION")
        ),
    );
    NotificationRequest::new("federra.icon-check", content, None)
}

// Exercise the real signed bundle without loading an account or changing permissions.
#[cfg(target_os = "macos")]
pub(super) fn check_banner() -> Result<(), Box<dyn std::error::Error>> {
    use usernotifications::*;
    if !std::env::current_exe()?.ends_with("Contents/MacOS/federra") {
        return Err("Run this check from Federra.app".into());
    }
    let center = UserNotificationCenter::current()?;
    let settings = center.notification_settings()?;
    if settings.authorization_status != AuthorizationStatus::Authorized
        || settings.alert_setting == NotificationSetting::Disabled
        || settings.alert_style == AlertStyle::None
    {
        return Err("Federra banners are not enabled in macOS".into());
    }
    center.add_notification_request(&icon_check_request())?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn mac_request(
    n: Notice,
    tag: &str,
    sound: Option<String>,
    locked: bool,
) -> usernotifications::NotificationRequest {
    use usernotifications::*;
    let content = NotificationContent::new(n.title, n.body)
        .with_category_identifier(if locked { "" } else { "message" })
        .with_sound(sound.map_or(NotificationSound::Default, NotificationSound::Named))
        .with_thread_identifier(format!("{tag}/{}", n.room))
        .with_user_info(NotificationUserInfo::from([
            ("room_id".into(), n.room.into()),
            ("event_id".into(), n.event.into()),
            ("element_device".into(), tag.into()),
        ]));
    NotificationRequest::new(uuid::Uuid::new_v4().to_string(), content, None)
}

#[cfg(target_os = "macos")]
fn belongs_to_profile(n: &usernotifications::Notification, tag: &str) -> bool {
    !tag.is_empty()
        && n.request
            .content
            .user_info
            .as_ref()
            .and_then(|info| info.get("element_device"))
            .and_then(|value| value.as_str())
            == Some(tag)
}

#[cfg(target_os = "macos")]
fn belongs_to_read_chat(
    n: &usernotifications::Notification,
    room: &str,
    tag: &str,
    before: std::time::SystemTime,
) -> bool {
    n.date <= before
        && belongs_to_profile(n, tag)
        && n.request
            .content
            .user_info
            .as_ref()
            .and_then(|info| info.get("room_id"))
            .and_then(|value| value.as_str())
            == Some(room)
}

#[cfg(target_os = "macos")]
pub(super) fn clear_read(room: &str, tag: &str, before: std::time::SystemTime) {
    let _ = remove_delivered(|n| belongs_to_read_chat(n, room, tag, before));
}

#[cfg(target_os = "macos")]
fn remove_delivered(matches: impl Fn(&usernotifications::Notification) -> bool) -> bool {
    if let Ok(center) = usernotifications::UserNotificationCenter::current()
        && let Ok(items) = center.delivered_notifications()
    {
        let ids: Vec<_> = items
            .iter()
            .filter(|n| matches(n))
            .map(|n| n.request.identifier.as_str())
            .collect();
        return ids.is_empty() || center.remove_delivered_notifications(&ids).is_ok();
    }
    false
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
        .request_authorization(
            AuthorizationOptions::ALERT | AuthorizationOptions::SOUND | AuthorizationOptions::BADGE,
        )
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
use windows::clear;
#[cfg(target_os = "windows")]
pub(super) const APP_ID: &str = "com.borzov.Federra";

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn authorize() -> Result<(), ChatError> {
    Err(ChatError::Notifications)
}

impl Messenger {
    #[cfg(target_os = "macos")]
    pub(super) fn check_notification_access(
        &self,
        request: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use usernotifications::*;
        let task = cx.background_spawn(async move {
            let center = UserNotificationCenter::current().ok()?;
            let mut settings = center.notification_settings().ok()?;
            if request && settings.authorization_status == AuthorizationStatus::NotDetermined {
                let _ = authorize();
                settings = center.notification_settings().ok()?;
            }
            Some(settings)
        });
        cx.spawn_in(w, async move |this, cx| {
            let warning = match task.await {
                None => Some(tr::could_not_check_macos_permissions()),
                Some(s) if s.authorization_status == AuthorizationStatus::Denied => {
                    Some(tr::macos_blocks_federra_notifications())
                }
                Some(s) if s.authorization_status == AuthorizationStatus::NotDetermined => None,
                Some(s)
                    if s.alert_setting == NotificationSetting::Disabled
                        || s.alert_style == AlertStyle::None =>
                {
                    Some(tr::federra_banners_are_disabled_in_macos())
                }
                Some(s) if s.badge_setting == NotificationSetting::Disabled => {
                    Some(tr::dock_badges_are_disabled_in_macos())
                }
                _ => None,
            };
            let _ = this.update_in(cx, |v, _, cx| {
                v.desktop.access_warning = warning;
                cx.notify();
            });
        })
        .detach();
    }

    fn retry_offline_accounts(&self) {
        if self.connection == Some(Connection::Offline)
            && let Some(s) = &self.session
        {
            s.sync_feed().retry();
        }
        for device in &self.desktop.background {
            if device.state == Connection::Offline {
                device.session.sync_feed().retry();
            }
        }
    }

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
        let owner = cx.weak_entity();
        cx.on_system_wake(move |cx| {
            if let Some(view) = owner.upgrade() {
                view.read(cx).retry_offline_accounts();
            }
        })
        .detach();
        cx.observe_window_activation(w, |v, w, _| {
            if w.is_window_active() {
                v.retry_offline_accounts();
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
                        tr::reply(),
                        auth,
                        tr::send(),
                        tr::message(),
                    ),
                    NotificationAction::new("read", tr::mark_read_action(), auth),
                    NotificationAction::new("mute", tr::mute_chat(), auth),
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
                        if v.queue_request(target) {
                            cx.activate(true);
                            w.activate_window();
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

    /// Queue the route and indicate whether to bring the window forward.
    fn queue_request(&mut self, request: Request) -> bool {
        match request {
            Request::Activate => true,
            Request::Preview(action) => {
                self.desktop.preview = Some(action);
                true
            }
            Request::Open(target) => {
                self.desktop.pending = Some(target);
                self.panel != Panel::Chats || self.media.is_some() || self.global.is_some()
            }
            Request::Action(action) => {
                if !self.privacy.locked {
                    self.desktop.actions.push_back(action);
                }
                false
            }
        }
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
        let items = feed.take_notices(
            element_native::protected_delivery(device.settings.delivery, self.privacy.locked),
            None,
        );
        self.deliver(&self.desktop.background[i].settings.tag, items, w, cx);
        true
    }

    pub(super) fn remove_background(&mut self, slot: &str, cx: &mut Context<Self>) {
        self.desktop.generation = Arc::new(());
        self.locations.remove(slot);
        let Some(index) = self
            .desktop
            .background
            .iter()
            .position(|b| b.session.account_slot() == slot)
        else {
            return;
        };
        let tag = self.desktop.background.swap_remove(index).settings.tag;
        if tag.is_empty() {
            return;
        }
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
        #[cfg(target_os = "macos")]
        {
            let task = cx
                .background_spawn(async move { remove_delivered(|n| belongs_to_profile(n, &tag)) });
            cx.spawn(async move |this, cx| {
                if !task.await {
                    let _ = this.update(cx, |v, cx| {
                        v.error = Some(ChatError::Notifications);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        #[cfg(target_os = "windows")]
        if !windows::clear_profile(&tag) {
            self.error = Some(ChatError::Notifications);
        }
    }

    fn switch_profile(
        &mut self,
        slot: String,
        target: Option<Target>,
        open_notices: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(current) = self.session.clone() else {
            return;
        };
        if self.privacy.locked || current.switch_blocked() || self.busy || !self.desktop.ready {
            return;
        }
        let source = current.clone();
        self.save_draft(cx);
        self.run(
            w,
            cx,
            move || {
                let next = source.open_account(slot)?;
                if let Some(t) = &target {
                    next.check_notice_target(
                        t.tag.clone().ok_or(ChatError::MissingRoom)?,
                        t.room.clone(),
                    )?;
                }
                let rooms = next.cached_chats()?;
                if target.as_ref().is_some_and(|t| {
                    !rooms
                        .iter()
                        .any(|r| r.id == t.room && !r.invited && !r.space)
                }) {
                    return Err(ChatError::MissingRoom);
                }
                let drafts = next.saved_drafts()?;
                let settings = next.notice_settings()?;
                Ok((next, rooms, drafts, settings, target))
            },
            move |v, (next, rooms, drafts, settings, target), w, cx| {
                if v.privacy.locked || !v.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, &current))
                {
                    return;
                }
                if target.is_some()
                    && !v
                        .desktop
                        .background
                        .iter()
                        .any(|b| Arc::ptr_eq(&b.session, &next))
                {
                    v.error = Some(ChatError::Revoked);
                    return;
                }
                let park = v.desktop.settings.delivery != Delivery::Off;
                v.run_account_change(
                    w,
                    cx,
                    move || {
                        if park {
                            current.switch_device(&next)?;
                        } else {
                            next.activate_account(current.clone())?;
                        }
                        Ok((current, next))
                    },
                    move |v, (current, next), w, cx| {
                        let hot = v
                            .desktop
                            .background
                            .iter()
                            .position(|b| Arc::ptr_eq(&b.session, &next));
                        let state = if let Some(i) = hot {
                            v.desktop.background.swap_remove(i).state
                        } else {
                            v.watch_feed(next.sync_feed(), w, cx);
                            Connection::Offline
                        };
                        if park {
                            v.desktop.background.push(Background {
                                session: current,
                                settings: std::mem::take(&mut v.desktop.settings),
                                state: v.connection.unwrap_or(Connection::Offline),
                            });
                        }
                        v.remember_location();
                        v.clear_account(w, cx);
                        v.session = Some(next.clone());
                        v.desktop.apply_delivery(settings.delivery, settings.tag);
                        v.desktop.keywords.clear();
                        v.desktop.keywords_loaded = false;
                        v.connection = Some(state);
                        v.restore_drafts(drafts);
                        v.replace_rooms(rooms);
                        if v.desktop.pending.is_none() {
                            v.desktop.pending = target;
                        }
                        v.restore_location(!v.privacy.locked && v.desktop.pending.is_none(), w, cx);
                        v.check_recovery(next, w, cx);
                        v.refresh(w, cx);
                        if open_notices && !v.privacy.locked {
                            v.open_notification_settings(w, cx);
                        }
                    },
                );
            },
        );
    }

    pub(super) fn select_profile(
        &mut self,
        slot: String,
        open_notices: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.desktop.pending = None;
        self.switch_profile(slot, None, open_notices, w, cx);
    }

    pub(super) fn follow_notice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.privacy.locked
            || self.profiles.visible()
            || self.busy
            || !self.desktop.ready
            || self.connection == Some(Connection::Expired)
        {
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
                    move || {
                        session.apply_notice(&action.tag, action.room, action.event, action.action)
                    },
                    |v, _, w, cx| v.refresh(w, cx),
                );
                return;
            }
        }
        if self.panel == Panel::Chats
            && self.media.is_none()
            && self.poll_draft.is_none()
            && self.editing.is_none()
            && self.forward.is_none()
            && !self.inline_recording()
            && let Some(action) = self.desktop.preview.take()
        {
            self.manage(action, String::new(), w, cx);
            return;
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
                    .find(|b| {
                        element_native::notice_matches(
                            Some(tag.clone()),
                            &b.settings.tag,
                            b.settings.delivery,
                        )
                    })
                    .map(|b| b.session.clone());
            }
            if switch.is_none()
                && !element_native::notice_matches(
                    Some(tag.clone()),
                    &self.desktop.settings.tag,
                    self.desktop.settings.delivery,
                )
            {
                self.desktop.pending = None;
                return;
            }
        }
        // Keep unfinished forms and recordings intact.
        if self.media.is_some()
            || self.poll_draft.is_some()
            || self.editing.is_some()
            || self.forward.is_some()
            || self.panel != Panel::Chats
        {
            cx.notify();
            return;
        }
        if let Some(next) = switch {
            if self.session.as_ref().is_some_and(|s| s.switch_blocked()) {
                return;
            }
            let route = self.desktop.pending.take();
            self.switch_profile(next.account_slot(), route, false, w, cx);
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
        #[cfg(target_os = "macos")]
        let session = if tag == self.desktop.settings.tag {
            self.session.clone()
        } else {
            self.desktop
                .background
                .iter()
                .find(|b| b.settings.tag == tag)
                .map(|b| b.session.clone())
        };
        let tag = tag.to_owned();
        #[cfg(target_os = "windows")]
        let Some(clicks) = self.desktop.clicks.clone() else {
            return;
        };
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let locked = self.privacy.locked;
        // A pending batch belongs to exactly one session and privacy setting.
        let generation = Arc::downgrade(&self.desktop.generation);
        // GPUI initializes COM on its Windows UI thread.
        #[cfg(target_os = "windows")]
        let task = cx.spawn(async move |_, _| {
            items.into_iter().all(|n| {
                generation.strong_count() == 0
                    || windows::show(n, tag.clone(), clicks.clone(), locked).is_ok()
            })
        });
        #[cfg(not(target_os = "windows"))]
        let task = cx.background_spawn(async move {
            #[cfg(target_os = "macos")]
            {
                use usernotifications::*;
                let Ok(center) = UserNotificationCenter::current() else {
                    return false;
                };
                for n in items {
                    let sound = session
                        .as_ref()
                        .and_then(|s| crate::room_sound::named(s, &n.room));
                    if generation.strong_count() == 0 {
                        return true;
                    }
                    let request = mac_request(n, &tag, sound, locked);
                    if center.add_notification_request(&request).is_err() {
                        return false;
                    }
                    // Logout or locking may finish while the notification is being posted.
                    if generation.strong_count() == 0 {
                        return center
                            .remove_delivered_notifications(&[&request.identifier])
                            .is_ok();
                    }
                }
                true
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

    pub(super) fn notice_banner(&self, cx: &Context<Self>) -> Option<Div> {
        (self.desktop.pending.is_some() && self.desktop.ready).then(|| {
            let d = div();
            d.flex()
                .gap_2()
                .items_center()
                .p_2()
                .child(crate::tr::finish_the_current_action_to_open_the())
                .child(
                    Button::new("notice-follow")
                        .compact()
                        .label(crate::tr::go_to_chat())
                        .on_click(cx.listener(|v, _, w, cx| v.follow_notice(w, cx))),
                )
                .child(
                    Button::new("notice-dismiss")
                        .compact()
                        .label(crate::tr::close())
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.desktop.pending = None;
                            cx.notify()
                        })),
                )
        })
    }
    pub(super) fn load_notification_keywords(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let expected_session = session.clone();
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_spawn(async move { session.notification_keywords() })
                .await;
            if let Ok(words) = result {
                let _ = this.update_in(cx, |v, _, cx| {
                    if v.session
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(s, &expected_session))
                    {
                        v.desktop.keywords = words;
                        v.desktop.keywords_loaded = true;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn add_notification_keyword(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let word = self.keyword_input.read(cx).value().trim().to_owned();
        if word.is_empty() {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        self.run(
            w,
            cx,
            move || session.add_notification_keyword(word),
            |v, words, w, cx| {
                v.desktop.keywords = words;
                v.desktop.keywords_loaded = true;
                v.keyword_input
                    .update(cx, |field, cx| field.set_value("", w, cx));
            },
        );
    }

    pub(super) fn remove_notification_keyword(
        &mut self,
        word: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        self.run(
            w,
            cx,
            move || session.remove_notification_keyword(word),
            |v, words, _, _| {
                v.desktop.keywords = words;
                v.desktop.keywords_loaded = true;
            },
        );
    }

    pub(super) fn notice_controls(&self, cx: &Context<Self>) -> impl IntoElement {
        use component::switch::Switch;
        use gpui_kit::base::Disableable;
        let selected = self.desktop.settings.delivery;
        let enabled = selected != Delivery::Off;
        let toggle =
            |id: &'static str, label: &'static str, checked: bool, available: bool, on, off| {
                drawer::form_row()
                    .child(
                        div()
                            .flex_1()
                            .when(!available, |d| d.text_color(tone(0x567085)))
                            .child(label),
                    )
                    .child(
                        Switch::new(id)
                            .accessibility_label(label)
                            .color(rgb(0x087aff))
                            .checked(checked)
                            .disabled(!available || !self.desktop.ready || self.busy)
                            .on_change(cx.listener(move |v, checked: &bool, w, cx| {
                                let mode = if *checked { on } else { off };
                                let Some(session) = v.session.clone() else {
                                    return;
                                };
                                if !v.desktop.ready || v.desktop.settings.delivery == mode {
                                    return;
                                }
                                #[cfg(target_os = "windows")]
                                {
                                    v.desktop.access_warning = if mode == Delivery::Off {
                                        None
                                    } else {
                                        windows::authorize().err()
                                    };
                                    if v.desktop.access_warning.is_some() {
                                        cx.notify();
                                        return;
                                    }
                                }
                                v.run(
                                    w,
                                    cx,
                                    move || {
                                        #[cfg(not(target_os = "windows"))]
                                        if mode != Delivery::Off {
                                            authorize()?;
                                        }
                                        session.set_delivery(mode)
                                    },
                                    |v, prefs, _w, cx| {
                                        if v.connection == Some(Connection::Expired) {
                                            return;
                                        }
                                        v.desktop.generation = Arc::new(());
                                        if prefs.delivery != Delivery::Preview {
                                            clear()
                                        }
                                        if v.in_settings {
                                            cx.emit(settings::Change::Delivery(
                                                prefs.delivery,
                                                prefs.tag.clone(),
                                            ));
                                        }
                                        v.desktop.settings = prefs;
                                        #[cfg(target_os = "macos")]
                                        v.check_notification_access(false, _w, cx);
                                    },
                                );
                            })),
                    )
            };
        let controls = div().flex().flex_col().gap_2().child(
            drawer::form_group()
                .child(toggle(
                    "delivery-enabled",
                    tr::allow_notifications(),
                    enabled,
                    true,
                    Delivery::Hidden,
                    Delivery::Off,
                ))
                .child(drawer::separator())
                .child(toggle(
                    "delivery-preview",
                    tr::show_message_previews(),
                    selected == Delivery::Preview,
                    enabled,
                    Delivery::Preview,
                    Delivery::Hidden,
                )),
        );
        #[cfg(target_os = "macos")]
        let system_settings = (tr::macos_notifications(), "mac-notification-settings", {
            let base = "x-apple.systempreferences:com.apple.Notifications-Settings.extension";
            match objc2_foundation::NSBundle::mainBundle().bundleIdentifier() {
                Some(id) => format!("{base}?id={id}"),
                None => base.to_owned(),
            }
        });
        #[cfg(target_os = "windows")]
        let system_settings = (
            tr::general_notification_settings(),
            "windows-notification-settings",
            "ms-settings:notifications".to_owned(),
        );
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let controls = {
            let (label, id, url) = system_settings;
            controls.child(
                drawer::form_group().child(
                    drawer::form_row()
                        .child(drawer::form_label(
                            label,
                            self.desktop.access_warning.unwrap_or_default(),
                        ))
                        .child(Button::new(id).compact().label(tr::configure()).on_click(
                            cx.listener(move |v, _, _, cx| {
                                if open::that_detached(&url).is_err() {
                                    v.error = Some(ChatError::Notifications);
                                    cx.notify();
                                }
                            }),
                        )),
                ),
            )
        };
        controls
            .child(drawer::heading(tr::on_the_lock_screen()))
            .child(match notice_example(selected) {
                Some((title, body)) => drawer::settings_card(div())
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().child(body)),
                None => div().px_3().child(tr::no_banners_will_appear()),
            })
            .when(selected != Delivery::Off, |d| {
                d.child(
                    div()
                        .px_3()
                        .text_size(rems(12. / 13.))
                        .text_color(tone(0x567085))
                        .child(tr::federra_keeps_receiving_notifications_when_you_close()),
                )
            })
            .child(
                div()
                    .px_3()
                    .text_size(rems(12. / 13.))
                    .text_color(tone(0x567085))
                    .child(tr::use_the_bell_in_a_chat_to()),
            )
            .when(self.session.is_some(), |d| {
                let can_add = !self.busy && !self.keyword_input.read(cx).value().trim().is_empty();
                d.child(drawer::heading(tr::notification_keywords())).child(
                    drawer::form_group()
                        .child(
                            drawer::form_row()
                                .gap_2()
                                .child(
                                    Input::new(&self.keyword_input)
                                        .aria_label(tr::add_keyword())
                                        .disabled(self.busy)
                                        .flex_1()
                                        .min_w_0(),
                                )
                                .child(
                                    Button::new("add-keyword")
                                        .compact()
                                        .primary()
                                        .disabled(!can_add)
                                        .label(tr::add_keyword())
                                        .on_click(cx.listener(|v, _, w, cx| {
                                            v.add_notification_keyword(w, cx)
                                        })),
                                ),
                        )
                        .child(drawer::separator())
                        .child(if self.desktop.keywords.is_empty() {
                            div()
                                .px_3()
                                .py_2()
                                .text_xs()
                                .text_color(tone(0x718196))
                                .child(tr::no_keywords_yet())
                        } else {
                            div().px_3().py_2().flex().flex_wrap().gap_2().children(
                                self.desktop.keywords.iter().enumerate().map(|(i, kw)| {
                                    let target = kw.clone();
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .rounded_full()
                                        .bg(tone(0xeff4f9))
                                        .border_1()
                                        .border_color(appearance::surface_border())
                                        .pl_3()
                                        .pr_1()
                                        .py(px(2.))
                                        .text_xs()
                                        .child(kw.clone())
                                        .child(
                                            view::tool(
                                                ("remove-keyword", i),
                                                include_bytes!("icons/x.svg"),
                                                tr::remove(),
                                            )
                                            .on_click(
                                                cx.listener(move |v, _, w, cx| {
                                                    v.remove_notification_keyword(
                                                        target.clone(),
                                                        w,
                                                        cx,
                                                    )
                                                }),
                                            ),
                                        )
                                }),
                            )
                        }),
                )
            })
    }
}

fn notice_example(mode: Delivery) -> Option<(&'static str, &'static str)> {
    match mode {
        Delivery::Off => None,
        Delivery::Hidden => Some(("Federra", tr::new_message())),
        Delivery::Preview => Some(("Anna Reed", tr::meet_at_10_am())),
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    #[test]
    fn icon_check_has_no_chat_route_or_sound() {
        let request = super::icon_check_request();
        assert_eq!(request.identifier, "federra.icon-check");
        assert!(request.content.user_info.is_none());
        assert!(request.content.category_identifier.is_empty());
        assert!(request.content.sound.is_none());
        assert!(request.content.body.contains(env!("CARGO_PKG_VERSION")));
    }

    #[cfg(all(feature = "desktop-tests", target_os = "macos"))]
    #[test]
    fn dock_counts_messages_and_clears_after_reading() {
        let mut rooms = vec![crate::view::tests::room(); 4];
        for (i, room) in rooms.iter_mut().enumerate() {
            room.unread = i as u64 + 2;
        }
        rooms[2].space = true;
        rooms[3].invited = true;
        assert_eq!(super::dock_count(&rooms), 5);
        rooms[0].unread = 0;
        assert_eq!(super::dock_count(&rooms), 3);
        rooms[1].unread = 0;
        assert_eq!(super::dock_count(&rooms), 0);
        assert_eq!(super::dock_count(&[]), 0);
    }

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
    fn locked_notice_has_no_quick_actions() {
        let n = element_native::Notice {
            event: "$msg".into(),
            room: "!room:server".into(),
            title: "Federra".into(),
            body: "Новое сообщение".into(),
        };
        let request = super::mac_request(n, "device", None, true);
        assert!(request.content.category_identifier.is_empty());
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
        let request = super::mac_request(n, "device", Some("tone.wav".into()), false);
        assert_eq!(request.content.category_identifier, "message");
        assert_eq!(
            request.content.sound,
            Some(usernotifications::NotificationSound::Named(
                "tone.wav".into()
            ))
        );
        // The Swift bridge reports custom sounds as Unknown on readback.
        let result = request.bridge_roundtrip().unwrap();
        assert!(result.content.sound.is_some());
        assert_eq!(result.content.body, "Новое сообщение");
        assert_eq!(result.content.thread_identifier, "device/!room:server");
        let now = std::time::SystemTime::now();
        let notice = usernotifications::Notification {
            date: now,
            request: result,
        };
        assert!(super::belongs_to_profile(&notice, "device"));
        assert!(!super::belongs_to_profile(&notice, "other"));
        assert!(!super::belongs_to_profile(&notice, ""));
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
    fn locked_preview_keeps_routes_until_unlock_but_not_across_accounts() {
        use super::{Messenger, Panel, Request};
        use element_native::Manage;
        use gpui_kit::TestAppContext;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        let preview = Manage::PreviewSpace {
            address: "!club:example.org".into(),
            via: vec!["one.example".into(), "two.example".into()],
        };
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.panel = Panel::Chats;
                v.desktop.ready = true;
                v.privacy.locked = true;
                assert!(v.queue_request(Request::Preview(preview.clone())));
                v.follow_notice(w, cx);
                assert_eq!(v.desktop.preview.as_ref(), Some(&preview));
                assert!(v.panel == Panel::Chats && !v.busy);
                v.privacy.locked = false;
                v.follow_notice(w, cx);
                assert!(v.desktop.preview.is_none());

                v.privacy.locked = true;
                v.queue_request(Request::Preview(preview.clone()));
                v.clear_account(w, cx);
                assert!(v.desktop.preview.is_none());
            });
        });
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
                marked_unread: false,
                mentioned: false,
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
                latest_event: None,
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

    #[test]
    fn settings_notice_example_respects_privacy() {
        use super::{Delivery, notice_example, tr};
        assert_eq!(notice_example(Delivery::Off), None);
        assert_eq!(
            notice_example(Delivery::Hidden),
            Some(("Federra", tr::new_message()))
        );
        let (title, body) = notice_example(Delivery::Preview).unwrap();
        assert!(title.contains("Anna") && body.contains("10"));
    }
}
