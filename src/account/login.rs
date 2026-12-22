use super::*;

impl Messenger {
    pub(crate) fn login_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.registration.is_some() {
            return self.switch_registration(w, cx);
        }
        self.password
            .update(cx, |field, cx| field.set_value("", w, cx));
        self.target = None;
        self.timed_out = None;
        self.error = None;
        self.account.update(cx, |field, cx| field.focus(w, cx));
        cx.notify();
    }

    fn switch_registration(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.password
            .update(cx, |field, cx| field.set_value("", w, cx));
        self.error = None;
        self.registration = if self.registration.is_some() {
            None
        } else {
            let token = cx.new(|cx| {
                InputState::new(w, cx)
                    .placeholder(crate::tr(
                        "Код приглашения, если нужен",
                        "Invitation code if required",
                    ))
                    .masked(true)
            });
            Self::form_input(&token, w, cx);
            Some(token)
        };
        self.password.update(cx, |field, cx| field.focus(w, cx));
        cx.notify();
    }

    pub(super) fn login_form(
        &self,
        card: Stateful<Div>,
        target: &LoginTarget,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        if let Some(token) = &self.registration {
            return card
                .child(target.account())
                .child(target.server())
                .child(crate::tr(
                    "Проверьте адрес сервера и задайте новый пароль.",
                    "Check the server address and choose a new password.",
                ))
                .child(
                    Input::new(&self.password)
                        .aria_label(crate::tr("Новый пароль", "New password")),
                )
                .child(Input::new(token).aria_label(crate::tr(
                    "Код приглашения на сервер",
                    "Server invitation code",
                )))
                .child(
                    Button::new("register")
                        .primary()
                        .label(crate::tr(
                            "Создать аккаунт и войти",
                            "Create account and sign in",
                        ))
                        .on_click(cx.listener(|v, _, w, cx| v.sign_in(w, cx))),
                )
                .child(
                    Button::new("cancel-register")
                        .label(crate::tr("Назад ко входу", "Back to sign-in"))
                        .on_click(cx.listener(|v, _, w, cx| v.switch_registration(w, cx))),
                );
        }
        let card = card
            .child(target.account())
            .child(target.server())
            .when(target.oidc_available(), |card| {
                card.child(
                    Button::new("oidc")
                        .label(crate::tr("Войти через OIDC", "Sign in with OIDC"))
                        .on_click(cx.listener(|v, _, w, cx| v.browser_login(true, w, cx))),
                )
            })
            .when(target.sso_available(), |card| {
                card.child(
                    Button::new("sso")
                        .label(crate::tr("Войти через браузер", "Sign in with a browser"))
                        .on_click(cx.listener(|v, _, w, cx| v.browser_login(false, w, cx))),
                )
            });
        let card = if target.password_available() {
            card.child(crate::tr(
                "Перед вводом пароля проверьте адрес сервера.",
                "Check the server address before entering your password.",
            ))
            .child(Input::new(&self.password).aria_label(crate::tr("Пароль", "Password")))
            .child(
                Button::new("login")
                    .primary()
                    .label(crate::tr("Войти", "Sign in"))
                    .on_click(cx.listener(|v, _, w, cx| v.sign_in(w, cx))),
            )
            .child(
                Button::new("new-account")
                    .label(crate::tr("Создать аккаунт…", "Create account…"))
                    .on_click(cx.listener(|v, _, w, cx| v.switch_registration(w, cx))),
            )
        } else if target.sso_available() || target.oidc_available() {
            card
        } else {
            card.child(crate::tr(
                "Сервер не предлагает поддерживаемых способов входа.",
                "This server has no supported sign-in methods.",
            ))
        };
        card.child(
            Button::new("change-server")
                .label(crate::tr("Изменить сервер", "Change server"))
                .on_click(cx.listener(|v, _, w, cx| {
                    v.login_back(w, cx);
                })),
        )
    }
}
