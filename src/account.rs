//! Account, recovery and destructive action confirmation panels.
use super::*;

mod login;

impl Messenger {
    pub(super) fn check_server(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let account = self.account.read(cx).value().to_string();
        let server = self.server.read(cx).value().to_string();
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
        for input in [&self.account, &self.server] {
            input.update(cx, |field, cx| field.set_value("", w, cx));
        }
        self.session = Some(session);
        self.listen(w, cx);
    }

    pub(super) fn cancel_sso(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.sso.take() {
            handle.shutdown();
            cx.notify();
        }
    }

    fn browser_login(&mut self, oidc: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.target.clone() else {
            return;
        };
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
            |v, flow, w, cx| {
                v.sso = Some(flow.cancel_handle());
                cx.open_url(flow.browser_url());
                v.run(
                    w,
                    cx,
                    move || Ok(flow.wait()),
                    |v, result, w, cx| {
                        // A cancelled attempt must not exchange a callback already in flight.
                        if v.sso.take().is_none() {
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
                    Err(error) => v.error = Some(error),
                }
            },
        );
    }

    pub(super) fn account_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.backup_draft = None;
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

    pub(super) fn account_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let card = div()
            .id("account-panel")
            .flex()
            .flex_col()
            .map(|d| {
                if self.panel == Panel::Backup {
                    d.w_full().px_2()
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
            return card.child(div().text_xl().child(if local {crate::tr("Забыть устройство?", "Forget device?")}else{crate::tr("Выйти из Matrix?", "Sign out of Matrix?")}))
                .child(crate::tr("Вы потеряете доступ к локальным ключам. Убедитесь, что у вас есть другое устройство или ключ восстановления.", "You will lose access to local keys. Make sure you have another device or a recovery key."))
                .when(local,|d|d.child(crate::tr("Это действие не завершает активную сессию на сервере.", "Your session will remain active on the server.")))
                .child(Button::new("confirm").label(if local{crate::tr("Забыть на этом компьютере", "Forget on this computer")}else{crate::tr("Выйти", "Sign out")}).on_click(cx.listener(|v,_,w,cx|v.sign_out(false,w,cx))))
                .child(back);
        }
        if self.panel == Panel::Recover {
            let card = card.shadow_lg()
                .child(svg().data(include_bytes!("icons/key-round.svg")).size(px(36.)).text_color(tone(0x2484e8)))
                .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(crate::tr("Восстановить историю", "Restore history")))
                .child(div().text_color(tone(0x536980)).child(crate::tr(
                    "Введите ключ восстановления Matrix. Откроются только сообщения, для которых в копии есть ключи.",
                    "Enter your Matrix recovery key. Only messages with keys in the backup can be restored.")));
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
                            .text_xl()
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
                        Button::new("enable-backup")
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
            let card = match &self.backup_status {
                Some(Ok(true)) => card.child(crate::tr(
                    "Копия ключей есть на сервере. Проверьте, все ли доступные ключи загружены.",
                    "A backup exists on the server. Check whether all available keys have been uploaded.",
                )),
                Some(Err(ChatError::BackupPending)) => card.child(crate::tr(
                    "Настройка копии не завершена.", "Backup setup is incomplete.",
                )),
                Some(Err(_)) => card.child(crate::tr(
                    "Не удалось проверить копию. Проверьте соединение и откройте раздел снова.",
                    "Could not check the backup. Check your connection and reopen this section.",
                )),
                None | Some(Ok(false)) => card.child(
                    Button::new("prepare-backup")
                        .label(crate::tr("Создать резервную копию…", "Create backup…"))
                        .on_click(cx.listener(|v, _, w, cx| v.prepare_backup(w, cx))),
                ),
            };
            return card
                .child(
                    Button::new("check-backup")
                        .label(crate::tr("Проверить загрузку ключей", "Check key upload"))
                        .on_click(cx.listener(|v, _, w, cx| v.upload_backup(w, cx))),
                )
                .child(crate::tr(
                    "Для восстановления или продолжения настройки введите сохранённый ключ.",
                    "Enter the key you saved to recover keys or resume setup.",
                ))
                .child(
                    Input::new(&self.recovery)
                        .aria_label(crate::tr("Ключ восстановления", "Recovery key")),
                )
                .child(
                    Button::new("recover")
                        .primary()
                        .label(crate::tr(
                            "Восстановить или продолжить",
                            "Recover or resume",
                        ))
                        .on_click(cx.listener(|v, _, w, cx| v.recover(w, cx))),
                )
                .children(self.backup_note);
        }
        if !self.restored {
            return card
                .child(crate::tr("Восстановление сессии", "Restore session"))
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
        let card = card.child(div().text_2xl().child(if self.registration.is_some() {
            crate::tr("Создание аккаунта", "Create account")
        } else {
            crate::tr("Вход в Matrix", "Sign in to Matrix")
        }));
        if self.sso.is_some() {
            return card
                .child(crate::tr(
                    "Завершите вход в браузере в течение пяти минут.",
                    "Finish signing in through your browser within five minutes.",
                ))
                .child(
                    Button::new("cancel-sso")
                        .label(crate::tr("Отменить", "Cancel"))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.cancel_sso(cx);
                        })),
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
                    Button::new("saved")
                        .label(crate::tr("Сохранённые аккаунты", "Saved accounts"))
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.run(w, cx, element_native::saved_accounts, |v, list, _, _| {
                                v.accounts = Some(list)
                            })
                        })),
                )
                .when_some(self.accounts.as_ref(), |d, list| {
                    d.when(list.is_empty(), |d| {
                        d.child(crate::tr("Нет сохранённых аккаунтов", "No saved accounts"))
                    })
                    .children(list.iter().enumerate().map(|(i, a)| {
                        let slot = a.slot.clone();
                        Button::new(("slot", i))
                            .label(a.label.clone())
                            .on_click(cx.listener(move |v, _, w, cx| {
                                let slot = slot.clone();
                                v.run(
                                    w,
                                    cx,
                                    move || element_native::select_account(slot),
                                    |v, _, w, cx| {
                                        v.accounts = None;
                                        v.restored = false;
                                        v.resume(w, cx)
                                    },
                                )
                            }))
                    }))
                })
                .child(crate::tr(
                    "Сессия сохранится на этом устройстве. Используйте тестовый аккаунт.",
                    "Your session will be saved on this device. Use a test account.",
                ))
                .child(Input::new(&self.account).aria_label("Matrix ID"))
                .child(crate::tr(
                    "Оставьте сервер пустым для поиска по Matrix ID.",
                    "Leave the server blank to discover it from your Matrix ID.",
                ))
                .child(
                    Input::new(&self.server)
                        .aria_label(crate::tr("Сервер Matrix", "Matrix server")),
                )
                .child(
                    Button::new("check-server")
                        .primary()
                        .label(crate::tr("Продолжить", "Continue"))
                        .on_click(cx.listener(|v, _, w, cx| v.check_server(w, cx))),
                );
        };
        self.login_form(card, target, cx)
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Connection, Messenger, Panel};
    use gpui_kit::{TestAppContext, test::TestWindowExt};

    #[test]
    fn login_requires_server_check_before_password_entry() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|window, cx| {
            let mut view = Messenger::new(window, cx);
            view.restored = true;
            view
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("check-server").is_some());
            assert!(window.try_find("login").is_none());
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
            view.sso = Some(listener.shutdown_handle());
            view
        });
        cx.update(|window, cx| {
            window.render_frame(cx);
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
