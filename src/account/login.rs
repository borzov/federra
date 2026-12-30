use super::*;
use component::checkbox::Checkbox;
use gpui_kit::base::Disableable;

pub(crate) const PRIVACY_POLICY_URL: &str = "https://borzov.github.io/FederraApp/privacy.html";
pub(crate) const TERMS_OF_USE_URL: &str = "https://borzov.github.io/FederraApp/terms.html";

pub(crate) fn layout(form: impl IntoElement, width: f32) -> impl IntoElement {
    let wide = width >= view::COMPACT_WIDTH;
    let inset = if wide { 38. } else { 22. };
    let brand = div()
        .id("login-brand")
        .test_support()
        .relative()
        .overflow_hidden()
        .flex_none()
        .flex()
        .flex_col()
        .justify_between()
        .p(px(inset))
        .gap_5()
        .text_color(rgb(0xffffff))
        .bg(linear_gradient(
            145.,
            linear_color_stop(rgb(0x004998), 0.),
            linear_color_stop(rgb(0x1784ec), 1.),
        ))
        .rounded_tl(px(22.))
        .when(wide, |d| d.w(relative(0.41)).rounded_bl(px(22.)))
        .when(!wide, |d| d.rounded_tr(px(22.)))
        .children([360., 460., 560.].map(|diameter| {
            div()
                .absolute()
                .size(px(diameter))
                .left(px(120. - diameter / 2.))
                .top(px(250. - diameter / 2.))
                .rounded_full()
                .border_1()
                .border_color(rgba(0xffffff19))
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .text_size(px(22.))
                .font_weight(FontWeight::BOLD)
                .child(img(app_icon()).size(px(44.)).rounded(px(11.)))
                .child("Federra"),
        )
        .when(wide, |d| {
            let bubble = |text: &'static str, sent: bool| {
                div()
                    .px_4()
                    .py_3()
                    .rounded(px(18.))
                    .text_size(px(16.))
                    .text_color(rgb(0x19324c))
                    .bg(rgb(if sent { 0xd0ebff } else { 0xffffff }))
                    .when(sent, |d| d.rounded_br(px(5.)).self_end())
                    .when(!sent, |d| d.rounded_bl(px(5.)))
                    .child(text)
            };
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_3()
                    .child(bubble(tr::login_greeting(), false))
                    .child(bubble(tr::login_reply(), true))
                    .child(bubble("• • •", false)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .child(
                        svg()
                            .data(include_bytes!("../icons/lock-keyhole.svg").as_slice())
                            .size(px(16.))
                            .text_color(rgb(0xffffff)),
                    )
                    .child(tr::login_tagline()),
            )
        });
    div()
        .id("login-layout")
        .w(px((width - 32.).clamp(260., if wide { 884. } else { 464. })))
        .max_h(relative(0.89))
        .overflow_y_scroll()
        .rounded(px(22.))
        .shadow_lg()
        .bg(tone(0xffffff))
        .child(
            div()
                .flex()
                .when(!wide, |d| d.flex_col())
                .child(brand)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .p(px(inset))
                        .when(wide, |d| d.min_h(px(500.)))
                        .child(form),
                ),
        )
}

impl Messenger {
    pub(super) fn clear_login_password(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.password.update(cx, |field, cx| {
            field.set_masked(true, w, cx);
            field.set_value("", w, cx);
        });
    }

    fn terms_consent(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .items_start()
            .gap_2()
            .min_w_0()
            .child(
                Checkbox::new("accept-terms")
                    .accessibility_label(tr::accept_terms_prompt())
                    .checked(self.terms_accepted)
                    .disabled(self.busy)
                    .on_change(cx.listener(|v, on: &bool, _, cx| {
                        v.terms_accepted = *on;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(tone(0x536980))
                    .child(tr::accept_terms_prompt())
                    .child(
                        div().flex().gap_2().flex_wrap().children(
                            [
                                ("open-terms", tr::terms_of_use(), TERMS_OF_USE_URL),
                                ("open-privacy", tr::privacy_policy(), PRIVACY_POLICY_URL),
                            ]
                            .map(|(id, label, url)| {
                                Button::new(id)
                                    .compact()
                                    .ghost()
                                    .px_0()
                                    .text_color(tone(0x146fc8))
                                    .label(label)
                                    .on_click(move |_, _, cx| cx.open_url(url))
                            }),
                        ),
                    ),
            )
    }

    pub(crate) fn login_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.registration.is_some() {
            return self.switch_registration(w, cx);
        }
        self.clear_login_password(w, cx);
        self.target = None;
        self.terms_accepted = false;
        self.timed_out = None;
        self.error = None;
        self.account.update(cx, |field, cx| field.focus(w, cx));
        cx.notify();
    }

    fn switch_registration(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.clear_login_password(w, cx);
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
        let registering = self.registration.is_some();
        let can_submit = !self.busy && self.terms_accepted;
        let password = target.password_available();
        let card = card
            .when(password, |d| {
                d.child(div().text_color(tone(0x536980)).child(if registering {
                    tr::check_the_server_address_and_choose_a()
                } else {
                    tr::check_the_server_address_before_entering_your()
                }))
            })
            .child(
                div()
                    .p_3()
                    .rounded(px(14.))
                    .bg(tone(0xeff4f9))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        svg()
                            .data(include_bytes!("../icons/user.svg").as_slice())
                            .size(px(20.))
                            .flex_none()
                            .text_color(tone(0x146fc8)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(target.account()),
                            )
                            .child(div().text_color(tone(0x536980)).child(target.server())),
                    )
                    .when(!registering, |d| {
                        d.child(
                            view::toolbar_button(
                                "change-server",
                                include_bytes!("../icons/pencil.svg"),
                                tr::change_server(),
                            )
                            .disabled(self.busy)
                            .on_click(cx.listener(|v, _, w, cx| v.login_back(w, cx))),
                        )
                    }),
            )
            .when(password, |card| {
                let label = if registering {
                    tr::new_password()
                } else {
                    tr::password()
                };
                card.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                        .child(
                            Input::new(&self.password)
                                .large()
                                .mask_toggle()
                                .disabled(self.busy)
                                .aria_label(label),
                        ),
                )
            })
            .when_some(self.registration.as_ref(), |card, token| {
                card.child(
                    Input::new(token)
                        .large()
                        .disabled(self.busy)
                        .aria_label(tr::server_invitation_code()),
                )
            })
            .child(self.terms_consent(cx))
            .children(self.error_banner().map(|d| d.rounded_lg().text_sm()));
        let card = card.when(password, |card| {
            card.child(
                Button::new(if registering { "register" } else { "login" })
                    .primary()
                    .large()
                    .rounded(px(12.))
                    .h(px(44.))
                    .disabled(!can_submit || self.password.read(cx).value().is_empty())
                    .label(match (registering, self.busy) {
                        (true, true) => tr::creating_account(),
                        (true, false) => tr::create_account_and_sign_in(),
                        (false, true) => tr::signing_in(),
                        (false, false) => tr::sign_in(),
                    })
                    .on_click(cx.listener(|v, _, w, cx| v.sign_in(w, cx))),
            )
        });
        card.when(!registering && target.oidc_available(), |d| {
            d.child(
                Button::new("oidc")
                    .disabled(!can_submit)
                    .label(tr::sign_in_with_oidc())
                    .on_click(cx.listener(|v, _, w, cx| v.browser_login(true, w, cx))),
            )
        })
        .when(!registering && target.sso_available(), |d| {
            d.child(
                Button::new("sso")
                    .disabled(!can_submit)
                    .label(tr::sign_in_with_a_browser())
                    .on_click(cx.listener(|v, _, w, cx| v.browser_login(false, w, cx))),
            )
        })
        .when(
            !password && !target.sso_available() && !target.oidc_available(),
            |d| d.child(tr::this_server_has_no_supported_sign_in()),
        )
        .when(password, |card| {
            card.child(
                Button::new(if registering {
                    "cancel-register"
                } else {
                    "new-account"
                })
                .ghost()
                .text_color(tone(0x146fc8))
                .disabled(self.busy)
                .label(if registering {
                    tr::back_to_sign_in()
                } else {
                    tr::create_account()
                })
                .on_click(cx.listener(|v, _, w, cx| v.switch_registration(w, cx))),
            )
        })
    }
}
