use super::*;
use element_native::{
    CheckAnswer, CheckMode, CheckState, DeviceChallenge, DeviceCheck, DeviceInfo,
};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default)]
pub(super) struct DevicePanel {
    rows: Vec<DeviceInfo>,
    selected: Option<DeviceInfo>,
    removal: Removal,
    check: Option<(Arc<DeviceCheck>, CheckState)>,
}

#[derive(Default, Clone)]
enum Removal {
    #[default]
    Idle,
    Confirm,
    Password(Arc<DeviceChallenge>),
}

impl DevicePanel {
    pub(super) fn has_selection(&self) -> bool {
        self.selected.is_some()
    }
}
fn activity(last: Option<u64>, now: u64) -> String {
    let Some(last) = last else {
        return crate::tr("Активность неизвестна", "Activity unknown").into();
    };
    let minutes = now.saturating_sub(last) / 60_000;
    match minutes {
        0 => crate::tr("Только что", "Just now").into(),
        1..60 => crate::translated_format!("{minutes} мин. назад", "{minutes} min ago"),
        60..1440 => crate::translated_format!("{} ч. назад", "{} hr ago", minutes / 60),
        _ => crate::translated_format!("{} дн. назад", "{} d ago", minutes / 1440),
    }
}

mod qr;

impl Messenger {
    pub(super) fn list_devices(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        self.recovery
            .update(cx, |input, cx| input.set_value("", w, cx));
        self.panel = Panel::Devices;
        self.drawer_focus.focus(w, cx);
        self.run(
            w,
            cx,
            move || session.devices(),
            |v, rows, _, _| v.devices.rows = rows,
        );
    }

    pub(super) fn device_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.error = None;
        self.password
            .update(cx, |field, cx| field.set_value("", w, cx));
        if let Some((check, _)) = self.devices.check.take() {
            check.answer(CheckAnswer::Cancel);
        }
        self.devices.removal = Removal::Idle;
        if self.devices.selected.take().is_none() {
            self.devices.rows.clear();
            self.panel = if self.in_settings {
                Panel::Account
            } else {
                Panel::Chats
            };
        }
        cx.notify();
    }

    fn verify(&mut self, mode: CheckMode, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(session), Some(device)) = (self.session.clone(), self.devices.selected.as_ref())
        else {
            return;
        };
        let id = device.id.clone();
        self.run(
            w,
            cx,
            move || session.verify_device(id, mode),
            |v, check, w, cx| {
                v.devices.check = Some((check.clone(), CheckState::Waiting));
                cx.spawn_in(w, async move |view, cx| {
                    while let Some(state) = check.next().await {
                        let active = view.update_in(cx, |v, _, cx| {
                            let Some((current, display)) = &mut v.devices.check else {
                                return false;
                            };
                            if !Arc::ptr_eq(current, &check) {
                                return false;
                            }
                            if matches!(state, CheckState::Done)
                                && let Some(device) = &v.devices.selected
                                && let Some(row) =
                                    v.devices.rows.iter_mut().find(|row| row.id == device.id)
                            {
                                row.verified = true;
                            }
                            *display = state;
                            cx.notify();
                            true
                        });
                        if !matches!(active, Ok(true)) {
                            break;
                        }
                    }
                })
                .detach();
            },
        );
    }

    fn revoke(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(session), Some(device)) = (self.session.clone(), self.devices.selected.as_ref())
        else {
            return;
        };
        if self.busy || device.current {
            return;
        }
        let target = device.id.clone();
        let removal = self.devices.removal.clone();
        let password = self.password.read(cx).value().to_string();
        self.password
            .update(cx, |field, cx| field.set_value("", w, cx));
        self.run(
            w,
            cx,
            move || match removal {
                Removal::Idle => Err(ChatError::Revoke),
                Removal::Confirm => session.revoke_device(target),
                Removal::Password(challenge) => {
                    challenge.confirm(password)?;
                    Ok(None)
                }
            },
            |v, challenge, w, cx| {
                if let Some(challenge) = challenge {
                    v.devices.removal = Removal::Password(challenge);
                    v.password.update(cx, |field, cx| field.focus(w, cx));
                } else if let Some(device) = v.devices.selected.take() {
                    v.devices.removal = Removal::Idle;
                    v.devices.rows.retain(|d| d.id != device.id);
                }
            },
        );
    }

    pub(super) fn device_panel(&self, cx: &Context<Self>) -> impl IntoElement {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let card = div()
            .id("devices-panel")
            .flex()
            .flex_col()
            .w_full()
            .when(!self.in_settings, |d| d.px_2())
            .gap_2();
        if let Some(device) = &self.devices.selected {
            let details = card
                .child(
                    div()
                        .text_size(rems(14. / 13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::tr("Сведения об устройстве", "Device details")),
                )
                .child(device.name.clone())
                .child(format!("ID · {}", device.id))
                .child(activity(device.last_seen, now))
                .when_some(device.ip.clone(), |d, ip| d.child(format!("IP · {ip}")));
            if device.current {
                let trust = if device.verified {
                    crate::tr("Это устройство проверено", "This device is verified")
                } else {
                    crate::tr(
                        "Проверка этого устройства не подтверждена",
                        "Verification of this device is unconfirmed",
                    )
                };
                let backup = match &self.backup_status {
                    None => crate::tr("Проверяем резервную копию…", "Checking backup…"),
                    Some(Ok(true)) => crate::tr(
                        "Копия создана. Проверьте загрузку ключей в разделе «Резервная копия ключей».",
                        "Backup created. Check the upload in Key backup.",
                    ),
                    Some(Ok(false)) => crate::tr(
                        "На сервере нет резервной копии ключей.",
                        "No key backup on the server.",
                    ),
                    Some(Err(ChatError::BackupPending)) => crate::tr(
                        "Настройка копии не завершена. Введите сохранённый ключ в разделе «Резервная копия ключей».",
                        "Setup incomplete. Enter your saved key in Key backup.",
                    ),
                    Some(Err(_)) => crate::tr(
                        "Не удалось проверить копию. Проверьте соединение и откройте устройство снова.",
                        "Could not check the backup. Check your connection and reopen this device.",
                    ),
                };
                return details
                    .child(
                        div()
                            .id("current-trust")
                            .role(Role::Status)
                            .aria_label(trust)
                            .child(trust)
                            .test_support(),
                    )
                    .child(
                        div()
                            .id("current-backup")
                            .role(Role::Status)
                            .aria_label(backup)
                            .child(backup)
                            .test_support(),
                    );
            }
            if let Some((check, state)) = &self.devices.check {
                let yes = check.clone();
                let no = check.clone();
                let details = match state {
                    CheckState::Waiting => details.child(
                        crate::tr("На втором устройстве откройте «Аккаунт → Устройства» и примите запрос проверки.", "On your other device, open Account → Devices and accept the verification request."),
                    ),
                    CheckState::Qr { width, modules } => details
                        .child(crate::tr("Отсканируйте код со своего телефона. Не пересылайте его.", "Scan the code with your phone. Do not share it."))
                        .child(qr::qr_view(*width, modules.clone())),
                    CheckState::Scanned => details
                        .child(crate::tr("Вы только что отсканировали код выбранным устройством?", "Did you just scan the code using the selected device?"))
                        .child(Button::new("confirm-qr").label(crate::tr("Да, это я", "Yes, it was me")).on_click(move |_, _, _| {
                            yes.answer(CheckAnswer::Match);
                        }))
                        .child(Button::new("reject-qr").label(crate::tr("Нет, отменить", "No, cancel")).on_click(move |_, _, _| {
                            no.answer(CheckAnswer::Cancel);
                        })),
                    CheckState::Scan => details.child(crate::tr("Для сканирования используйте iPhone.", "Use an iPhone to scan.")),
                    CheckState::Compare { symbols } => details
                        .child(crate::tr("Сравните все семь эмодзи на обоих устройствах в том же порядке.", "Compare all seven emoji in order on both devices."))
                        .child(div().text_2xl().child(symbols.join(" ")))
                        .child(Button::new("match").label(crate::tr("Все совпадают", "They match")).on_click(move |_, _, _| {
                            yes.answer(CheckAnswer::Match);
                        }))
                        .child(Button::new("mismatch").label(crate::tr("Не совпадают", "They do not match")).on_click(move |_, _, _| {
                            no.answer(CheckAnswer::Mismatch);
                        })),
                    CheckState::Confirmed => details.child(crate::tr("Ждём подтверждения второго устройства…", "Waiting for the other device…")),
                    CheckState::Done => details.child(crate::tr("Устройство проверено", "Device verified")),
                    CheckState::Cancelled => details.child(crate::tr("Проверка отменена", "Verification canceled")),
                    CheckState::Failed => details.child(crate::tr("Проверка не завершена. Начните заново.", "Verification incomplete. Start again.")),
                };
                return details;
            }
            if matches!(self.devices.removal, Removal::Idle) {
                let modes = self
                    .session
                    .as_ref()
                    .map(|s| s.sync_feed().check_modes(device.id.clone()));
                let allows = |mode| modes.as_ref().is_none_or(|m| m.contains(&mode));
                return details
                    .when(device.verified, |d| {
                        d.child(crate::tr("Устройство проверено", "Device verified"))
                    })
                    .when(allows(CheckMode::Emoji), |d| {
                        d.child(
                            Button::new("verify-device")
                                .primary()
                                .label(crate::tr("Проверить по эмодзи", "Verify with emoji"))
                                .on_click(
                                    cx.listener(|v, _, w, cx| v.verify(CheckMode::Emoji, w, cx)),
                                ),
                        )
                    })
                    .when(allows(CheckMode::ShowQr), |d| {
                        d.child(
                            Button::new("show-qr")
                                .label(crate::tr("Показать QR-код", "Show QR code"))
                                .on_click(
                                    cx.listener(|v, _, w, cx| v.verify(CheckMode::ShowQr, w, cx)),
                                ),
                        )
                    })
                    .when(
                        !allows(CheckMode::Emoji) && !allows(CheckMode::ShowQr),
                        |d| {
                            d.child(crate::tr(
                                "Для сканирования QR-кода нужен iPhone.",
                                "Use an iPhone to scan the QR code.",
                            ))
                        },
                    )
                    .child(
                        Button::new("request-revoke")
                            .label(crate::tr("Завершить сессию…", "End session…"))
                            .on_click(cx.listener(|v, _, _, cx| {
                                if !v.busy {
                                    v.devices.removal = Removal::Confirm;
                                    cx.notify();
                                }
                            })),
                    );
            }
            let password = matches!(self.devices.removal, Removal::Password(_));
            return details
                .child(crate::tr(
                    "На выбранном устройстве потребуется повторный вход.",
                    "You will need to sign in again on the selected device.",
                ))
                .child(crate::tr(
                    "Убедитесь, что у вас останется доступ к ключам.",
                    "Make sure you will still have access to your keys.",
                ))
                .when(password, |d| {
                    d.child(
                        Input::new(&self.password)
                            .aria_label(crate::tr("Пароль Matrix", "Matrix password")),
                    )
                })
                .child(
                    Button::new("revoke")
                        .label(if password {
                            crate::tr("Подтвердить паролем", "Confirm with password")
                        } else {
                            crate::tr("Подтвердить выход", "Confirm sign-out")
                        })
                        .on_click(cx.listener(|v, _, w, cx| v.revoke(w, cx))),
                );
        }
        card.children(self.devices.rows.iter().enumerate().map(|(i, device)| {
            let item = device.clone();
            div()
                .id(("device", i))
                .flex_shrink_0()
                .px_3()
                .py_2()
                .rounded_lg()
                .bg(tone(0xf4f8fc))
                .hover(|d| d.bg(tone(0xe6f2ff)))
                .role(Role::Button)
                .aria_label(device.name.clone())
                .tab_index(0)
                .focus_visible(|d| d.bg(tone(0xe6f2ff)))
                .cursor_pointer()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(device.name.clone()),
                )
                .child(
                    div()
                        .text_size(rems(12. / 13.))
                        .text_color(tone(0x567085))
                        .truncate()
                        .child(device.id.clone()),
                )
                .when(device.verified && !device.current, |d| {
                    d.child(crate::tr("Проверено", "Verified"))
                })
                .child(
                    div()
                        .text_size(rems(12. / 13.))
                        .text_color(tone(0x567085))
                        .child(if device.current {
                            crate::tr("Это устройство", "This device").into()
                        } else {
                            activity(device.last_seen, now)
                        }),
                )
                .on_click(cx.listener(move |v, _, w, cx| {
                    if !v.busy {
                        if item.current {
                            v.check_backup_status(w, cx);
                        }
                        v.devices.selected = Some(item.clone());
                        v.error = None;
                        cx.notify();
                    }
                }))
        }))
        .when(
            self.devices.rows.len() == 1 && self.devices.rows[0].current,
            |d| d.child(crate::tr("Других сессий нет", "No other sessions")),
        )
        .child(
            div().flex().justify_end().child(
                Button::new("refresh-devices")
                    .compact()
                    .label(crate::tr("Обновить", "Refresh"))
                    .on_click(cx.listener(|v, _, w, cx| v.list_devices(w, cx))),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::activity;

    #[test]
    fn activity_handles_clock_skew_and_missing_times() {
        let now = 86_400_000;
        assert_eq!(activity(None, now), "Активность неизвестна");
        assert_eq!(activity(Some(now + 1), now), "Только что");
        assert_eq!(activity(Some(now - 60_000), now), "1 мин. назад");
        assert_eq!(activity(Some(now - 3_600_000), now), "1 ч. назад");
        assert_eq!(activity(Some(0), now), "1 дн. назад");
    }

    #[cfg(feature = "desktop-tests")]
    #[test]
    fn current_device_has_no_revoke_action_and_other_devices_require_confirmation() {
        use super::{DeviceInfo, Messenger, Panel};
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|window, cx| {
            let mut view = Messenger::new(window, cx);
            view.panel = Panel::Devices;
            view.devices.selected = Some(DeviceInfo {
                id: "LOCAL".into(),
                name: "Mac".into(),
                current: true,
                verified: false,
                last_seen: None,
                ip: None,
            });
            view
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("device-back").is_some());
            assert!(window.try_find("current-trust").is_some());
            assert!(window.try_find("current-backup").is_some());
            assert!(window.try_find("verify-device").is_none());
            assert!(window.try_find("show-qr").is_none());
            assert!(window.try_find("request-revoke").is_none());
            assert!(window.try_find("revoke").is_none());
            view.update(cx, |v, cx| {
                let d = v.devices.selected.as_mut().unwrap();
                d.current = false;
                d.id = "OTHER".into();
                cx.notify();
            });
            window.render_frame(cx);
            assert!(window.try_find("revoke").is_none());
            assert!(window.try_find("current-trust").is_none());
            assert!(window.try_find("current-backup").is_none());
            assert!(window.try_find("verify-device").is_some());
            assert!(window.try_find("show-qr").is_some());
            window.click("request-revoke", cx);
            assert!(window.try_find("verify-device").is_none());
            assert!(window.try_find("show-qr").is_none());
            assert!(window.try_find("revoke").is_some());
            window.click("device-back", cx);
            assert!(window.try_find("revoke").is_none());
            assert!(view.read(cx).devices.selected.is_none());
            view.update(cx, |v, cx| {
                v.connection = Some(crate::Connection::Expired);
                cx.notify();
            });
            window.render_frame(cx);
            assert!(window.try_find("device-back").is_none());
            window.click("local-data", cx);
            window.click("forget", cx);
            assert!(window.try_find("confirm").is_some());
            window.click("cancel", cx);
            assert!(window.try_find("reauthenticate").is_some());
        });
    }
}
