use super::*;
use gpui_kit::base::Disableable;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Privacy {
    pub enabled: bool,
    pub locked: bool,
    system_prompt_pending: bool,
    pub checking: bool,
    pub failed: bool,
    pub activity: std::rc::Rc<std::cell::Cell<Option<Instant>>>,
    pub options: Options,
    pub deferred: bool,
    pub danger: element_native::DangerZoneSettings,
    pending_danger: Option<element_native::DangerOption>,
    editing: Options,
    confirmed: bool,
    invalid: bool,
    unavailable: bool,
    until: Option<Instant>,
    failures: u8,
    away_since: Option<Instant>,
    generation: u64,
}

use element_native::screen_lock::{self, Attempt, Options};

fn start_lock() -> Result<Option<(Options, u8)>, ChatError> {
    screen_lock::finish_pending_erase(|| {
        #[cfg(target_os = "macos")]
        crate::room_sound::clear_sounds()?;
        Ok(())
    })?;
    screen_lock::load_with_failures()
}

fn authenticate(reason: &'static str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut cmd = std::process::Command::new(exe.with_file_name(if cfg!(windows) {
        "FederraAuth.exe"
    } else {
        "FederraAuth"
    }));
    cmd.arg(reason).arg(std::process::id().to_string());
    cmd.status().is_ok_and(|s| s.success())
}

impl Messenger {
    pub(super) fn init_privacy(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match start_lock() {
            Ok(None) => {}
            Ok(Some((options, failures))) => {
                self.privacy.failures = failures;
                self.privacy.options = options;
                self.privacy.enabled = true;
            }
            Err(_) => {
                self.privacy.unavailable = true;
                self.privacy.enabled = true;
            }
        }
        self.privacy.danger = element_native::load_danger_zone();
        self.privacy.deferred = self.privacy.enabled;
        self.privacy.locked = self.privacy.enabled;
        self.privacy.system_prompt_pending = self.privacy.locked;
        cx.observe_window_activation(w, |v, w, cx| v.prompt_if_active(w, cx))
            .detach();
        self.prompt_after_frame(w, cx);
        let owner = cx.weak_entity();
        let handle = w.window_handle();
        cx.on_system_sleep(move |cx| {
            let _ = handle.update(cx, |_, w, cx| {
                if let Some(view) = owner.upgrade() {
                    view.update(cx, |v, cx| v.lock_screen(w, cx));
                }
            });
        })
        .detach();
        cx.spawn_in(w, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this
                    .update_in(cx, |v, w, cx| {
                        v.check_timeout(w, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn prompt_after_frame(&self, w: &mut Window, cx: &Context<Self>) {
        let view = cx.weak_entity();
        w.on_next_frame(move |w, cx| {
            let _ = view.update(cx, |v, cx| v.prompt_if_active(w, cx));
        });
    }

    fn prompt_if_active(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.privacy.take_system_prompt(w.is_window_active()) {
            self.unlock(w, cx);
        }
    }

    pub(super) fn check_timeout(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let p = &mut self.privacy;
        if p.until.is_some_and(|t| t <= Instant::now()) {
            p.until = None;
            cx.notify();
        }
        if !p.enabled || p.locked {
            return;
        }
        let away = !p.checking && !w.is_window_active() && cx.active_window().is_none();
        if away {
            p.away_since.get_or_insert_with(Instant::now);
        } else {
            p.away_since = None;
        }
        if p.timed_out() {
            self.lock_screen(w, cx);
        }
    }

    pub(super) fn lock_screen(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.privacy.generation += 1;
        self.privacy.checking = false;
        if !self.privacy.enabled {
            return;
        }
        self.reset_lock_form(w, cx);
        self.revealed_spoilers.clear();
        self.formatting.link = None;
        self.privacy.locked = true;
        self.privacy.system_prompt_pending = true;
        self.privacy.failed = false;
        self.player = None;
        self.media = None;
        if let Some(transfer) = &self.transfer {
            transfer.cancel();
        }
        self.desktop.protect();
        if let Some(window) = self.settings_window.take() {
            let _ = window.update(cx, |_, w, _| w.remove_window());
        }
        base::TextSelection::clear(w, cx);
        self.focus.focus(w, cx);
        self.prompt_after_frame(w, cx);
        cx.notify();
    }

    pub(super) fn reset_lock_form(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.pin.update(cx, |field, cx| field.set_value("", w, cx));
        self.pin_confirm
            .update(cx, |field, cx| field.set_value("", w, cx));
        self.privacy.editing = self.privacy.options;
        self.privacy.pending_danger = None;
        self.privacy.confirmed = false;
        self.privacy.invalid = false;
    }

    fn apply_danger_update(
        &mut self,
        option: element_native::DangerOption,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        match element_native::update_danger_zone(option, enabled) {
            Ok(next) => {
                self.privacy.danger = next;
                self.privacy.failed = false;
                if self.in_settings {
                    cx.emit(settings::Change::DangerZone(next));
                }
            }
            Err(_) => {
                self.privacy.failed = true;
            }
        }
        cx.notify();
    }

    fn request_danger_toggle(
        &mut self,
        option: element_native::DangerOption,
        enable: bool,
        cx: &mut Context<Self>,
    ) {
        if enable {
            if !self.privacy.danger.is_enabled(option) {
                self.privacy.pending_danger = Some(option);
                cx.notify();
            }
            return;
        }
        self.privacy.pending_danger = None;
        self.apply_danger_update(option, false, cx);
    }

    fn confirm_danger_toggle(&mut self, cx: &mut Context<Self>) {
        let Some(option) = self.privacy.pending_danger.take() else {
            return;
        };
        self.apply_danger_update(option, true, cx);
    }

    pub(super) fn configure_lock(
        &mut self,
        next: Option<Options>,
        pin: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.privacy.checking || self.privacy.locked {
            return;
        }
        self.privacy.checking = true;
        self.privacy.failed = false;
        let generation = self.privacy.generation;
        let task = cx.background_spawn(async move {
            if !authenticate(tr(
                "Изменить блокировку Federra",
                "Change Federra screen lock",
            )) {
                return Err(ChatError::Storage);
            }
            screen_lock::prepare(next, &pin)
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |v, w, cx| {
                if generation != v.privacy.generation {
                    return;
                }
                v.privacy.checking = false;
                if result.and_then(|save| save()).is_err() {
                    v.privacy.failed = true;
                } else {
                    v.privacy.enabled = next.is_some();
                    v.privacy.failures = 0;
                    v.privacy.options = next.unwrap_or_default();
                    v.privacy.activity.set(Some(Instant::now()));
                    v.privacy.away_since = None;
                    v.reset_lock_form(w, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn unlock(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.unlock_with(w, cx, screen_lock::verify);
    }

    fn unlock_with(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        verify: fn(&str) -> Result<Attempt, ChatError>,
    ) {
        if !self.privacy.locked || self.privacy.checking || self.privacy.until.is_some() {
            return;
        }
        if self.privacy.unavailable {
            cx.restart();
            return;
        }
        let pin_mode = self.privacy.options.pin;
        let pin = self.pin.read(cx).value().to_string();
        if pin_mode && !screen_lock::valid_secret(&pin) {
            self.privacy.invalid = true;
            cx.notify();
            return;
        }
        self.privacy.system_prompt_pending = false;
        self.privacy.invalid = false;
        self.privacy.checking = true;
        self.privacy.failed = false;
        let generation = self.privacy.generation;
        self.pin.update(cx, |field, cx| field.set_value("", w, cx));
        let task = cx.background_spawn(async move {
            if pin_mode {
                verify(&pin)
            } else if authenticate(tr("Разблокировать Federra", "Unlock Federra")) {
                Ok(Attempt::Accepted)
            } else {
                Err(ChatError::Storage)
            }
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |v, w, cx| {
                if matches!(result, Ok(Attempt::Erase)) {
                    v.privacy.unavailable = true;
                    cx.restart();
                    return;
                }
                if generation != v.privacy.generation {
                    return;
                }
                v.privacy.checking = false;
                match result {
                    Ok(Attempt::Accepted) => {
                        v.privacy.activity.set(Some(Instant::now()));
                        v.privacy.away_since = None;
                        v.privacy.failures = 0;
                        v.privacy.locked = false;
                        if std::mem::take(&mut v.privacy.deferred) {
                            v.resume(w, cx);
                        }
                        v.follow_notice(w, cx);
                    }
                    Ok(Attempt::Denied(n)) => {
                        v.privacy.failures = n;
                        v.privacy.failed = true;
                        v.privacy.until = Some(
                            Instant::now() + Duration::from_secs(1 << n.saturating_sub(1).min(5)),
                        );
                        v.pin.update(cx, |field, cx| field.focus(w, cx));
                    }
                    Err(_) => v.privacy.failed = true,
                    Ok(Attempt::Erase) => unreachable!(),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn lock_view(&self, cx: &Context<Self>) -> Div {
        let p = &self.privacy;
        static ICON: std::sync::OnceLock<Arc<RenderImage>> = std::sync::OnceLock::new();
        let pin = p.options.pin && !p.unavailable;
        let note = if p.unavailable {
            tr(
                "Хранилище недоступно. Повторите запуск.",
                "Storage unavailable. Restart to retry.",
            )
            .to_owned()
        } else if p.invalid {
            tr(
                "Введите 6 цифр или кодовую фразу (от 8 символов)",
                "Enter 6 digits or a passphrase (8+ characters)",
            )
            .into()
        } else if p.failed {
            tr(
                "Не удалось разблокировать. Повторите попытку.",
                "Unable to unlock. Try again.",
            )
            .into()
        } else if pin {
            tr(
                "Введите PIN или кодовую фразу для доступа к чатам",
                "Enter your PIN or passphrase to access chats",
            )
            .into()
        } else {
            tr(
                "Подтвердите личность для доступа к чатам",
                "Authenticate to access chats",
            )
            .into()
        };
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .bg(tone(0xf1f5fa))
            .text_color(tone(0x172438))
            .child(
                div()
                    .w(px(350.))
                    .max_w_full()
                    .p_6()
                    .rounded(px(24.))
                    .shadow_md()
                    .bg(tone(0xffffff))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .child(
                        img(ICON
                            .get_or_init(|| {
                                account::app_icon()
                                    .to_image_data(cx.svg_renderer())
                                    .expect("bundled application icon")
                            })
                            .clone())
                        .size(px(86.))
                        .rounded(px(19.)),
                    )
                    .child(
                        div()
                            .text_size(px(21.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Federra"),
                    )
                    .child(
                        div()
                            .text_center()
                            .text_color(tone(if p.failed || p.unavailable {
                                0xa93324
                            } else {
                                0x536980
                            }))
                            .child(note),
                    )
                    .when(pin && p.options.limit > 0, |d| {
                        let left=p.options.limit.saturating_sub(p.failures);
                        d.child(div().text_center().text_color(tone(0xa93324)).child(if left == 1 {
                            tr("Последняя попытка. Неверный PIN или кодовая фраза удалит все локальные данные Federra.", "Last attempt. An incorrect PIN or passphrase will erase all local Federra data.").to_owned()
                        } else {
                            format!("{} {left}", tr("Попыток до удаления локальных данных:", "Attempts before local data erasure:"))
                        }))
                    })
                    .when(pin, |d| {
                        d.child(
                            Input::new(&self.pin)
                                .aria_label(tr("PIN или кодовая фраза", "PIN or passphrase"))
                                .disabled(p.checking),
                        )
                    })
                    .child(
                        Button::new("unlock-app")
                            .primary()
                            .w_full()
                            .label(if p.unavailable {
                                tr("Перезапустить", "Restart")
                            } else if p.until.is_some() {
                                tr("Подождите…", "Please wait…")
                            } else {
                                tr("Разблокировать", "Unlock")
                            })
                            .disabled(p.checking || p.until.is_some())
                            .on_click(cx.listener(|v, _, w, cx| v.unlock(w, cx))),
                    ),
            )
    }
    fn save_security(&mut self, enable: bool, w: &mut Window, cx: &mut Context<Self>) {
        let next = enable.then_some(self.privacy.editing);
        let mut code = String::new();
        if let Some(o) = next
            && o.pin
        {
            code = self.pin.read(cx).value().to_string();
            if ((!self.privacy.options.pin || !code.is_empty())
                && !screen_lock::valid_secret(&code))
                || code != self.pin_confirm.read(cx).value().as_ref()
                || o.limit != 0 && !self.privacy.confirmed
            {
                self.privacy.invalid = true;
                cx.notify();
                return;
            }
        }
        self.reset_lock_form(w, cx);
        if self.in_settings {
            cx.emit(settings::Change::ConfigureLock(next, code))
        } else {
            self.configure_lock(next, code, w, cx);
        }
    }

    pub(super) fn security_panel(&self, cx: &Context<Self>) -> Div {
        use component::{
            switch::Switch,
            tab::{Tab, TabBar},
        };
        let p = &self.privacy;
        let o = p.editing;
        use component::menu::{DropdownMenu, PopupMenuItem};
        let choice = |id: &'static str,
                      title: &'static str,
                      values: Vec<(u32, &'static str)>,
                      selected: u32,
                      set: fn(&mut Options, u32)| {
            let owner = cx.weak_entity();
            let caption = values
                .iter()
                .find(|(n, _)| *n == selected)
                .unwrap_or(&values[0])
                .1;
            drawer::form_row().child(title).child(
                Button::new(id)
                    .compact()
                    .accessibility_label(format!("{title} · {caption}"))
                    .label(format!("{caption}  ▾"))
                    .dropdown_menu(move |mut menu, _, _| {
                        for &(n, name) in &values {
                            let owner = owner.clone();
                            menu = menu.item(
                                PopupMenuItem::new(name).checked(selected == n).on_click(
                                    move |_, _, cx| {
                                        let _ = owner.update(cx, |v, cx| {
                                            set(&mut v.privacy.editing, n);
                                            v.privacy.invalid = false;
                                            v.privacy.confirmed = false;
                                            cx.notify();
                                        });
                                    },
                                ),
                            );
                        }
                        menu
                    }),
            )
        };
        let help = |s: &'static str| {
            div()
                .text_size(rems(12. / 13.))
                .text_color(tone(0x536980))
                .child(s)
        };
        let minutes = |first| {
            vec![
                (0, first),
                (1, tr("1 мин", "1 min")),
                (5, tr("5 мин", "5 min")),
                (15, tr("15 мин", "15 min")),
                (30, tr("30 мин", "30 min")),
            ]
        };
        let label = tr(
            "Подтверждаю удаление данных",
            "I confirm local data erasure",
        );
        let failures = tr("Ошибок входа подряд", "Consecutive unlock failures");
        div().flex().flex_col()
        .child(drawer::heading(tr("Блокировка Federra","Federra lock")))
        .child(drawer::form_group()
            .child(drawer::form_row().child(tr("Разблокировка","Unlock with")).child(
                TabBar::new("unlock-mode").segmented()
                .child(Tab::new().label(tr("Система","System"))).child(Tab::new().label(tr("PIN / фраза","PIN / passphrase")))
                .selected_index(o.pin as usize)
                .on_click(cx.listener(|v, i: &usize, _, cx| {
                    v.privacy.editing.pin = *i == 1;
                    v.privacy.editing.limit = 0;
                    v.privacy.invalid = false;
                    v.privacy.confirmed = false;
                    cx.notify();
                }))))
            .when(o.pin,|d|d.child(div().flex().flex_col().gap_2().pb_2()
                .child(Input::new(&self.pin).aria_label(tr("PIN или кодовая фраза","PIN or passphrase")))
                .child(Input::new(&self.pin_confirm).aria_label(tr("Повторите PIN или фразу","Repeat PIN or passphrase")))
                .child(help(if p.options.pin {
                    tr("Введите 6 цифр или кодовую фразу (от 8 символов). Оставьте оба поля пустыми, чтобы сохранить текущий секрет.","Enter 6 digits or a passphrase (8+ characters). Leave both fields empty to keep your current secret.")
                } else {
                    tr("Введите 6 цифр или кодовую фразу длиной от 8 до 128 символов.","Enter 6 digits or a passphrase between 8 and 128 characters.")
                }))))
            .child(drawer::separator())
            .child(choice("away-delay",tr("В фоне","In background"),minutes(tr("Сразу","Immediately")),o.away,|o,n|o.away=n))
            .child(drawer::separator())
            .child(choice("idle-delay",tr("Без действий","When idle"),minutes(tr("Никогда","Never")),o.idle,|o,n|o.idle=n)))
        .child(help(tr("При запуске и переходе в сон блокировка срабатывает сразу.","Lock immediately at startup and on system sleep.")).px_3().mt_2())
        .child(drawer::heading(tr("Автоудаление данных","Automatic data erasure")))
        .child(drawer::form_group()
            .when(!o.pin,|d|d.child(drawer::form_row().child(drawer::form_label(failures,tr("Доступно только при разблокировке по PIN или кодовой фразе.","Only available when unlocking with a PIN or passphrase.")))
                .child(Button::new("setup-erase-pin").compact().label(tr("Настроить PIN / фразу…","Set up PIN / passphrase…"))
                    .on_click(cx.listener(|v,_,w,cx|{
                        v.privacy.editing.pin=true;
                        v.privacy.editing.limit=0;
                        v.privacy.confirmed=false;
                        v.privacy.invalid=false;
                        v.pin.update(cx, |field,cx| field.focus(w,cx));
                        cx.notify();
                    })))))
            .when(o.pin,|d|d.child(choice("pin-limit",failures,vec![(0,tr("Выкл.","Off")),(3,"3"),(5,"5")],o.limit.into(),|o,n|o.limit=n as u8))
            .when(o.limit!=0,|d|d.child(div().text_color(tone(0xa93324)).child(tr("Любой человек может запустить удаление неверным PIN или фразой. Все аккаунты, чаты, файлы и ключи Federra на этом компьютере будут удалены. Без резервной копии история может быть утрачена. Сервер и экспортированные файлы не затрагиваются.","Anyone entering wrong PINs or passphrases can trigger erasure. All local accounts, chats, files and keys will be removed. Without a backup you may lose history. Server data and exports are unaffected.")))
            .child(drawer::form_row().child(div().min_w_0().flex_1().child(label))
                .child(Switch::new("confirm-erase").color(rgb(0x087aff)).accessibility_label(label).checked(p.confirmed)
                .on_change(cx.listener(|v,b:&bool,_,cx|{v.privacy.confirmed = *b;cx.notify()})))))))
        .when(p.invalid || p.failed,|d|d.child(div().text_color(tone(0xa93324)).child(if p.invalid{tr("Проверьте PIN или кодовую фразу (6 цифр или 8–128 символов), повтор и подтверждение удаления.","Check PIN or passphrase (6 digits or 8–128 characters), confirmation and erase consent.")}else{tr("Не удалось подтвердить изменение.","Could not confirm changes.")})))
        .child(div().flex().flex_wrap().items_center().justify_end().gap_2().py_2()
            .child(Button::new("screen-lock").primary().disabled(p.checking)
            .label(if p.enabled{tr("Сохранить","Save")}else{tr("Включить блокировку","Enable lock")}).on_click(cx.listener(|v,_,w,cx|v.save_security(true,w,cx))))
            .when(p.enabled,|d|d.child(Button::new("lock-now").label(tr("Заблокировать сейчас","Lock now")).on_click(cx.listener(|v,_,w,cx|if v.in_settings{cx.emit(settings::Change::Lock)}else{v.lock_screen(w,cx)})))
            .child(Button::new("disable-lock").disabled(p.checking).label(tr("Отключить","Disable")).on_click(cx.listener(|v,_,w,cx|v.save_security(false,w,cx))))))
        .child(drawer::form_group()
            .children([
                ("security-devices",tr("Устройства","Devices"),Panel::Devices),
                ("security-backup",tr("Резервная копия ключей","Key backup"),Panel::Backup)
            ].into_iter().enumerate().map(|(i,(id,name,panel))| div()
                .when(i>0,|d|d.child(drawer::separator()))
                .child(drawer::form_row().child(name).child(Button::new(id).compact()
                    .label(tr("Открыть","Open")).accessibility_label(name)
                    .on_click(cx.listener(move |v,_,w,cx|v.select_section(panel,w,cx))))))))
        .child(drawer::heading(tr("Опасная зона","Danger Zone")))
        .child(help(tr(
            "Исключения действуют для всех профилей на этом устройстве при следующем входе или перезапуске Federra.",
            "Exceptions apply to all profiles on this device at the next sign-in or app restart.",
        )).px_3().mb_2())
        .when(self.session.as_ref().is_some_and(|s| s.active_security_settings() != p.danger), |d| d.child(
            help(tr("Сейчас действуют прежние настройки. Перезапустите Federra, чтобы применить изменения.",
                    "Previous settings are still active. Restart Federra to apply changes.")).px_3().mb_2()
        ))
        .child(drawer::form_group()
            .child(drawer::form_row()
                .child(drawer::form_label(
                    tr("Неверифицированные устройства E2EE","Unverified E2EE devices"),
                    tr("По умолчанию ключи отправляются только устройствам с кросс-подписью владельца, а автопересылка исторических ключей отключена.","By default, keys are only shared with cross-signed devices and automatic key forwarding is disabled."),
                ))
                .child(Switch::new("danger-unverified-devices")
                    .color(rgb(0xa93324))
                    .accessibility_label(tr("Разрешить неверифицированные устройства","Allow unverified devices"))
                    .checked(p.danger.allow_unverified_devices)
                    .on_change(cx.listener(|v, enabled: &bool, _, cx| {
                        v.request_danger_toggle(element_native::DangerOption::AllowUnverifiedDevices, *enabled, cx);
                    }))))
            .child(drawer::separator())
            .child(drawer::form_row()
                .child(drawer::form_label(
                    tr("Незашифрованный HTTP (dev)","Insecure HTTP (dev)"),
                    tr("По умолчанию разрешён только HTTPS. Включайте лишь для локальных тестовых серверов.","HTTPS is enforced by default. Enable only for local test servers."),
                ))
                .child(Switch::new("danger-insecure-http")
                    .color(rgb(0xa93324))
                    .accessibility_label(tr("Разрешить HTTP","Allow insecure HTTP"))
                    .checked(p.danger.allow_insecure_http)
                    .on_change(cx.listener(|v, enabled: &bool, _, cx| {
                        v.request_danger_toggle(element_native::DangerOption::AllowInsecureHttp, *enabled, cx);
                    })))))
        .when_some(p.pending_danger, |d, option| {
            let warning = element_native::danger_warning(option);
            d.child(
                div()
                    .id("danger-warning")
                    .test_support()
                    .mt_2()
                    .p_3()
                    .rounded_xl()
                    .border_1()
                    .border_color(tone(0xa93324))
                    .bg(tone(0xfff5f4))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tone(0xa93324))
                            .child(warning.title),
                    )
                    .child(div().text_size(rems(12. / 13.)).child(warning.summary))
                    .children(warning.risks.into_iter().map(|risk| {
                        div()
                            .text_size(rems(12. / 13.))
                            .text_color(tone(0x536980))
                            .child(format!("• {risk}"))
                    }))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .pt_1()
                            .child(
                                Button::new("danger-cancel")
                                    .compact()
                                    .label(tr("Отмена", "Cancel"))
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        v.privacy.pending_danger = None;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("danger-confirm")
                                    .compact()
                                    .danger()
                                    .label(warning.confirm_label)
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        v.confirm_danger_toggle(cx);
                                    })),
                            ),
                    ),
            )
        })
    }
}

impl Privacy {
    fn take_system_prompt(&mut self, active: bool) -> bool {
        active
            && self.locked
            && !self.options.pin
            && !self.unavailable
            && !self.checking
            && std::mem::take(&mut self.system_prompt_pending)
    }

    fn timed_out(&self) -> bool {
        self.options.should_lock(
            self.away_since.map(|t| t.elapsed()),
            self.activity.get().map(|t| t.elapsed()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, Privacy};

    #[test]
    fn system_prompt_waits_for_focus_and_never_loops_after_cancel() {
        let mut p = Privacy {
            locked: true,
            system_prompt_pending: true,
            ..Privacy::default()
        };
        assert!(!p.take_system_prompt(false));
        assert!(p.take_system_prompt(true));
        assert!(!p.take_system_prompt(true));
        p.system_prompt_pending = true;
        p.options.pin = true;
        assert!(!p.take_system_prompt(true));
        p.options.pin = false;
        p.unavailable = true;
        assert!(!p.take_system_prompt(true));
    }
    #[test]
    fn erasure_setup_only_changes_the_draft() {
        use super::super::{Messenger, Panel};
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.in_settings = true;
            v.preview = true;
            v.panel = Panel::Security;
            v.privacy = Privacy::default();
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click("away-delay", cx);
            w.render_frame(cx);
            w.within("popup-menu").click(1usize, cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).privacy.editing.away, 1);
            assert_eq!(view.read(cx).privacy.options.away, 0);
            w.click("setup-erase-pin", cx);
            let p = &view.read(cx).privacy;
            assert!(p.editing.pin);
            assert!(!p.options.pin && !p.confirmed && !p.enabled);
            assert_eq!(p.editing.limit, 0);
        });
    }
    #[test]
    fn separate_background_and_idle_deadlines() {
        let mut p = Privacy {
            away_since: Some(Instant::now()),
            ..Default::default()
        };
        assert!(p.timed_out());
        p.options.away = 1;
        assert!(!p.timed_out());
        p.away_since = Some(Instant::now() - Duration::from_secs(60));
        assert!(p.timed_out());
        p.away_since = None;
        p.activity
            .set(Some(Instant::now() - Duration::from_secs(300)));
        assert!(p.timed_out());
        p.options.idle = 0;
        assert!(!p.timed_out());
    }

    #[test]
    fn danger_zone_requires_explicit_warning_confirmation_before_enabling() {
        use super::super::{Messenger, Panel};
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.in_settings = true;
            v.preview = true;
            v.panel = Panel::Security;
            v.privacy = Privacy::default();
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("danger-warning").is_none());
            assert!(!view.read(cx).privacy.danger.allow_unverified_devices);

            // Requesting activation opens the warning card without enabling the setting.
            view.update(cx, |v, cx| {
                v.request_danger_toggle(
                    element_native::DangerOption::AllowUnverifiedDevices,
                    true,
                    cx,
                );
            });
            w.render_frame(cx);
            assert!(w.try_find("danger-warning").is_some());
            assert!(w.try_find("danger-confirm").is_some());
            assert!(!view.read(cx).privacy.danger.allow_unverified_devices);

            // Cancelling dismisses the warning and keeps the strict default intact.
            w.click("danger-cancel", cx);
            w.render_frame(cx);
            assert!(w.try_find("danger-warning").is_none());
            assert!(!view.read(cx).privacy.danger.allow_unverified_devices);
        });
    }

    #[test]
    fn passphrase_accepted_by_unlock_validation_and_short_secret_rejected() {
        use super::super::Messenger;
        use gpui_kit::TestAppContext;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.privacy.enabled = true;
            v.privacy.locked = true;
            v.privacy.options.pin = true;
            v
        });
        cx.update(|w, cx| {
            // Short invalid secret is rejected before spawning background verification.
            let pin_input = view.read(cx).pin.clone();
            pin_input.update(cx, |f, cx| f.set_value("abc", w, cx));
            view.update(cx, |v, cx| {
                v.unlock_with(w, cx, |_| panic!("invalid input reached verification"))
            });
            assert!(view.read(cx).privacy.invalid);
            assert!(!view.read(cx).privacy.checking);

            // Valid 8..=128 char passphrase must pass UI validation and enter checking state.
            pin_input.update(cx, |f, cx| {
                f.set_value("correct-horse-battery-staple", w, cx)
            });
            view.update(cx, |v, cx| {
                v.unlock_with(w, cx, |secret| {
                    assert_eq!(secret, "correct-horse-battery-staple");
                    Ok(super::Attempt::Accepted)
                })
            });
            assert!(
                !view.read(cx).privacy.invalid,
                "valid passphrase must not be rejected as invalid"
            );
            assert!(view.read(cx).privacy.checking);
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert!(!view.read(cx).privacy.locked);
            assert!(!view.read(cx).privacy.checking);
        });
    }
}
