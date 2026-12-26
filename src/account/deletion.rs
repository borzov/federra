use super::*;
use gpui_kit::base::Disableable;

impl Messenger {
    pub(super) fn deletion_form(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr::delete_account()),
            )
            .child(self.device_identity())
            .child(tr::deletion_warning())
            .when(self.deletion.is_some(), |d| {
                d.child(tr::matrix_password()).child(
                    Input::new(&self.password)
                        .aria_label(tr::matrix_password())
                        .disabled(self.busy),
                )
            })
            .child(
                Button::new("cancel")
                    .label(tr::cancel())
                    .disabled(self.busy)
                    .on_click(cx.listener(|v, _, w, cx| v.account_back(w, cx))),
            )
            .child(
                Button::new("confirm-deletion")
                    .danger()
                    .label(tr::delete_permanently())
                    .disabled(self.busy)
                    .on_click(cx.listener(|v, _, w, cx| v.delete_account(w, cx))),
            )
    }

    pub(crate) fn delete_account(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy
            || self.panel != Panel::DeleteAccount
            || self.connection == Some(Connection::Expired)
        {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let challenge = self.deletion.clone();
        let password = self.password.read(cx).value().to_string();
        self.password.update(cx, |f, cx| f.set_value("", w, cx));
        self.run_account_change(
            w,
            cx,
            move || {
                Ok(if let Some(challenge) = challenge {
                    challenge.confirm(password).map(|()| None)
                } else {
                    session.delete_account()
                })
            },
            |v, result, w, cx| match result {
                Ok(Some(challenge)) => {
                    if v.panel == Panel::DeleteAccount {
                        v.deletion = Some(challenge);
                        v.password.update(cx, |f, cx| f.focus(w, cx));
                    }
                }
                Ok(None) | Err(ChatError::DeactivationCleanup) => {
                    v.desktop.reset();
                    v.clear_account(w, cx);
                    v.error = result.err();
                    v.login_ready(w, cx);
                }
                Err(error) => v.error = Some(error),
            },
        );
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
#[::core::prelude::v1::test]
fn cancel_deletion_clears_password_and_returns_to_account() {
    use gpui_kit::{TestAppContext, test::TestWindowExt};
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (main, cx) = app.add_window_view(|w, cx| {
        let mut v = Messenger::new(w, cx);
        v.preview = true;
        v
    });
    cx.update(|w, cx| main.update(cx, |v, cx| v.open_settings(w, cx)));
    cx.run_until_parked();
    for escape in [false, true] {
        cx.update(|_, cx| {
            let settings = main.read(cx).settings_window.unwrap();
            settings
                .update(cx, |_, w, cx| {
                    w.render_frame(cx);
                    w.click("settings-account", cx);
                    w.render_frame(cx);
                    w.click("delete-account", cx);
                })
                .unwrap();
        });
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("confirm-deletion").is_some());
            main.update(cx, |v, cx| {
                v.password.update(cx, |f, cx| f.set_value("fixture", w, cx));
            });
            if escape {
                w.press("escape", cx);
            } else {
                w.click("cancel", cx);
            }
            assert!(main.read(cx).password.read(cx).value().is_empty());
            assert!(main.read(cx).panel == Panel::Chats);
        });
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 2);
        cx.update(|_, cx| {
            let settings = main.read(cx).settings_window.unwrap();
            settings
                .update(cx, |_, w, cx| {
                    w.render_frame(cx);
                    assert!(w.try_find("blocked-users").is_some());
                    assert!(w.try_find("general").is_some());
                })
                .unwrap();
        });
    }
}
