//! A separate native window owns its focus and forms. The main window owns sync and logout.
use super::*;

pub(super) enum Change {
    OpenNotifications,
    RefreshRooms,
    Appearance(appearance::Appearance),
    Delivery(element_native::Delivery, String),
    Recovered,
    Lock,
    ConfigureLock(Option<element_native::screen_lock::Options>, String),
    DangerZone(element_native::DangerZoneSettings),
    SignOut(bool),
    OpenDeletion,
}
impl EventEmitter<Change> for Messenger {}

fn same_account(main: &Messenger, child: &Messenger) -> bool {
    main.connection != Some(Connection::Expired)
        && match (&main.session, &child.session) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            #[cfg(feature = "desktop-tests")]
            (None, None) => main.preview && child.preview,
            _ => false,
        }
}

impl Messenger {
    pub(super) fn apply_enter_mode(&self, cx: &mut Context<Self>) {
        for input in std::iter::once(&self.draft)
            .chain(self.thread.as_ref().map(|t| &t.input))
            .chain(self.editing.as_ref().map(|(_, i)| i))
        {
            input.update(cx, |field, cx| {
                field.set_submit_on_enter(!self.appearance.modified_enter, cx)
            });
        }
    }

    pub(super) fn load_settings_name(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.session.clone() else {
            return;
        };
        let request = cx.background_spawn(async move {
            let page = s
                .manage(element_native::Manage::Profile, String::new())
                .ok()?;
            page.rows.get(1).map(|row| row.label.clone())
        });
        cx.spawn(async move |this, cx| {
            let name = request.await;
            let _ = this.update(cx, |v, cx| {
                v.settings_name = name.filter(|n| n != tr::no_name_set());
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn open_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(Panel::General, w, cx)
    }

    pub(super) fn open_notification_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(Panel::Notifications, w, cx)
    }

    pub(super) fn open_settings_at(
        &mut self,
        section: Panel,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.privacy.locked
            || self.opening_settings
            || self.in_settings
            || self.connection == Some(Connection::Expired)
        {
            return;
        }
        if let Some(handle) = self.settings_window
            && handle
                .update(cx, |_, window, cx| {
                    window.activate_window();
                    if matches!(section, Panel::Notifications | Panel::Shortcuts)
                        && let Some(view) = &self.settings_view
                    {
                        let _ = view.update(cx, |v, cx| {
                            if !matches!(v.panel, Panel::Manage | Panel::Logout | Panel::Forget) {
                                v.select_section(section, window, cx);
                            }
                        });
                    }
                })
                .is_ok()
        {
            return;
        }
        self.opening_settings = true;
        if self.session.is_some() {
            self.privacy.danger = element_native::load_danger_zone();
        }
        let owner = cx.entity();
        let settings = window_size::Kind::Settings;
        let task = gpui_kit::open_window(settings.options(cx), cx, move |w, cx| {
            w.set_window_title(tr::federra_settings());
            cx.new(|cx| {
                settings.observe(w, cx);
                let mut v = Self::new(w, cx);
                v.in_settings = true;
                v.search = Self::filter_input(w, cx, tr::search_settings());
                v.panel = section;
                v.restored = true;
                let main = owner.read(cx);
                v.session = main.session.clone();
                v.privacy.options = main.privacy.options;
                v.privacy.enabled = main.privacy.enabled;
                if v.session.is_some() {
                    v.privacy.danger = element_native::load_danger_zone();
                }
                v.privacy.activity = main.privacy.activity.clone();
                v.privacy.locked = main.privacy.locked;
                #[cfg(feature = "desktop-tests")]
                {
                    v.preview = main.preview;
                }
                v.appearance = main.appearance.clone();
                cx.observe_window_appearance(w, |v, w, cx| {
                    if v.appearance.follows_system() {
                        v.appearance.apply(w, cx);
                        cx.notify();
                    }
                })
                .detach();
                v.start_language = main.start_language.clone();
                v.desktop.ready = main.desktop.ready;
                v.desktop.settings.delivery = main.desktop.settings.delivery;
                v.desktop.settings.tag = main.desktop.settings.tag.clone();
                v.load_settings_name(cx);
                if section == Panel::Notifications {
                    v.load_notification_keywords(w, cx);
                }
                #[cfg(target_os = "macos")]
                if v.session.is_some() {
                    v.check_notification_access(false, w, cx);
                    cx.observe_window_activation(w, |v, w, cx| {
                        if w.is_window_active() {
                            v.check_notification_access(false, w, cx);
                        }
                    })
                    .detach();
                }
                v.drawer_focus.focus(w, cx);
                cx.observe_release_in(&owner, w, |_, _, w, _| w.remove_window())
                    .detach();
                cx.observe_in(&owner, w, |child, owner, w, cx| {
                    let parent = owner.read(cx);
                    if parent.privacy.locked || !same_account(parent, child) {
                        w.remove_window();
                        return;
                    }
                    child.privacy.failed = parent.privacy.failed;
                    child.privacy.checking = parent.privacy.checking;
                    if !child.desktop.ready && parent.desktop.ready {
                        child.desktop.ready = true;
                        child.desktop.settings.delivery = parent.desktop.settings.delivery;
                        child.desktop.settings.tag = parent.desktop.settings.tag.clone();
                    }
                    if child.privacy.danger != parent.privacy.danger {
                        child.privacy.danger = parent.privacy.danger;
                    }
                    if child.privacy.options != parent.privacy.options
                        || child.privacy.enabled != parent.privacy.enabled
                    {
                        child.privacy.options = parent.privacy.options;
                        child.privacy.enabled = parent.privacy.enabled;
                        child.reset_lock_form(w, cx);
                    }
                    cx.notify();
                })
                .detach();
                v
            })
        });
        cx.spawn_in(w, async move |this, cx| {
            let opened = task.await;
            let _ = this.update_in(cx, |main, w, cx| {
                main.opening_settings = false;
                let Ok((window, child)) = opened else {
                    main.error = Some(ChatError::Storage);
                    cx.notify();
                    return;
                };
                if main.privacy.locked || !same_account(main, child.read(cx)) {
                    let _ = window.update(cx, |_, w, _| w.remove_window());
                    return;
                }
                main.settings_window = Some(window);
                main.settings_view = Some(child.downgrade());
                cx.observe_release_in(&child, w, move |v, _, w, cx| {
                    if v.settings_window == Some(window) {
                        v.settings_window = None;
                        v.settings_view = None;
                        if v.panel == Panel::Chats
                            && !v.privacy.locked
                            && !v.has_modal_overlay()
                            && v.query.is_none()
                            && v.current.is_some()
                        {
                            v.focus_composer(w, cx);
                        }
                    }
                })
                .detach();
                cx.subscribe_in(&child, w, move |v, source, change: &Change, w, cx| {
                    if !same_account(v, source.read(cx)) {
                        return;
                    }
                    match change {
                        Change::OpenNotifications => v.open_notification_settings(w, cx),
                        Change::RefreshRooms => v.refresh(w, cx),
                        Change::Appearance(value) => {
                            v.reader_list = None;
                            v.appearance = value.clone();
                            v.apply_enter_mode(cx);
                            v.scroll.remeasure();
                            w.refresh();
                        }
                        Change::Delivery(mode, tag) => v.desktop.apply_delivery(*mode, tag.clone()),
                        Change::Lock => v.lock_screen(w, cx),
                        Change::ConfigureLock(options, pin) => {
                            v.configure_lock(*options, pin.clone(), w, cx)
                        }
                        Change::DangerZone(settings) => {
                            v.privacy.danger = *settings;
                        }
                        Change::Recovered => {
                            v.recovery_pending = false;
                            v.refresh(w, cx);
                        }
                        Change::SignOut(_) | Change::OpenDeletion => {
                            if v.busy {
                                source.update(cx, |child, cx| {
                                    child.error = Some(ChatError::InUse);
                                    cx.notify()
                                });
                                return;
                            }
                            let _ = window.update(cx, |_, w, _| w.remove_window());
                            w.activate_window();
                            if let Change::SignOut(pause) = change {
                                if *pause {
                                    v.show_profiles(w, cx);
                                } else {
                                    v.sign_out(false, w, cx);
                                }
                            } else {
                                v.panel = Panel::DeleteAccount;
                                v.error = None;
                            }
                        }
                    }
                    cx.notify();
                })
                .detach();
            });
        })
        .detach();
    }
}
