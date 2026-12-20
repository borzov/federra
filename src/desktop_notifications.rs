use super::*;
use element_native::{Delivery, Notice, NoticeSettings};
use tokio::sync::mpsc::{Receiver, Sender};

pub(super) struct Target {
    room: String,
    tag: Option<String>,
}

pub(super) fn link(sender: &Sender<Target>, url: String) {
    if let Some(room) = element_native::linked_room(url) {
        let _ = sender.try_send(Target { room, tag: None });
    }
}

#[derive(Default)]
pub(super) struct Desktop {
    pub settings: NoticeSettings,
    pub ready: bool,
    pending: Option<Target>,
    generation: Arc<()>,
    #[cfg(target_os = "macos")]
    delegate: Option<usernotifications::UserNotificationCenter>,
    #[cfg(target_os = "windows")]
    clicks: Option<Sender<Target>>,
}

impl Desktop {
    pub(super) fn rooms_updated(&mut self, rooms: &[Chat]) {
        if self
            .pending
            .as_ref()
            .is_some_and(|target| !rooms.iter().any(|room| room.id == target.room))
        {
            self.pending = None;
        }
    }

    pub fn reset(&mut self) {
        self.settings = NoticeSettings::default();
        self.ready = false;
        self.pending = None;
        self.generation = Arc::new(());
        clear();
    }
}

#[cfg(target_os = "macos")]
fn mac_request(n: Notice, tag: &str) -> usernotifications::NotificationRequest {
    use usernotifications::*;
    let content = NotificationContent::new(n.title, n.body)
        .with_sound(NotificationSound::Default)
        .with_thread_identifier(format!("{tag}/{}", n.room))
        .with_user_info(NotificationUserInfo::from([
            ("room_id".into(), n.room.into()),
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
        tx: Sender<Target>,
        mut rx: Receiver<Target>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
                    if !response.is_default_action() {
                        return;
                    }
                    let Some(info) = response.notification.request.content.user_info else {
                        return;
                    };
                    if let (Some(room), Some(tag)) = (
                        info.get("room_id").and_then(NotificationValue::as_str),
                        info.get("element_device")
                            .and_then(NotificationValue::as_str),
                    ) {
                        let _ = tx.try_send(Target {
                            room: room.into(),
                            tag: Some(tag.into()),
                        });
                    }
                });
            self.desktop.delegate = UserNotificationCenter::with_callbacks(callbacks).ok();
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
                        v.desktop.pending = Some(target);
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

    pub(super) fn follow_notice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.desktop.ready || self.connection == Some(Connection::Expired) {
            return;
        }
        let Some(target) = &self.desktop.pending else {
            return;
        };
        if target.tag.as_ref().is_some_and(|tag| {
            self.desktop.settings.delivery == Delivery::Off
                || tag.is_empty()
                || tag != &self.desktop.settings.tag
        }) {
            self.desktop.pending = None;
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
        self.desktop.pending = None;
        cx.activate(true);
        w.activate_window();
        self.open(room, w, cx);
    }

    pub(super) fn deliver(&self, items: Vec<Notice>, w: &mut Window, cx: &mut Context<Self>) {
        if items.is_empty() {
            return;
        }
        let tag = self.desktop.settings.tag.clone();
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
                    generation.strong_count() == 0 || windows::show(n, tag.clone(), clicks.clone())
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
    #[cfg(target_os = "macos")]
    #[test]
    fn mac_request_retains_opaque_route_through_swift_bridge() {
        let n = element_native::Notice {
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
