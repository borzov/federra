use super::*;
use gpui_kit::base::Disableable;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Privacy {
    pub enabled: bool,
    pub locked: bool,
    pub checking: bool,
    pub failed: bool,
    pub activity: std::rc::Rc<std::cell::Cell<Option<Instant>>>,
    pub options: Options,
    pub deferred: bool,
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
        self.privacy.deferred = self.privacy.enabled;
        self.privacy.locked = self.privacy.enabled;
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
        self.privacy.locked = true;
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
        cx.notify();
    }

    pub(super) fn reset_lock_form(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.pin.update(cx, |field, cx| field.set_value("", w, cx));
        self.pin_confirm
            .update(cx, |field, cx| field.set_value("", w, cx));
        self.privacy.editing = self.privacy.options;
        self.privacy.confirmed = false;
        self.privacy.invalid = false;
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
        if !self.privacy.locked || self.privacy.checking || self.privacy.until.is_some() {
            return;
        }
        if self.privacy.unavailable {
            cx.restart();
            return;
        }
        let pin_mode = self.privacy.options.pin;
        let pin = self.pin.read(cx).value().to_string();
        if pin_mode && !screen_lock::valid_pin(&pin) {
            self.privacy.invalid = true;
            cx.notify();
            return;
        }
        self.privacy.invalid = false;
        self.privacy.checking = true;
        self.privacy.failed = false;
        let generation = self.privacy.generation;
        self.pin.update(cx, |field, cx| field.set_value("", w, cx));
        let task = cx.background_spawn(async move {
            if pin_mode {
                screen_lock::verify(&pin)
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
            tr("Введите ровно 6 цифр", "Enter exactly 6 digits").into()
        } else if p.failed {
            tr(
                "Не удалось разблокировать. Повторите попытку.",
                "Unable to unlock. Try again.",
            )
            .into()
        } else if pin {
            tr(
                "Введите PIN для доступа к чатам",
                "Enter your PIN to access chats",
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
                            tr("Последняя попытка. Неверный PIN удалит все локальные данные Federra.", "Last attempt. An incorrect PIN will erase all local Federra data.").to_owned()
                        } else {
                            format!("{} {left}", tr("Попыток до удаления локальных данных:", "Attempts before local data erasure:"))
                        }))
                    })
                    .when(pin, |d| {
                        d.child(Input::new(&self.pin).aria_label("PIN").disabled(p.checking))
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
            if ((!self.privacy.options.pin || !code.is_empty()) && !screen_lock::valid_pin(&code))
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
        let tabs = |id: &'static str,
                    title: &'static str,
                    labels: Vec<&'static str>,
                    selected: usize,
                    set: fn(&mut Options, usize)| {
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .items_center()
                .justify_between()
                .min_h(px(40.))
                .child(title)
                .child(
                    TabBar::new(id)
                        .segmented()
                        .children(labels.into_iter().map(|name| Tab::new().label(name)))
                        .selected_index(selected)
                        .on_click(cx.listener(move |v, i: &usize, _, cx| {
                            set(&mut v.privacy.editing, *i);
                            v.privacy.invalid = false;
                            v.privacy.confirmed = false;
                            cx.notify();
                        })),
                )
        };
        let help = |s: &'static str| {
            div()
                .text_size(rems(12. / 13.))
                .text_color(tone(0x536980))
                .child(s)
        };
        let time = |v| {
            [0, 1, 5, 15, 30]
                .iter()
                .position(|&x| x == v)
                .unwrap_or_default()
        };
        let minutes = |first| vec![first, "1", "5", "15", "30"];
        let label = tr(
            "Подтверждаю удаление данных",
            "I confirm local data erasure",
        );
        div().flex().flex_col().gap_3()
        .child(drawer::settings_card(div()).gap_2()
            .child(tabs("unlock-mode",tr("Разблокировка","Unlock with"),vec![tr("Система","System"),"PIN"],o.pin as usize,|o,i|{o.pin=i==1;o.limit=0}))
            .when(o.pin,|d|d.child(Input::new(&self.pin).aria_label("PIN"))
                .child(Input::new(&self.pin_confirm).aria_label(tr("Повторите PIN","Repeat PIN")))
                .when(p.options.pin,|d|d.child(help(tr("Оставьте оба поля пустыми, чтобы сохранить PIN.","Leave both fields empty to keep your PIN.")))))
            .child(drawer::separator())
            .child(tabs("away-delay",tr("В фоне, мин","Away, min"),minutes(tr("Сразу","Now")),time(o.away),|o,i|o.away=[0,1,5,15,30][i]))
            .child(tabs("idle-delay",tr("Без действий, мин","Idle, min"),minutes(tr("Нет","Off")),time(o.idle),|o,i|o.idle=[0,1,5,15,30][i]))
            .child(help(tr("При запуске и переходе в сон блокировка срабатывает сразу.","Lock immediately at startup and on system sleep."))))
        .child(drawer::settings_card(div()).gap_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("Автоудаление данных","Automatic data erasure")))
            .when(!o.pin,|d|d.child(help(tr("Только с PIN. Можно удалить все локальные данные после 3 или 5 ошибок подряд.","PIN only. Erase all local data after 3 or 5 consecutive incorrect entries.")))
                .child(drawer::row("setup-erase-pin",include_bytes!("icons/lock-keyhole.svg"),tr("Настроить PIN…","Set up PIN…"),false)
                    .test_support().on_click(cx.listener(|v,_,w,cx|{
                        v.privacy.editing.pin=true;
                        v.privacy.editing.limit=0;
                        v.privacy.confirmed=false;
                        v.privacy.invalid=false;
                        v.pin.update(cx, |field,cx| field.focus(w,cx));
                        cx.notify();
                    }))))
            .when(o.pin,|d|d.child(tabs("pin-limit",tr("Ошибок PIN подряд","Consecutive PIN failures"),vec![tr("Выкл.","Off"),"3","5"],match o.limit{3=>1,5=>2,_=>0},|o,i|o.limit=[0,3,5][i]))
            .when(o.limit!=0,|d|d.child(div().text_color(tone(0xa93324)).child(tr("Любой человек может запустить удаление неверным PIN. Все аккаунты, чаты, файлы и ключи Federra на этом компьютере будут удалены. Без резервной копии история может быть утрачена. Сервер и экспортированные файлы не затрагиваются.","Anyone entering wrong PINs can trigger erasure. All local accounts, chats, files and keys will be removed. Without a backup you may lose history. Server data and exports are unaffected.")))
            .child(div().flex().items_center().gap_2().child(div().min_w_0().flex_1().child(label))
                .child(Switch::new("confirm-erase").accessibility_label(label).checked(p.confirmed)
                .on_change(cx.listener(|v,b:&bool,_,cx|{v.privacy.confirmed = *b;cx.notify()})))))))
        .when(p.invalid || p.failed,|d|d.child(div().text_color(tone(0xa93324)).child(if p.invalid{tr("Проверьте PIN, повтор кода и подтверждение удаления.","Check PIN, repeated PIN and erase confirmation.")}else{tr("Не удалось подтвердить изменение.","Could not confirm changes.")})))
        .child(div().flex().flex_wrap().items_center().gap_2()
            .child(Button::new("screen-lock").primary().disabled(p.checking)
            .label(if p.enabled{tr("Сохранить","Save")}else{tr("Включить блокировку","Enable lock")}).on_click(cx.listener(|v,_,w,cx|v.save_security(true,w,cx))))
            .when(p.enabled,|d|d.child(Button::new("lock-now").label(tr("Заблокировать сейчас","Lock now")).on_click(cx.listener(|v,_,w,cx|if v.in_settings{cx.emit(settings::Change::Lock)}else{v.lock_screen(w,cx)})))
            .child(Button::new("disable-lock").disabled(p.checking).label(tr("Отключить","Disable")).on_click(cx.listener(|v,_,w,cx|v.save_security(false,w,cx))))))
        .child(drawer::settings_card(div())
            .child(drawer::row("security-devices",include_bytes!("icons/monitor-smartphone.svg"),tr("Устройства","Devices"),false).on_click(cx.listener(|v,_,w,cx|v.select_section(Panel::Devices,w,cx))))
            .child(drawer::row("security-backup",include_bytes!("icons/key-round.svg"),tr("Резервная копия ключей","Key backup"),false).on_click(cx.listener(|v,_,w,cx|v.select_section(Panel::Backup,w,cx)))))
    }
}

impl Privacy {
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
}
