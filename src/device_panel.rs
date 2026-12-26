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

    pub(super) fn awaiting_password(&self) -> bool {
        matches!(self.removal, Removal::Password(_))
    }
}
fn activity(last: Option<u64>, now: u64) -> String {
    let Some(last) = last else {
        return crate::tr::activity_unknown().into();
    };
    let minutes = now.saturating_sub(last) / 60_000;
    match minutes {
        0 => crate::tr::just_now().into(),
        1..60 => crate::tr::minutes_min_ago(&minutes),
        60..1440 => crate::tr::hr_ago(minutes / 60),
        _ => crate::tr::d_ago(minutes / 1440),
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

    pub(super) fn revoke(&mut self, w: &mut Window, cx: &mut Context<Self>) {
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
                        .child(crate::tr::device_details()),
                )
                .child(device.name.clone())
                .child(format!("ID · {}", device.id))
                .child(activity(device.last_seen, now))
                .when_some(device.ip.clone(), |d, ip| d.child(format!("IP · {ip}")));
            if device.current {
                let trust = if device.verified {
                    crate::tr::this_device_is_verified()
                } else {
                    crate::tr::verification_of_this_device_is_unconfirmed()
                };
                let backup = match &self.backup_status {
                    None => crate::tr::checking_backup(),
                    Some(Ok(true)) => crate::tr::backup_created_check_the_upload_in_key(),
                    Some(Ok(false)) => crate::tr::no_key_backup_on_the_server(),
                    Some(Err(ChatError::BackupPending)) => {
                        crate::tr::setup_incomplete_enter_your_saved_key_in()
                    }
                    Some(Err(_)) => crate::tr::backup_check_reopen_device(),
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
                    CheckState::Waiting => {
                        details.child(crate::tr::on_your_other_device_open_account_devices())
                    }
                    CheckState::Qr { width, modules } => details
                        .child(crate::tr::scan_the_code_with_your_phone_do())
                        .child(qr::qr_view(*width, modules.clone())),
                    CheckState::Scanned => details
                        .child(crate::tr::did_you_just_scan_the_code_using())
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .pt_1()
                                .child(
                                    Button::new("reject-qr")
                                        .danger()
                                        .label(crate::tr::no_cancel())
                                        .on_click(move |_, _, _| {
                                            no.answer(CheckAnswer::Cancel);
                                        }),
                                )
                                .child(
                                    Button::new("confirm-qr")
                                        .primary()
                                        .label(crate::tr::yes_it_was_me())
                                        .on_click(move |_, _, _| {
                                            yes.answer(CheckAnswer::Match);
                                        }),
                                ),
                        ),
                    CheckState::Scan => details.child(crate::tr::use_an_iphone_to_scan()),
                    CheckState::Compare {
                        symbols,
                        descriptions,
                    } => details
                        .child(crate::tr::compare_all_seven_emoji_in_order_on())
                        .child(
                            div()
                                .p_3()
                                .rounded_lg()
                                .bg(tone(0xeff4f9))
                                .flex()
                                .flex_wrap()
                                .justify_center()
                                .gap_3()
                                .children(symbols.iter().enumerate().map(|(i, glyph)| {
                                    let desc =
                                        descriptions.get(i).cloned().unwrap_or_default();
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .min_w(px(62.))
                                        .gap(px(2.))
                                        .child(div().text_2xl().child(glyph.clone()))
                                        .when(!desc.is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .text_xs()
                                                    .text_center()
                                                    .text_color(tone(0x536980))
                                                    .child(desc),
                                            )
                                        })
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .pt_1()
                                .child(
                                    Button::new("mismatch")
                                        .danger()
                                        .label(crate::tr::they_do_not_match())
                                        .on_click(move |_, _, _| {
                                            no.answer(CheckAnswer::Mismatch);
                                        }),
                                )
                                .child(
                                    Button::new("match")
                                        .primary()
                                        .label(crate::tr::they_match())
                                        .on_click(move |_, _, _| {
                                            yes.answer(CheckAnswer::Match);
                                        }),
                                ),
                        ),
                    CheckState::Confirmed => {
                        details.child(crate::tr::waiting_for_the_other_device())
                    }
                    CheckState::Done => details.child(crate::tr::device_verified()),
                    CheckState::Cancelled => details.child(crate::tr::verification_canceled()),
                    CheckState::Failed => {
                        details.child(crate::tr::verification_incomplete_start_again())
                    }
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
                    .when(device.verified, |d| d.child(crate::tr::device_verified()))
                    .when(allows(CheckMode::Emoji), |d| {
                        d.child(
                            Button::new("verify-device")
                                .primary()
                                .label(crate::tr::verify_with_emoji())
                                .on_click(
                                    cx.listener(|v, _, w, cx| v.verify(CheckMode::Emoji, w, cx)),
                                ),
                        )
                    })
                    .when(allows(CheckMode::ShowQr), |d| {
                        d.child(
                            Button::new("show-qr")
                                .label(crate::tr::show_qr_code())
                                .on_click(
                                    cx.listener(|v, _, w, cx| v.verify(CheckMode::ShowQr, w, cx)),
                                ),
                        )
                    })
                    .when(
                        !allows(CheckMode::Emoji) && !allows(CheckMode::ShowQr),
                        |d| d.child(crate::tr::use_an_iphone_to_scan_the_qr()),
                    )
                    .child(
                        Button::new("request-revoke")
                            .danger()
                            .label(crate::tr::end_session())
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
                .child(crate::tr::you_will_need_to_sign_in_again())
                .child(crate::tr::make_sure_you_will_still_have_access())
                .when(password, |d| {
                    d.child(Input::new(&self.password).aria_label(crate::tr::matrix_password()))
                })
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .pt_1()
                        .child(
                            Button::new("cancel-revoke")
                                .label(crate::tr::cancel())
                                .on_click(cx.listener(|v, _, _, cx| {
                                    if !v.busy {
                                        v.devices.removal = Removal::Idle;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Button::new("revoke")
                                .danger()
                                .label(if password {
                                    crate::tr::confirm_with_password()
                                } else {
                                    crate::tr::confirm_sign_out()
                                })
                                .on_click(cx.listener(|v, _, w, cx| v.revoke(w, cx))),
                        ),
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
                    d.child(crate::tr::verified())
                })
                .child(
                    div()
                        .text_size(rems(12. / 13.))
                        .text_color(tone(0x567085))
                        .child(if device.current {
                            crate::tr::this_device().into()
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
            |d| d.child(crate::tr::no_other_sessions()),
        )
        .child(
            div().flex().justify_end().child(
                Button::new("refresh-devices")
                    .compact()
                    .label(crate::tr::refresh())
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
        assert_eq!(activity(None, now), crate::tr::activity_unknown());
        assert_eq!(activity(Some(now + 1), now), crate::tr::just_now());
        assert_eq!(
            activity(Some(now - 60_000), now),
            crate::tr::minutes_min_ago(&1)
        );
        assert_eq!(activity(Some(now - 3_600_000), now), crate::tr::hr_ago(1));
        assert_eq!(activity(Some(0), now), crate::tr::d_ago(1));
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
