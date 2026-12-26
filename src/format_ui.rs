use super::*;
use crate::composing::Format;
use component::{
    input::{default_context_menu, spelling_context_menu},
    native_menu::NativeMenu,
};

#[cfg(target_os = "macos")]
actions!(messenger, [EditLink]);

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = messenger, no_json)]
struct ApplyFormat(Format);

pub(super) struct Command {
    action: Format,
    pub(super) label: &'static str,
    pub(super) shortcut: &'static str,
    #[cfg(target_os = "macos")]
    binding: &'static str,
    glyph: &'static str,
}

pub(super) fn commands() -> [Command; 13] {
    use Format::*;
    let command = |action, label, glyph, mac, other, _binding| Command {
        action,
        label,
        glyph,
        shortcut: if cfg!(target_os = "macos") {
            mac
        } else {
            other
        },
        #[cfg(target_os = "macos")]
        binding: _binding,
    };
    [
        command(Bold, tr::bold(), "B", "⌘B", "Ctrl+B", "cmd-b"),
        command(Italic, tr::italic(), "I", "⌘I", "Ctrl+I", "cmd-i"),
        command(Underline, tr::underline(), "U", "⌘U", "Ctrl+U", "cmd-u"),
        command(
            Strike,
            tr::strikethrough(),
            "S",
            "⌘⇧X",
            "Ctrl+Shift+X",
            "cmd-shift-x",
        ),
        command(
            Code,
            tr::monospace(),
            "<>",
            "⌘⇧M",
            "Ctrl+Shift+M",
            "cmd-shift-m",
        ),
        command(
            Spoiler,
            tr::spoiler(),
            "░",
            "⌘⇧P",
            "Ctrl+Shift+P",
            "cmd-shift-p",
        ),
        command(
            Link,
            tr::link(),
            "",
            "⌘⇧K",
            "Ctrl+Shift+K",
            "cmd-shift-k",
        ),
        command(
            Quote,
            tr::quote(),
            "❞",
            "⌘⇧.",
            "Ctrl+Shift+.",
            "cmd-shift-.",
        ),
        command(
            Pre,
            tr::code_block(),
            "{ }",
            "⌘⇧C",
            "Ctrl+Shift+C",
            "cmd-shift-c",
        ),
        command(
            Ordered,
            tr::numbered_list(),
            "1.",
            "⌘⇧7",
            "Ctrl+Shift+7",
            "cmd-shift-7",
        ),
        command(
            Bullet,
            tr::bulleted_list(),
            "•≡",
            "⌘⇧8",
            "Ctrl+Shift+8",
            "cmd-shift-8",
        ),
        command(
            Clear,
            tr::clear_formatting(),
            "Tₓ",
            "⌘⇧N",
            "Ctrl+Shift+N",
            "cmd-shift-n",
        ),
        command(
            PlainPaste,
            tr::paste_as_plain_text(),
            "",
            "⌘⇧V",
            "Ctrl+Shift+V",
            "cmd-shift-v",
        ),
    ]
}

#[cfg(target_os = "macos")]
pub(super) fn plain_paste_item() -> MenuItem {
    MenuItem::action(tr::paste_as_plain_text(), ApplyFormat(Format::PlainPaste))
}

#[cfg(target_os = "macos")]
pub(super) fn menu(cx: &mut App) -> Menu {
    cx.bind_keys(commands().map(|cmd| {
        if cmd.action == Format::Link {
            KeyBinding::new(cmd.binding, EditLink, Some("MessageSelection"))
        } else {
            KeyBinding::new(
                cmd.binding,
                ApplyFormat(cmd.action),
                Some("MessageFormatting"),
            )
        }
    }));
    let mut items = Vec::with_capacity(16);
    for cmd in commands() {
        if cmd.action == Format::PlainPaste {
            continue;
        }
        if matches!(
            cmd.action,
            Format::Link | Format::Quote | Format::Ordered | Format::Clear
        ) {
            items.push(MenuItem::separator());
        }
        items.push(if cmd.action == Format::Link {
            MenuItem::action(cmd.label, EditLink)
        } else {
            MenuItem::action(cmd.label, ApplyFormat(cmd.action))
        });
    }
    Menu::new(tr::format()).items(items)
}

pub(super) fn field(input: &Entity<TextareaState>, cx: &Context<Messenger>) -> Textarea {
    let owner = cx.weak_entity();
    let state = input.downgrade();
    Textarea::new(input).context_menu(move |menu, _, cx| {
        let Some(entity) = state.upgrade() else {
            return menu;
        };
        let state = entity.read(cx);
        let menu = spelling_context_menu(menu, state.context_menu_misspelling(cx).as_ref());
        let capabilities = state.context_menu_capabilities();
        let menu = default_context_menu(menu, capabilities);
        if !capabilities.is_editable() {
            return menu;
        }
        let Some(owner) = owner.upgrade() else {
            return menu;
        };
        let mut formats = NativeMenu::new();
        for cmd in commands() {
            if cmd.action == Format::Link && !capabilities.has_selection() {
                formats =
                    formats.menu_with_disabled(cmd.label, true, Box::new(ApplyFormat(cmd.action)));
                continue;
            }
            formats = formats.menu_with_check(
                cmd.label,
                owner.read(cx).format_active(&entity, cmd.action, cx),
                Box::new(ApplyFormat(cmd.action)),
            );
        }
        menu.separator().submenu(tr::formatting(), formats)
    })
}

impl Messenger {
    pub(super) fn format_actions(&self, root: Div, w: &Window, cx: &Context<Self>) -> Div {
        let Some(input) = self.format_input(w, cx) else {
            return root;
        };
        let capabilities = input.read(cx).context_menu_capabilities();
        if !capabilities.is_editable() {
            return root;
        }
        let selected = capabilities.has_selection();
        #[cfg(target_os = "macos")]
        let root = root.when(selected, |d| {
            d.on_action(cx.listener(|v, _: &EditLink, w, cx| {
                v.format(Format::Link, w, cx);
            }))
        });
        root.key_context(if selected {
            "MessageFormatting MessageSelection"
        } else {
            "MessageFormatting"
        })
        .on_action(cx.listener(|v, cmd: &ApplyFormat, w, cx| {
            v.format(cmd.0, w, cx);
        }))
    }

    pub(super) fn format_toolbar(&self, w: &mut Window, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.appearance.format_toolbar {
            return None;
        }
        let input = self.format_input(w, cx)?;
        let state = input.read(cx);
        let capabilities = state.context_menu_capabilities();
        if !capabilities.is_editable() || !capabilities.has_selection() {
            return None;
        }
        let caret = state.prepaint_caret_geometry()?;
        let pos = caret.cursor_bounds().origin;
        let mut panel = div()
            .id("format-toolbar-popup")
            .test_support()
            .occlude()
            .flex()
            .items_center()
            .gap(px(2.))
            .rounded(px(10.))
            .border_1()
            .border_color(appearance::surface_border())
            .shadow_lg()
            .p_1()
            .bg(tone(0xffffff));
        for cmd in commands() {
            let action = cmd.action;
            if action == Format::PlainPaste {
                continue;
            }
            if matches!(
                action,
                Format::Code | Format::Link | Format::Quote | Format::Ordered | Format::Clear
            ) {
                panel = panel.child(
                    div()
                        .w(px(1.))
                        .h(px(16.))
                        .mx(px(1.))
                        .bg(appearance::surface_border()),
                );
            }
            let active = self.format_active(&input, action, cx);
            panel = panel.child(
                div()
                    .id(("format", action as usize))
                    .role(Role::Button)
                    .aria_label(cmd.label)
                    .aria_selected(active)
                    .cursor_pointer()
                    .size(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .text_color(tone(0x18191c))
                    .when(active, |d| {
                        d.bg(tone(0xe6f2ff)).text_color(tone(0x146fc8))
                    })
                    .hover(|d| d.bg(tone(0xeff4f9)))
                    .when(action == Format::Bold, |d| d.font_weight(FontWeight::BOLD))
                    .when(action == Format::Italic, |d| d.italic())
                    .when(action == Format::Underline, |d| d.underline())
                    .when(action == Format::Strike, |d| d.line_through())
                    .when(action != Format::Link, |d| d.child(cmd.glyph))
                    .when(action == Format::Link, |d| {
                        d.child(
                            svg()
                                .data(include_bytes!("icons/link.svg"))
                                .size(px(15.))
                                .text_color(if active {
                                    tone(0x146fc8)
                                } else {
                                    tone(0x18191c)
                                }),
                        )
                    })
                    .tooltip(move |w, cx| {
                        component::tooltip::Tooltip::new(format!("{}  {}", cmd.label, cmd.shortcut))
                            .build(w, cx)
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, _, w, cx| {
                            w.prevent_default();
                            cx.stop_propagation();
                            v.format(action, w, cx);
                        }),
                    ),
            );
        }
        Some(
            deferred(
                anchored()
                    .anchor(Anchor::BottomCenter)
                    .position(point(pos.x, caret.input_bounds().origin.y - px(8.)))
                    .snap_to_window_with_margin(px(6.))
                    .child(panel),
            )
            .into_any_element(),
        )
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::Messenger;
    use gpui_kit::{TestAppContext, test::TestWindowExt};

    #[test]
    fn toolbar_requires_opt_in_and_selected_text() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.appearance = Default::default();
            v.draft.update(cx, |field, cx| {
                field.set_value("hello", w, cx);
                field.set_selected_range(0..5, cx);
                field.focus(w, cx);
            });
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("format-toolbar-popup").is_none());
            view.update(cx, |v, cx| {
                v.appearance.format_toolbar = true;
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("format-toolbar-popup").is_some());
            view.update(cx, |v, cx| {
                v.draft
                    .update(cx, |field, cx| field.set_selected_range(5..5, cx));
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("format-toolbar-popup").is_none());
        });
    }
}
