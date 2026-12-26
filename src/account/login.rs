use super::*;
use gpui_kit::base::Disableable;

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
        let identity = div()
            .p_3()
            .rounded_lg()
            .bg(tone(0xeff4f9))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(target.account()),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(tone(0x536980))
                    .child(target.server()),
            );
        if let Some(token) = &self.registration {
            return card
                .child(identity)
                .child(
                    div()
                        .text_sm()
                        .text_color(tone(0x536980))
                        .child(crate::tr::check_the_server_address_and_choose_a()),
                )
                .child(
                    Input::new(&self.password)
                        .disabled(self.busy)
                        .aria_label(crate::tr::new_password()),
                )
                .child(
                    Input::new(token)
                        .disabled(self.busy)
                        .aria_label(crate::tr::server_invitation_code()),
                )
                .children(self.error_banner().map(|d| d.rounded_lg().text_sm()))
                .child(
                    Button::new("register")
                        .primary()
                        .disabled(self.busy)
                        .label(if self.busy {
                            crate::tr::creating_account()
                        } else {
                            crate::tr::create_account_and_sign_in()
                        })
                        .on_click(cx.listener(|v, _, w, cx| v.sign_in(w, cx))),
                )
                .child(
                    Button::new("cancel-register")
                        .ghost()
                        .disabled(self.busy)
                        .label(crate::tr::back_to_sign_in())
                        .on_click(cx.listener(|v, _, w, cx| v.switch_registration(w, cx))),
                );
        }
        let card = card
            .child(identity)
            .when(target.oidc_available(), |card| {
                card.child(
                    Button::new("oidc")
                        .disabled(self.busy)
                        .label(crate::tr::sign_in_with_oidc())
                        .on_click(cx.listener(|v, _, w, cx| v.browser_login(true, w, cx))),
                )
            })
            .when(target.sso_available(), |card| {
                card.child(
                    Button::new("sso")
                        .disabled(self.busy)
                        .label(crate::tr::sign_in_with_a_browser())
                        .on_click(cx.listener(|v, _, w, cx| v.browser_login(false, w, cx))),
                )
            });
        let card = if target.password_available() {
            card.child(
                div()
                    .text_sm()
                    .text_color(tone(0x536980))
                    .child(crate::tr::check_the_server_address_before_entering_your()),
            )
            .child(
                Input::new(&self.password)
                    .disabled(self.busy)
                    .aria_label(crate::tr::password()),
            )
            .children(self.error_banner().map(|d| d.rounded_lg().text_sm()))
            .child(
                Button::new("login")
                    .primary()
                    .disabled(self.busy)
                    .label(if self.busy {
                        crate::tr::signing_in()
                    } else {
                        crate::tr::sign_in()
                    })
                    .on_click(cx.listener(|v, _, w, cx| v.sign_in(w, cx))),
            )
            .child(
                Button::new("new-account")
                    .ghost()
                    .disabled(self.busy)
                    .label(crate::tr::create_account())
                    .on_click(cx.listener(|v, _, w, cx| v.switch_registration(w, cx))),
            )
        } else if target.sso_available() || target.oidc_available() {
            card.children(self.error_banner().map(|d| d.rounded_lg().text_sm()))
        } else {
            card.child(crate::tr::this_server_has_no_supported_sign_in())
                .children(self.error_banner().map(|d| d.rounded_lg().text_sm()))
        };
        card.child(
            Button::new("change-server")
                .ghost()
                .disabled(self.busy)
                .label(crate::tr::change_server())
                .on_click(cx.listener(|v, _, w, cx| {
                    v.login_back(w, cx);
                })),
        )
    }
}
