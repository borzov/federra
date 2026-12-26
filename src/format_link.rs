use super::*;
use element_native::formatting::safe_link;
use gpui_kit::base::Disableable;
use std::ops::Range;

pub(super) struct LinkDialog {
    input: Entity<TextareaState>,
    range: Range<usize>,
    address: Entity<InputState>,
    existing: bool,
}

enum Finish {
    Save,
    Remove,
    Cancel,
}

impl Messenger {
    pub(super) fn open_link(
        &mut self,
        input: Entity<TextareaState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = input.read(cx).selected_range();
        if range.is_empty() {
            return;
        }
        let runs = self.document(&input, cx).slice(range.clone());
        let current = runs
            .first()
            .and_then(|r| r.link.as_deref())
            .filter(|url| runs.iter().all(|r| r.link.as_deref() == Some(*url)));
        let selected = input.read(cx).selected_value();
        let initial = current
            .or_else(|| safe_link(&selected).then_some(selected.as_ref()))
            .unwrap_or_default();
        let address = Self::filter_input(w, cx, "https://");
        address.update(cx, |f, cx| {
            f.set_value(initial.to_owned(), w, cx);
            f.focus(w, cx);
            f.set_selected_range(0..initial.len(), cx);
        });
        self.formatting.link = Some(LinkDialog {
            input,
            range,
            address,
            existing: runs.iter().any(|r| r.link.is_some()),
        });
        cx.notify();
    }

    pub(super) fn link_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(dialog) = self.formatting.link.as_ref() else {
            return false;
        };
        if key == "escape" {
            self.finish_link(Finish::Cancel, w, cx);
            return true;
        }
        if key == "enter" && dialog.address.read(cx).focus_handle(cx).is_focused(w) {
            self.finish_link(Finish::Save, w, cx);
            return true;
        }
        false
    }

    fn finish_link(&mut self, action: Finish, w: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.formatting.link.take() else {
            return;
        };
        let address = dialog.address.read(cx).value();
        let url = address.trim();
        if matches!(action, Finish::Save) && !safe_link(url) {
            self.formatting.link = Some(dialog);
            return;
        }
        dialog.input.update(cx, |f, cx| f.focus(w, cx));
        if !matches!(action, Finish::Cancel) {
            self.apply_link(
                &dialog.input,
                dialog.range,
                matches!(action, Finish::Save).then_some(url),
                w,
                cx,
            );
        }
        cx.notify();
    }

    pub(super) fn link_dialog(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let dialog = self.formatting.link.as_ref()?;
        let address = dialog.address.read(cx).value();
        let valid = safe_link(address.trim());
        let buttons = div()
            .flex()
            .gap_2()
            .items_center()
            .when(dialog.existing, |d| {
                d.child(
                    Button::new("remove-link")
                        .ghost()
                        .label(tr::remove_link())
                        .on_click(cx.listener(|v, _, w, cx| v.finish_link(Finish::Remove, w, cx))),
                )
            })
            .child(div().flex_1())
            .child(
                Button::new("cancel-link")
                    .label(tr::cancel())
                    .on_click(cx.listener(|v, _, w, cx| v.finish_link(Finish::Cancel, w, cx))),
            )
            .child(
                Button::new("save-link")
                    .primary()
                    .disabled(!valid)
                    .label(tr::save())
                    .on_click(cx.listener(|v, _, w, cx| v.finish_link(Finish::Save, w, cx))),
            );
        let label = tr::link_address();
        let body = div()
            .id("link-dialog")
            .role(Role::Dialog)
            .aria_label(label)
            .test_support()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .w(px(408.))
            .max_w_full()
            .rounded(px(14.))
            .border_1()
            .border_color(appearance::surface_border())
            .shadow_lg()
            .bg(tone(0xffffff))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().font_weight(FontWeight::MEDIUM).child(label))
            .child(Input::new(&dialog.address).aria_label(label))
            .when(!valid && !address.is_empty(), |d| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(tone(0xc43749))
                        .child(tr::enter_an_https_http_or_mailto_address()),
                )
            })
            .child(buttons);
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .tab_group()
                .bg(appearance::scrim())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|v, _, w, cx| v.finish_link(Finish::Cancel, w, cx)),
                )
                .child(body)
                .into_any_element(),
        )
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Finish, Messenger};
    use gpui_kit::TestAppContext;

    #[test]
    fn link_editor_rejects_unsafe_urls_and_can_remove_a_saved_link() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.draft.update(cx, |f, cx| {
                f.set_value("hello", w, cx);
                f.set_selected_range(0..5, cx);
                f.focus(w, cx);
            });
            v
        });
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                let input = v.draft.clone();
                v.open_link(input.clone(), w, cx);
                let address = v.formatting.link.as_ref().unwrap().address.clone();
                address.update(cx, |f, cx| f.set_value("javascript:bad", w, cx));
                assert!(v.link_key("enter", w, cx));
                assert!(v.formatting.link.is_some());
                let url = "https://example.org";
                address.update(cx, |f, cx| f.set_value(url, w, cx));
                assert!(v.link_key("enter", w, cx));
                assert!(v.formatting.link.is_none());
                assert_eq!(v.document(&input, cx).runs[0].link.as_deref(), Some(url));
                input.update(cx, |f, cx| f.set_selected_range(0..5, cx));
                v.open_link(input.clone(), w, cx);
                assert_eq!(
                    v.formatting
                        .link
                        .as_ref()
                        .unwrap()
                        .address
                        .read(cx)
                        .value()
                        .as_ref(),
                    url
                );
                v.finish_link(Finish::Remove, w, cx);
                assert!(v.document(&input, cx).runs[0].link.is_none());
                assert_eq!(input.read(cx).value().as_ref(), "hello");
            })
        });
    }
}
