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
                    .placeholder(crate::tr::invitation_code_if_required())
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
                .child(crate::tr::check_the_server_address_and_choose_a())
                .child(Input::new(&self.password).aria_label(crate::tr::new_password()))
                .child(Input::new(token).aria_label(crate::tr::server_invitation_code()))
                .child(
                    Button::new("register")
                        .primary()
                        .label(crate::tr::create_account_and_sign_in())
                        .on_click(cx.listener(|v, _, w, cx| v.sign_in(w, cx))),
                )
                .child(
                    Button::new("cancel-register")
                        .label(crate::tr::back_to_sign_in())
                        .on_click(cx.listener(|v, _, w, cx| v.switch_registration(w, cx))),
                );
        }
        let card = card
            .child(target.account())
            .child(target.server())
            .when(target.oidc_available(), |card| {
                card.child(
                    Button::new("oidc")
                        .label(crate::tr::sign_in_with_oidc())
                        .on_click(cx.listener(|v, _, w, cx| v.browser_login(true, w, cx))),
                )
            })
            .when(target.sso_available(), |card| {
                card.child(
                    Button::new("sso")
                        .label(crate::tr::sign_in_with_a_browser())
                        .on_click(cx.listener(|v, _, w, cx| v.browser_login(false, w, cx))),
                )
            });
        let card = if target.password_available() {
            card.child(crate::tr::check_the_server_address_before_entering_your())
                .child(Input::new(&self.password).aria_label(crate::tr::password()))
                .child(
                    Button::new("login")
                        .primary()
                        .label(crate::tr::sign_in())
                        .on_click(cx.listener(|v, _, w, cx| v.sign_in(w, cx))),
                )
                .child(
                    Button::new("new-account")
                        .label(crate::tr::create_account())
                        .on_click(cx.listener(|v, _, w, cx| v.switch_registration(w, cx))),
                )
        } else if target.sso_available() || target.oidc_available() {
            card
        } else {
            card.child(crate::tr::this_server_has_no_supported_sign_in())
        };
        card.child(
            Button::new("change-server")
                .label(crate::tr::change_server())
                .on_click(cx.listener(|v, _, w, cx| {
                    v.login_back(w, cx);
                })),
        )
    }
}
