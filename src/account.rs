//! Account, recovery and destructive action confirmation panels.
use super::*;

mod login;

#[cfg(target_os = "macos")]
fn write_secret(board: &objc2_app_kit::NSPasteboard, secret: &str) -> bool {
    use objc2_app_kit::NSPasteboardContentsOptions;
    use objc2_foundation::{NSData, NSString};
    board.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
    let empty = NSData::new();
    for marker in [
        "org.nspasteboard.ConcealedType",
        "org.nspasteboard.TransientType",
    ] {
        if !board.setData_forType(Some(&empty), &NSString::from_str(marker)) {
            return false;
        }
    }
    board.setString_forType(
        &NSString::from_str(secret),
        &NSString::from_str("public.utf8-plain-text"),
    )
}

#[cfg(target_os = "macos")]
fn copy_concealed_secret(secret: &str) -> bool {
    write_secret(&objc2_app_kit::NSPasteboard::generalPasteboard(), secret)
}

#[cfg(target_os = "windows")]
fn copy_concealed_secret(secret: &str) -> bool {
    use windows::ApplicationModel::DataTransfer::{
        Clipboard, ClipboardContentOptions, DataPackage,
    };
    fn copy(secret: &str) -> windows::core::Result<bool> {
        let options = ClipboardContentOptions::new()?;
        options.SetIsAllowedInHistory(false)?;
        options.SetIsRoamable(false)?;
        let content = DataPackage::new()?;
        content.SetText(&windows::core::HSTRING::from(secret))?;
        Clipboard::SetContentWithOptions(&content, &options)
    }
    copy(secret).unwrap_or(false)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn copy_concealed_secret(_: &str) -> bool {
    false
}

pub(super) struct BrowserAttempt {
    handle: matrix_sdk::utils::local_server::LocalServerShutdownHandle,
    url: String,
    deadline: std::time::SystemTime,
}

impl BrowserAttempt {
    fn remaining(&self) -> u64 {
        self.deadline
            .duration_since(std::time::SystemTime::now())
            .unwrap_or_default()
            .as_secs()
            .min(300)
    }
}

impl Messenger {
    pub(super) fn login_ready(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.account.update(cx, |field, cx| field.focus(w, cx));
        let task = cx.background_spawn(async { element_native::saved_accounts() });
        cx.spawn_in(w, async move |this, cx| {
            let list = task.await;
            let _ = this.update_in(cx, |v, _, cx| {
                if v.session.is_none() && v.restored && v.connection.is_none() {
                    match list {
                        Ok(list) => v.accounts = Some(list),
                        Err(err) if !v.busy && v.error.is_none() => v.error = Some(err),
                        _ => {}
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn select_saved(&mut self, slot: String, w: &mut Window, cx: &mut Context<Self>) {
        self.run(
            w,
            cx,
            move || element_native::select_account(slot),
            |v, _, w, cx| {
                v.parked_slot = None;
                v.accounts = None;
                v.show_accounts = false;
                v.restored = false;
                v.resume(w, cx)
            },
        );
    }

    pub(super) fn cancel_relogin(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(slot) = self.parked_slot.clone() {
            self.select_saved(slot, w, cx);
        }
    }

    fn expired_action(&mut self, forget: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.connection != Some(Connection::Expired) || (forget && self.panel != Panel::Forget) {
            return;
        }
        let live = self.session.clone();
        let locked = self.locked.clone();
        self.run(
            w,
            cx,
            move || match (live, locked) {
                (Some(client), _) => client.handle_expired(forget),
                (_, Some(device)) => device.handle_expired(forget),
                _ => Err(ChatError::Storage),
            },
            move |v, account, w, cx| {
                v.clear_account(w, cx);
                if !forget {
                    v.parked_slot = Some(account.slot);
                    v.account
                        .update(cx, |f, cx| f.set_value(account.label, w, cx));
                }
                v.login_ready(w, cx);
            },
        );
    }

    fn device_identity(&self) -> String {
        self.session
            .as_ref()
            .map(|s| s.device_label())
            .or_else(|| self.locked.as_ref().map(|d| d.label.clone()))
            .unwrap_or_else(|| {
                tr(
                    "Локальная сессия на этом компьютере",
                    "Local session on this computer",
                )
                .into()
            })
    }

    pub(super) fn expired_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let reason = tr(
            "Сервер отозвал доступ. Переписка на этом компьютере заблокирована.",
            "The server revoked access. Chats are locked on this computer.",
        );
        let local_help = tr(
            "Повторный вход сохранит старый профиль отдельно. Удаление затронет только его данные на этом компьютере.",
            "Signing in again keeps the old profile separate. Removing it affects only its data on this computer.",
        );
        div()
            .id("locked-profile")
            .max_h(relative(0.9))
            .overflow_y_scroll()
            .w(px(380.))
            .rounded_2xl()
            .bg(tone(0xffffff))
            .p_8()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                svg()
                    .data(include_bytes!("icons/lock-keyhole.svg"))
                    .size(px(34.))
                    .text_color(tone(0x2484e8)),
            )
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("Сессия завершена", "Session ended")),
            )
            .child(reason)
            .child(
                div()
                    .rounded_lg()
                    .bg(tone(0xeff4f9))
                    .p_3()
                    .child(self.device_identity()),
            )
            .child(
                Button::new("reauthenticate")
                    .primary()
                    .label(tr("Войти снова", "Sign in again"))
                    .on_click(cx.listener(|v, _, w, cx| v.expired_action(false, w, cx))),
            )
            .child(
                Button::new("local-data")
                    .ghost()
                    .label(tr("Локальные данные", "Local data"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.local_data = !v.local_data;
                        cx.notify();
                    })),
            )
            .when(self.local_data, |d| {
                d.child(local_help).child(
                    Button::new("forget")
                        .label(tr("Удалить локальный профиль…", "Remove local profile…"))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.panel = Panel::Forget;
                            cx.notify();
                        })),
                )
            })
    }

    pub(super) fn check_server(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let account = self.account.read(cx).value().to_string();
        let server = if self.manual_server {
            self.server.read(cx).value().to_string()
        } else {
            String::new()
        };
        self.run(
            w,
            cx,
            move || discover_login(account, server),
            |v, target, w, cx| {
                if target.password_available() {
                    v.password.update(cx, |f, cx| f.focus(w, cx));
                }
                v.target = Some(target);
            },
        );
    }

    pub(super) fn sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(target) = self.target.clone() else {
            return;
        };
        let password = self.password.read(cx).value().to_string();
        let token = self
            .registration
            .as_ref()
            .map(|field| field.read(cx).value().to_string());
        self.password
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.run(
            window,
            cx,
            move || match token {
                Some(token) => target.register(password, token),
                None => target.sign_in(password),
            },
            Self::signed_in,
        );
    }

    fn signed_in(&mut self, session: Arc<Session>, w: &mut Window, cx: &mut Context<Self>) {
        self.target = None;
        self.registration = None;
        self.parked_slot = None;
        self.accounts = None;
        self.manual_server = false;
        self.show_accounts = false;
        for input in [&self.account, &self.server] {
            input.update(cx, |field, cx| field.set_value("", w, cx));
        }
        self.session = Some(session);
        self.listen(w, cx);
    }

    pub(super) fn cancel_sso(&mut self, cx: &mut Context<Self>) {
        if let Some(attempt) = self.sso.take() {
            attempt.handle.shutdown();
            cx.notify();
        }
    }

    fn browser_login(&mut self, oidc: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.target.clone() else {
            return;
        };
        self.timed_out = None;
        self.password
            .update(cx, |field, cx| field.set_value("", w, cx));
        self.run(
            w,
            cx,
            move || {
                if oidc {
                    element_native::DesktopSso::oidc(target)
                } else {
                    element_native::DesktopSso::start(target)
                }
            },
            move |v, flow, w, cx| {
                let deadline = flow.deadline();
                v.sso = Some(BrowserAttempt {
                    handle: flow.cancel_handle(),
                    url: flow.browser_url().to_owned(),
                    deadline,
                });
                cx.spawn_in(w, async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(1))
                            .await;
                        if !matches!(
                            this.update_in(cx, |v, _, cx| {
                                if !v.sso.as_ref().is_some_and(|b| b.deadline == deadline) {
                                    return false;
                                }
                                cx.notify();
                                if std::time::SystemTime::now() >= deadline {
                                    v.cancel_sso(cx);
                                    v.timed_out = Some(oidc);
                                    return false;
                                }
                                true
                            }),
                            Ok(true)
                        ) {
                            break;
                        }
                    }
                })
                .detach();
                cx.open_url(flow.browser_url());
                v.run(
                    w,
                    cx,
                    move || Ok(flow.wait()),
                    move |v, result, w, cx| {
                        // A cancelled attempt must not exchange a callback already in flight.
                        if v.sso.take().is_none() {
                            return;
                        }
                        if std::time::SystemTime::now() >= deadline {
                            v.timed_out = Some(oidc);
                            return;
                        }
                        match result {
                            Ok(exchange) => v.run(w, cx, exchange, Self::signed_in),
                            Err(err) => v.error = Some(err),
                        }
                    },
                );
            },
        );
    }

    pub(super) fn check_backup_status(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.backup_status = None;
        if let Some(session) = self.session.clone() {
            self.run(
                w,
                cx,
                move || Ok(session.backup_exists()),
                |v, result, _, _| {
                    v.backup_status = Some(result);
                },
            );
        }
    }

    fn prepare_backup(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        self.backup_note = None;
        self.recovery
            .update(cx, |field, cx| field.set_value("", w, cx));
        self.run(
            w,
            cx,
            move || session.prepare_backup(),
            |v, draft, _, _| {
                if v.connection != Some(Connection::Expired) {
                    v.backup_draft = Some(draft);
                }
            },
        );
    }

    fn upload_backup(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        self.backup_note = None;
        self.show_recovery = false;
        self.recovery
            .update(cx, |field, cx| field.set_value("", w, cx));
        let draft = self.backup_draft.clone();
        let draft_created = draft.is_some();
        self.run(
            w,
            cx,
            move || {
                if let Some(draft) = draft {
                    draft.enable()?;
                }
                Ok(session.wait_for_backup())
            },
            move |v, result, _, _| {
                v.backup_draft = None;
                if result.is_ok() || draft_created {
                    v.backup_status = Some(Ok(true));
                }
                match result {
                    Ok(()) => {
                        v.backup_note = Some(crate::tr(
                            "Загрузка доступных ключей завершена.",
                            "All available keys uploaded.",
                        ))
                    }
                    Err(error) => {
                        v.backup_note = Some(tr(
                            "Загрузку ключей подтвердить не удалось.",
                            "Key upload could not be confirmed.",
                        ));
                        v.error = Some(error);
                    }
                }
            },
        );
    }

    pub(super) fn account_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.backup_draft = None;
        self.show_recovery = false;
        self.local_data = false;
        self.backup_note = None;
        self.recovery
            .update(cx, |field, cx| field.set_value("", w, cx));
        self.panel = if matches!(self.panel, Panel::Backup | Panel::Logout) {
            Panel::Account
        } else {
            Panel::Chats
        };
        self.error = None;
        cx.notify();
    }

    pub(super) fn checking_server_form(&self) -> bool {
        self.restored
            && self.session.is_none()
            && self.panel == Panel::Chats
            && self.target.is_none()
            && !self.busy
            && self.sso.is_none()
            && self.connection != Some(Connection::Expired)
    }

    pub(super) fn account_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let card = div()
            .id("account-panel")
            .flex()
            .flex_col()
            .map(|d| {
                if self.panel == Panel::Backup {
                    d.w_full().when(!self.in_settings, |d| d.px_2())
                } else {
                    d.max_h(relative(0.9))
                        .overflow_y_scroll()
                        .w(px(380.))
                        .rounded_2xl()
                        .bg(tone(0xffffff))
                        .p_8()
                }
            })
            .gap_4();
        let back = Button::new("cancel")
            .label(if self.panel == Panel::Recover {
                crate::tr("Позже", "Later")
            } else {
                crate::tr("Назад", "Back")
            })
            .on_click(cx.listener(|v, _, w, cx| {
                v.account_back(w, cx);
            }));
        if self.panel == Panel::Forget || self.panel == Panel::Logout {
            let local = self.panel == Panel::Forget;
            let expired = self.connection == Some(Connection::Expired);
            let warning = tr(
                "Локальные ключи будут удалены. Для чтения старых сообщений могут понадобиться ключ восстановления или другое устройство.",
                "Local keys will be removed. You may need a recovery key or another device to read older messages.",
            );
            return card
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if local {
                            tr("Удалить локальный профиль?", "Remove local profile?")
                        } else {
                            tr("Выйти на этом компьютере?", "Sign out on this computer?")
                        }),
                )
                .child(
                    div()
                        .p_3()
                        .bg(tone(0xeff4f9))
                        .rounded_lg()
                        .child(self.device_identity()),
                )
                .child(warning)
                .when(local && !expired, |d| {
                    d.child(tr(
                        "Активная сессия на сервере сохранится.",
                        "Your server session will remain active.",
                    ))
                })
                .when(!local, |d| {
                    d.child(tr(
                        "Остальные устройства останутся в аккаунте.",
                        "Other devices will stay signed in.",
                    ))
                    .child(
                        Button::new("review-backup")
                            .label(tr("Проверить копию ключей", "Check key backup"))
                            .on_click(cx.listener(|v, _, w, cx| {
                                if !v.busy {
                                    v.panel = Panel::Backup;
                                    v.check_backup_status(w, cx);
                                    v.drawer_focus.focus(w, cx);
                                }
                            })),
                    )
                })
                .child(
                    Button::new("cancel")
                        .label(tr("Отмена", "Cancel"))
                        .on_click(cx.listener(|v, _, w, cx| v.account_back(w, cx))),
                )
                .child(
                    Button::new("confirm")
                        .danger()
                        .label(if local {
                            tr("Удалить с этого компьютера", "Remove from this computer")
                        } else {
                            tr("Выйти на этом компьютере", "Sign out on this computer")
                        })
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if expired {
                                v.expired_action(true, w, cx)
                            } else {
                                v.sign_out(false, w, cx)
                            }
                        })),
                );
        }
        if self.panel == Panel::Recover {
            let key_help = tr(
                "Используйте ключ, который вы сохранили при настройке резервной копии Matrix. Пароль аккаунта не подойдёт.",
                "Use the recovery key saved when setting up Matrix key backup. Your account password will not work.",
            );
            let trust_help = tr(
                "Подтверждение устройства не гарантирует расшифровку всей истории.",
                "Device verification alone does not guarantee access to all history.",
            );
            let later_help = tr(
                "Если выбрать «Позже», часть истории останется зашифрованной. Вернуться можно через настройки → Резервная копия ключей.",
                "If you choose Later, some history may stay encrypted. Return via Settings → Key backup.",
            );
            let card = card
                .shadow_lg()
                .child(
                    svg()
                        .data(include_bytes!("icons/key-round.svg"))
                        .size(px(36.))
                        .text_color(tone(0x2484e8)),
                )
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::tr("Восстановить историю", "Restore history")),
                )
                .child(div().text_color(tone(0x536980)).child(key_help));
            if self.busy {
                return card.child(crate::tr("Восстанавливаем ключи…", "Restoring keys…"));
            }
            return card
                .child(
                    Input::new(&self.recovery)
                        .aria_label(crate::tr("Ключ восстановления", "Recovery key")),
                )
                .child(
                    Button::new("recover")
                        .primary()
                        .label(crate::tr("Восстановить", "Restore"))
                        .on_click(cx.listener(|v, _, w, cx| v.recover(w, cx))),
                )
                .when(self.trusted_device, |d| {
                    d.child(
                        Button::new("verify-device")
                            .label(tr(
                                "Подтвердить с другого устройства",
                                "Verify with another device",
                            ))
                            .on_click(cx.listener(|v, _, w, cx| v.list_devices(w, cx))),
                    )
                    .child(div().text_sm().child(trust_help))
                })
                .child(div().text_sm().text_color(tone(0x536980)).child(later_help))
                .child(back);
        }
        if self.panel == Panel::Backup {
            if self.busy {
                return card.child(crate::tr(
                    "Обмен с сервером Matrix…",
                    "Contacting the Matrix server…",
                ));
            }
            if let Some(draft) = &self.backup_draft {
                return card
                    .child(
                        div()
                            .text_size(rems(14. / 13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::tr("Сохраните ключ", "Save your key")),
                    )
                    .child(crate::tr(
                        "Запишите ключ целиком и храните отдельно от устройства.",
                        "Write down the entire key and keep it separate from this device.",
                    ))
                    .child(crate::tr(
                        "Не отправляйте его в чат.",
                        "Do not send it in a chat.",
                    ))
                    .child(
                        div()
                            .bg(tone(0xeaf4ff))
                            .rounded_lg()
                            .p_3()
                            .child(draft.key()),
                    )
                    .child(
                        Button::new("copy-recovery-key")
                            .compact()
                            .self_start()
                            .label(crate::tr("Скопировать ключ на 60 с", "Copy key for 60s"))
                            .on_click(cx.listener(|v, _, _, cx| {
                                let Some(draft) = &v.backup_draft else {
                                    return;
                                };
                                let key = draft.key();
                                if !copy_concealed_secret(&key) {
                                    v.error = Some(ChatError::Clipboard);
                                    cx.notify();
                                    return;
                                }
                                cx.spawn(async move |_, cx| {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_secs(60))
                                        .await;
                                    cx.update(|cx| {
                                        if cx
                                            .read_from_clipboard()
                                            .and_then(|item| item.text())
                                            .as_deref()
                                            == Some(key.as_str())
                                        {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                String::new(),
                                            ));
                                        }
                                    });
                                })
                                .detach();
                            })),
                    )
                    .child(
                        Button::new("enable-backup")
                            .compact()
                            .self_start()
                            .primary()
                            .label(if self.error.is_some() {
                                crate::tr("Повторить настройку", "Retry setup")
                            } else {
                                crate::tr(
                                    "Ключ сохранён. Создать копию",
                                    "Key saved. Create backup",
                                )
                            })
                            .on_click(cx.listener(|v, _, w, cx| v.upload_backup(w, cx))),
                    );
            }
            let status = match &self.backup_status {
                Some(Ok(true)) => tr(
                    "На сервере есть копия ключей",
                    "Key backup found on the server",
                ),
                Some(Ok(false)) => tr("На сервере пока нет копии", "No backup on the server yet"),
                Some(Err(ChatError::BackupPending)) => {
                    tr("Настройка копии не завершена", "Backup setup is incomplete")
                }
                Some(Err(_)) => tr(
                    "Не удалось проверить копию. Проверьте соединение.",
                    "Could not check the backup. Check your connection.",
                ),
                None => tr("Статус копии неизвестен", "Backup status unknown"),
            };
            let retry = matches!(self.backup_status,Some(Err(ref err)) if !matches!(err,ChatError::BackupPending));
            let upload_help = tr(
                "Проверяются только доступные на этом устройстве ключи. Для части истории их может не хватить.",
                "Only keys available on this device are checked. Some history may still be missing.",
            );
            let resume_help = tr(
                "Введите сохранённый ключ для восстановления или продолжения настройки.",
                "Enter your saved key to recover or resume setup.",
            );
            return card
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_3()
                        .rounded_lg()
                        .bg(tone(0xeff4f9))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(status))
                        .when(matches!(self.backup_status, None | Some(Ok(false))), |d| {
                            d.child(
                                Button::new("prepare-backup")
                                    .compact()
                                    .self_start()
                                    .label(tr("Создать резервную копию…", "Create backup…"))
                                    .on_click(cx.listener(|v, _, w, cx| v.prepare_backup(w, cx))),
                            )
                        })
                        .children(self.backup_note)
                        .when(retry, |d| {
                            d.child(
                                Button::new("retry-status")
                                    .compact()
                                    .self_start()
                                    .label(tr("Повторить проверку", "Retry check"))
                                    .on_click(
                                        cx.listener(|v, _, w, cx| v.check_backup_status(w, cx)),
                                    ),
                            )
                        })
                        .when(
                            !retry && matches!(self.backup_status, None | Some(Ok(true))),
                            |d| {
                                d.child(
                                    Button::new("check-backup")
                                        .compact()
                                        .self_start()
                                        .label(if self.backup_note.is_some() {
                                            tr("Проверить ещё раз", "Check again")
                                        } else {
                                            tr("Проверить загрузку ключей", "Check key upload")
                                        })
                                        .on_click(
                                            cx.listener(|v, _, w, cx| v.upload_backup(w, cx)),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(rems(12. / 13.))
                                        .text_color(tone(0x567085))
                                        .child(upload_help),
                                )
                            },
                        ),
                )
                .child(
                    Button::new("show-recovery")
                        .compact()
                        .self_start()
                        .label(if self.show_recovery {
                            tr("Скрыть ввод ключа", "Hide recovery field")
                        } else {
                            tr("Восстановить по ключу…", "Restore with a key…")
                        })
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.show_recovery = !v.show_recovery;
                            v.recovery.update(cx, |field, cx| {
                                if v.show_recovery {
                                    field.focus(w, cx)
                                } else {
                                    field.set_value("", w, cx)
                                }
                            });
                            cx.notify();
                        })),
                )
                .when(self.show_recovery, |d| {
                    d.child(resume_help)
                        .child(
                            Input::new(&self.recovery)
                                .aria_label(tr("Ключ восстановления", "Recovery key")),
                        )
                        .child(
                            Button::new("recover")
                                .primary()
                                .label(tr("Восстановить или продолжить", "Recover or resume"))
                                .on_click(cx.listener(|v, _, w, cx| v.recover(w, cx))),
                        )
                });
        }
        if !self.restored {
            return card
                .max_w_full()
                .when(self.busy, |d| d.bg(rgba(0)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .rounded(px(24.))
                                .shadow_lg()
                                .child(img(app_icon()).size(px(104.)).rounded(px(24.))),
                        )
                        .child(
                            div()
                                .text_size(px(30.))
                                .font_weight(FontWeight::BOLD)
                                .child("Federra"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_color(tone(0x536980))
                                .when(self.busy, |d| {
                                    d.child(
                                        component::spinner::Spinner::new()
                                            .icon(component::Icon::default().data(
                                                include_bytes!("icons/refresh-cw.svg").as_slice(),
                                            ))
                                            .color(tone(0x146fc8).into()),
                                    )
                                })
                                .child(if self.busy {
                                    tr("Восстанавливаем сессию…", "Restoring session…")
                                } else {
                                    tr("Не удалось восстановить сессию", "Couldn’t restore session")
                                }),
                        ),
                )
                .children(self.error_banner().map(|d| d.rounded_lg().text_sm()))
                .when(!self.busy, |d| {
                    d.child(
                        Button::new("resume")
                            .primary()
                            .label(crate::tr("Повторить", "Retry"))
                            .on_click(cx.listener(|v, _, w, cx| v.resume(w, cx))),
                    )
                    .child(
                        Button::new("forget")
                            .label(crate::tr(
                                "Забыть локальную сессию…",
                                "Forget local session…",
                            ))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.panel = Panel::Forget;
                                cx.notify()
                            })),
                    )
                });
        }
        let card = card.when_some(self.privacy.danger.notice(), |d, notice| {
            d.child(div().text_sm().text_color(tone(0xa93324)).child(notice))
        });
        let card = card.child(div().text_2xl().child(if self.registration.is_some() {
            crate::tr("Создание аккаунта", "Create account")
        } else {
            crate::tr("Вход в Matrix", "Sign in to Matrix")
        }));
        if let Some(attempt) = &self.sso {
            let left = attempt.remaining();
            return card
                .when_some(self.target.as_ref(), |d, t| d.child(t.server()))
                .child(tr(
                    "Завершите вход в браузере и вернитесь в Federra.",
                    "Finish signing in in your browser and return to Federra.",
                ))
                .child(div().text_xl().child(format!(
                    "{} {}:{:02}",
                    tr("Осталось", "Time left"),
                    left / 60,
                    left % 60
                )))
                .child(
                    Button::new("reopen-browser")
                        .primary()
                        .label(tr("Вернуться в браузер", "Return to browser"))
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(b) = &v.sso
                                && b.remaining() > 0
                            {
                                cx.open_url(&b.url);
                            }
                        })),
                )
                .child(
                    Button::new("cancel-sso")
                        .label(tr("Отменить", "Cancel"))
                        .on_click(cx.listener(|v, _, _, cx| v.cancel_sso(cx))),
                );
        }
        if let Some(oidc) = self.timed_out
            && !self.busy
        {
            return card
                .child(tr(
                    "Время для входа истекло. Прежняя ссылка больше не действует.",
                    "Sign-in timed out. The previous link has expired.",
                ))
                .child(
                    Button::new("retry-sso")
                        .primary()
                        .label(tr("Начать заново", "Start again"))
                        .on_click(cx.listener(move |v, _, w, cx| v.browser_login(oidc, w, cx))),
                )
                .child(
                    Button::new("cancel")
                        .label(tr("Назад", "Back"))
                        .on_click(cx.listener(|v, _, w, cx| v.login_back(w, cx))),
                );
        }
        if self.busy {
            return card.child(if self.registration.is_some() {
                crate::tr("Создаём аккаунт…", "Creating account…")
            } else if self.target.is_some() {
                crate::tr("Входим…", "Signing in…")
            } else {
                crate::tr("Проверяем сервер…", "Checking server…")
            });
        }
        let Some(target) = &self.target else {
            return card
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().font_weight(FontWeight::MEDIUM).child("Matrix ID"))
                        .child(Input::new(&self.account).aria_label("Matrix ID")),
                )
                .when(!self.manual_server, |d| {
                    d.child(div().text_sm().text_color(tone(0x536980)).child(tr(
                        "Сервер определится по части после двоеточия.",
                        "The part after the colon identifies your server.",
                    )))
                })
                .child(
                    Button::new("manual-server")
                        .ghost()
                        .label(if self.manual_server {
                            tr(
                                "Определить сервер по Matrix ID",
                                "Detect server from Matrix ID",
                            )
                        } else {
                            tr("Указать сервер вручную", "Enter server manually")
                        })
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.manual_server = !v.manual_server;
                            if v.manual_server {
                                &v.server
                            } else {
                                &v.account
                            }
                            .update(cx, |field, cx| field.focus(w, cx));
                            cx.notify();
                        })),
                )
                .when(self.manual_server, |d| {
                    d.child(tr("Сервер Matrix", "Matrix server")).child(
                        Input::new(&self.server).aria_label(tr("Сервер Matrix", "Matrix server")),
                    )
                })
                .children(self.error_banner().map(|d| d.rounded_lg().text_sm()))
                .child(
                    Button::new("check-server")
                        .primary()
                        .label(if self.error.is_some() {
                            tr("Повторить", "Retry")
                        } else {
                            tr("Продолжить", "Continue")
                        })
                        .on_click(cx.listener(|v, _, w, cx| v.check_server(w, cx))),
                )
                .when(self.parked_slot.is_some(), |d| {
                    d.child(tr(
                        "Прежний профиль сохранён на этом компьютере.",
                        "The previous profile is saved on this computer.",
                    ))
                    .child(
                        Button::new("cancel-relogin")
                            .label(tr("Отменить повторный вход", "Cancel sign-in"))
                            .on_click(cx.listener(|v, _, w, cx| v.cancel_relogin(w, cx))),
                    )
                })
                .when_some(
                    self.accounts.as_ref().filter(|a| !a.is_empty()),
                    |d, list| {
                        d.child(
                            Button::new("saved")
                                .ghost()
                                .label(tr("Сохранённые аккаунты", "Saved accounts"))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.show_accounts = !v.show_accounts;
                                    cx.notify();
                                })),
                        )
                        .when(self.show_accounts, |d| {
                            d.children(list.iter().enumerate().map(|(i, a)| {
                                let slot = a.slot.clone();
                                Button::new(("slot", i)).label(a.label.clone()).on_click(
                                    cx.listener(move |v, _, w, cx| {
                                        v.select_saved(slot.clone(), w, cx)
                                    }),
                                )
                            }))
                        })
                    },
                );
        };
        self.login_form(card, target, cx)
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Connection, Messenger, Panel};
    use gpui_kit::{TestAppContext, test::TestWindowExt};

    #[cfg(target_os = "macos")]
    #[test]
    fn recovery_pasteboard_marks_text_transient_and_concealed() {
        use objc2_foundation::NSString;
        let board = objc2_app_kit::NSPasteboard::pasteboardWithUniqueName();
        assert!(super::write_secret(&board, "fixture"));
        for marker in [
            "org.nspasteboard.ConcealedType",
            "org.nspasteboard.TransientType",
        ] {
            assert!(board.dataForType(&NSString::from_str(marker)).is_some());
        }
        assert_eq!(
            board
                .stringForType(&NSString::from_str("public.utf8-plain-text"))
                .unwrap()
                .to_string(),
            "fixture"
        );
        board.clearContents();
    }

    #[test]
    fn login_requires_server_check_before_password_entry() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|window, cx| {
            let mut view = Messenger::new(window, cx);
            view.restored = true;
            view
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("check-server").is_some());
            assert!(window.try_find("login").is_none());
            assert!(window.try_find("saved").is_none());
            view.update(cx, |v, cx| {
                v.account
                    .update(cx, |f, cx| f.set_value("@alice:example.org", window, cx));
                v.accounts = Some(vec![element_native::LocalAccount {
                    slot: "fixture".into(),
                    label: "Example".into(),
                }]);
                cx.notify();
            });
            window.click("manual-server", cx);
            window.render_frame(cx);
            assert!(window.try_find("saved").is_some());
            assert_eq!(
                view.read(cx).account.read(cx).value().as_ref(),
                "@alice:example.org"
            );
            assert!(window.try_find("check-server").is_some());
        });
    }

    #[test]
    fn expired_device_requires_explicit_local_confirmation() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut view = Messenger::new(w, cx);
            view.connection = Some(Connection::Expired);
            view
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("reauthenticate").is_some());
            assert!(w.try_find("confirm").is_none());
            w.click("local-data", cx);
            w.render_frame(cx);
            w.click("forget", cx);
            w.render_frame(cx);
            assert!(w.try_find("confirm").is_some());
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(view.read(cx).connection == Some(Connection::Expired));
            assert!(w.try_find("reauthenticate").is_some());
        });
    }

    #[test]
    fn cancelling_browser_login_shuts_down_the_listener() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (_, listener) = runtime
            .block_on(matrix_sdk::utils::local_server::LocalServerBuilder::new().spawn())
            .unwrap();
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|window, cx| {
            let mut view = Messenger::new(window, cx);
            view.restored = true;
            view.busy = true;
            view.sso = Some(super::BrowserAttempt {
                handle: listener.shutdown_handle(),
                url: "https://example.org/".into(),
                deadline: std::time::SystemTime::now() + std::time::Duration::from_secs(60),
            });
            view
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.click("reopen-browser", cx);
            assert!(view.read(cx).sso.is_some());
            window.click("cancel-sso", cx);
            assert!(view.read(cx).sso.is_none());
        });
        runtime.block_on(async {
            let result =
                tokio::time::timeout(std::time::Duration::from_secs(2), async { listener.await })
                    .await
                    .unwrap();
            assert!(result.is_none());
        });
    }

    #[test]
    fn expired_attempt_offers_retry_without_reopening_the_old_link() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            let mut view = Messenger::new(w, cx);
            view.restored = true;
            view.timed_out = Some(true);
            view
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("retry-sso").is_some());
            assert!(w.try_find("reopen-browser").is_none());
            w.click("cancel", cx);
            w.render_frame(cx);
            assert!(w.try_find("check-server").is_some());
        });
    }

    #[test]
    fn recovery_prompt_only_restores_and_skip_clears_the_key() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|window, cx| {
            let mut view = Messenger::new(window, cx);
            view.panel = Panel::Chats;
            view.connection = Some(Connection::Expired);
            view.offer_recovery(window, cx);
            assert!(view.panel == Panel::Chats && !view.recovery_deferred);
            view.connection = Some(Connection::Online);
            view.busy = true;
            view.offer_recovery(window, cx);
            assert!(view.panel == Panel::Chats && view.recovery_deferred);
            view.busy = false;
            view.offer_recovery(window, cx);
            assert!(view.panel == Panel::Recover && !view.recovery_deferred);
            view.recovery
                .update(cx, |field, cx| field.set_value("fixture", window, cx));
            view
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("recover").is_some());
            assert!(window.try_find("prepare-backup").is_none());
            window.click("cancel", cx);
            assert!(view.read(cx).panel == Panel::Chats);
            assert!(view.read(cx).recovery.read(cx).value().is_empty());
        });
    }

    #[test]
    fn backup_setup_requires_a_prepared_key_and_closing_clears_input() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|window, cx| {
            let mut view = Messenger::new(window, cx);
            view.panel = Panel::Backup;
            view.recovery
                .update(cx, |field, cx| field.set_value("fixture", window, cx));
            view
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("recover").is_none());
            assert!(window.try_find("prepare-backup").is_some());
            assert!(window.try_find("enable-backup").is_none());
            assert!(window.try_find("check-backup").is_some());
            view.update(cx, |v, cx| {
                v.backup_status = Some(Ok(true));
                cx.notify();
            });
            window.render_frame(cx);
            assert!(window.try_find("prepare-backup").is_none());
            assert!(window.try_find("check-backup").is_some());
            window.click("show-recovery", cx);
            window.render_frame(cx);
            assert!(window.try_find("recover").is_some());
            window.click("cancel", cx);
            assert!(view.read(cx).panel == Panel::Account);
            assert!(view.read(cx).recovery.read(cx).value().is_empty());
            window.click("backup", cx);
            view.update(cx, |v, cx| {
                v.recovery
                    .update(cx, |f, cx| f.set_value("fixture", window, cx))
            });
            window.click("manage-close", cx);
            assert!(view.read(cx).panel == Panel::Chats);
            assert!(view.read(cx).recovery.read(cx).value().is_empty());
        });
    }
}

pub(super) fn app_icon() -> Arc<Image> {
    static ICON: std::sync::LazyLock<Arc<Image>> = std::sync::LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../ios/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon.png")
                .to_vec(),
        ))
    });
    ICON.clone()
}
