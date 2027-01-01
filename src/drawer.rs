use super::*;

pub(super) const WIDTH: f32 = 386.;

pub(super) use element_native::matrix_to_url;

pub(super) fn matrix_id(
    text: String,
    copied: bool,
    link_copied: bool,
    cx: &Context<Messenger>,
) -> Div {
    let link = matrix_to_url(&text);
    div()
        .flex()
        .items_center()
        .max_w_full()
        .gap_1()
        .child(div().min_w_0().truncate().child(text.clone()))
        .when(!text.is_empty(), |d| {
            let copy_text = text.clone();
            d.child(
                view::tool(
                    "copy-matrix-id",
                    if copied {
                        include_bytes!("icons/check.svg")
                    } else {
                        include_bytes!("icons/copy.svg")
                    },
                    tr::copy_matrix_id(),
                )
                .when(copied, |b| b.text_color(tone(0x1d8a4e)))
                .on_click(cx.listener(move |v, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                    v.mark_copied(copy_text.clone(), cx);
                })),
            )
            .when_some(link, |d, url| {
                d.child(
                    view::tool(
                        "copy-matrix-link",
                        if link_copied {
                            include_bytes!("icons/check.svg")
                        } else {
                            include_bytes!("icons/link.svg")
                        },
                        tr::copy_link(),
                    )
                    .when(link_copied, |b| b.text_color(tone(0x1d8a4e)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                        v.mark_copied(url.clone(), cx);
                    })),
                )
            })
        })
}

pub(super) fn row(
    id: impl Into<ElementId>,
    icon: &'static [u8],
    label: impl Into<SharedString>,
    danger: bool,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .tab_index(0)
        .flex()
        .items_center()
        .min_h(px(47.))
        .gap_3()
        .px_3()
        .py_2()
        .rounded_lg()
        .cursor_pointer()
        .hover(|d| d.bg(tone(0xeff4f9)))
        .focus_visible(|d| d.bg(tone(0xe6f2ff)))
        .when(danger, |d| d.text_color(tone(0xc43749)))
        .child(
            svg()
                .data(icon)
                .size(px(20.))
                .flex_none()
                .text_color(tone(if danger { 0xc43749 } else { 0x2484e8 })),
        )
        .child(div().flex_1().min_w_0().child(label))
        .when(!danger, |d| {
            d.child(
                svg()
                    .data(include_bytes!("icons/chevron-right.svg"))
                    .size_4()
                    .text_color(tone(0x8496ab)),
            )
        })
}

pub(super) fn heading(label: &'static str) -> Div {
    div()
        .px(px(3.))
        .pt(px(15.))
        .pb(px(7.))
        .text_size(rems(1.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

pub(super) fn separator() -> Div {
    div().h(px(1.)).bg(rgba(if appearance::dark() {
        0xffffff1c
    } else {
        0x00000012
    }))
}

pub(super) fn settings_card(d: Div) -> Div {
    d.bg(rgb(if appearance::dark() {
        0x313237
    } else {
        0xefeff1
    }))
    .rounded(px(14.))
    .px(px(13.))
    .py_2()
    .text_size(rems(1.))
}

pub(super) fn form_group() -> Div {
    settings_card(div()).py_0()
}

pub(super) fn form_row() -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .min_h(px(43.))
        .gap(px(10.))
        .py(px(8.))
}

pub(super) fn form_label(label: impl Into<SharedString>, detail: impl Into<SharedString>) -> Div {
    let detail = detail.into();
    div()
        .min_w_0()
        .flex_1()
        .child(label.into())
        .when(!detail.is_empty(), |d| {
            d.child(
                div()
                    .mt(px(2.))
                    .text_size(rems(12. / 13.))
                    .text_color(tone(0x697383))
                    .child(detail),
            )
        })
}

fn title_area() -> Div {
    title_row(px(55.))
}

pub(super) fn title_row(height: Pixels) -> Div {
    let area = div().flex().items_center().flex_none().h(height).relative();
    #[cfg(target_os = "macos")]
    let area = area.child(
        div()
            .absolute()
            .inset_0()
            .child(component::TitleBar::new().h(height).bg(rgba(0)).border_0()),
    );
    area
}

pub(super) fn settings_sidebar(search: &Entity<InputState>, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .w(px(222.))
        .flex_none()
        .h_full()
        .bg(rgb(if appearance::dark() {
            0x1a1b1e
        } else {
            0xffffff
        }))
        .border_r_1()
        .border_color(appearance::surface_border())
        .px(px(10.))
        .gap(px(2.))
        .text_size(rems(1.))
        .when(cfg!(target_os = "macos"), |d| {
            d.child(
                div()
                    .id("settings-lights")
                    .flex_none()
                    .child(title_area())
                    .mb(px(-2.)),
            )
        })
        .when(!cfg!(target_os = "macos"), |d| d.pt(px(14.)))
        .child(
            Messenger::settings_search(search, tr::search_settings(), cx)
                .mb(px(11.))
                .bg(appearance::subtle_fill()),
        )
}

pub(super) fn settings_list(
    mode: motion::Mode,
    items: Vec<AnyElement>,
    selected: Option<usize>,
) -> Div {
    let bounds = std::rc::Rc::new(std::cell::Cell::new(None));
    let measured = bounds.clone();
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(2.))
        .on_children_prepainted(move |children, _, _| {
            measured.set(selected.and_then(|i| children.get(i + 1).copied()));
        })
        .child(
            canvas(
                |_, _, _| (),
                move |area, _, w, cx| {
                    let Some(mut row) = bounds.get() else { return };
                    // Track local coordinates so scrolling never leaves the highlight behind.
                    let y = row.top() - area.top();
                    row.origin.y = area.top() + px(mode.scalar(w, "section-y", y.into(), 145, cx));
                    row.size.height =
                        px(mode.scalar(w, "section-h", row.size.height.into(), 145, cx));
                    let color = rgb(if appearance::dark() {
                        0x36383e
                    } else {
                        0xe5e6e9
                    });
                    w.paint_quad(fill(row, color).corner_radii(px(10.)));
                },
            )
            .absolute()
            .inset_0(),
        )
        .children(items)
}

pub(super) fn settings_item(
    id: impl Into<ElementId>,
    label: &'static str,
    active: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .aria_selected(active)
        .tab_index(0)
        .flex()
        .items_center()
        .gap(px(10.))
        .px_2()
        .py(px(6.))
        .rounded(px(10.))
        .cursor_pointer()
        .border_1()
        .border_color(rgba(0))
        .focus_visible(|d| d.border_color(tone(0x2484e8)))
        .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
        .when(!active, |d| d.hover(|d| d.bg(appearance::subtle_fill())))
}

pub(super) fn settings_icon(icon: &'static [u8], color: u32) -> Div {
    div()
        .size(px(23.))
        .flex_none()
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgb(color), 0.),
            linear_color_stop(rgb(color).blend(rgba(0x0000001a)), 1.),
        ))
        .child(svg().data(icon).size(px(16.)).text_color(rgb(0xffffff)))
}

pub(super) fn identity(photo: Div, title: &str, detail: &str) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap_2()
        .child(photo.size(px(36.)).text_base().flex_none())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(title.to_owned()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(rems(12. / 13.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(tone(0x697383))
                        .child(detail.to_owned()),
                ),
        )
}

fn matches_shortcut(label: &str, key: &str, query: &str) -> bool {
    let normalize = |text: &str| {
        text.to_lowercase()
            .replace(['+', ' '], "")
            .replace('⌘', "cmd")
            .replace('⇧', "shift")
    };
    label.to_lowercase().contains(&query.to_lowercase())
        || normalize(key).contains(&normalize(query))
}

impl Messenger {
    pub(super) fn shortcut_search(w: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        Self::filter_input(w, cx, tr::action_or_keyboard_shortcut())
    }

    pub(super) fn filter_input(
        w: &mut Window,
        cx: &mut Context<Self>,
        placeholder: &'static str,
    ) -> Entity<InputState> {
        let input = cx.new(|cx| InputState::new(w, cx).placeholder(placeholder));
        cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        input
    }

    fn settings_search(input: &Entity<InputState>, label: &'static str, cx: &App) -> Stateful<Div> {
        div()
            .id(label)
            .track_focus(&input.read(cx).focus_handle(cx))
            .flex()
            .items_center()
            .gap_0()
            .px_2()
            .h(px(31.))
            .flex_none()
            .rounded_full()
            .text_size(rems(1.))
            .bg(tone(0xffffff))
            .border_1()
            .border_color(rgba(0))
            .in_focus(|d| d.border_color(tone(0x2484e8)).bg(tone(0xffffff)))
            .child(
                svg()
                    .data(include_bytes!("icons/search.svg"))
                    .size(px(14.))
                    .flex_none()
                    .text_color(tone(0x536980)),
            )
            .child(
                Input::new(input)
                    .appearance(false)
                    .min_w_0()
                    .flex_1()
                    .text_size(rems(1.))
                    .aria_label(label)
                    .cleanable(true),
            )
    }

    fn shortcut_list(&self, cx: &Context<Self>) -> Div {
        let query = self.shortcut_search.read(cx).value();
        let mac = cfg!(target_os = "macos");
        let mut list = div().text_size(rems(1.)).child(Self::settings_search(
            &self.shortcut_search,
            tr::action_or_keyboard_shortcut(),
            cx,
        ));
        let formatting = format_ui::commands().map(|command| (command.label, command.shortcut));
        let mut found = false;
        for (group, commands) in [
            (
                tr::search_title(),
                &[
                    (
                        tr::find_messages_shortcut(),
                        if mac { "⌘F" } else { "Ctrl+F" },
                    ),
                    (
                        tr::search_everywhere_title(),
                        if mac { "⌘⇧F" } else { "Ctrl+Shift+F" },
                    ),
                    (
                        tr::focus_search_shortcut(),
                        if mac { "⌘K" } else { "Ctrl+K" },
                    ),
                    (tr::select_a_search_result(), "↑ / ↓"),
                ][..],
            ),
            (
                tr::navigation(),
                &[
                    (tr::new_chat_title(), if mac { "⌘N" } else { "Ctrl+N" }),
                    (
                        tr::previous_chat(),
                        if mac {
                            "⌥↑ / ⌘⇞"
                        } else {
                            "Alt+↑ / Ctrl+PgUp"
                        },
                    ),
                    (
                        tr::next_chat(),
                        if mac {
                            "⌥↓ / ⌘⇟"
                        } else {
                            "Alt+↓ / Ctrl+PgDn"
                        },
                    ),
                    (tr::settings_title(), if mac { "⌘," } else { "Ctrl+," }),
                    (tr::lock_now(), if mac { "⌘L" } else { "Ctrl+L" }),
                    (tr::close(), if mac { "⌘W" } else { "Ctrl+W" }),
                    (tr::back_or_close_search(), "Esc"),
                ][..],
            ),
            (
                tr::messages_title(),
                &[
                    (tr::edit_with_empty_input(), "↑"),
                    (
                        tr::send_message(),
                        if self.appearance.modified_enter {
                            if mac { "⌘↩" } else { "Ctrl+Enter" }
                        } else if mac {
                            "↩"
                        } else {
                            "Enter"
                        },
                    ),
                    (
                        tr::new_line(),
                        if self.appearance.modified_enter {
                            if mac { "↩" } else { "Enter" }
                        } else if mac {
                            "⇧↩"
                        } else {
                            "Shift+Enter"
                        },
                    ),
                ][..],
            ),
            (tr::formatting(), &formatting[..]),
            (
                tr::photos(),
                &[
                    (tr::browse_photos(), "← / →"),
                    (tr::toggle_full_screen_photo(), "F"),
                ][..],
            ),
        ] {
            let mut rows = commands
                .iter()
                .filter(|(label, key)| matches_shortcut(label, key, query.trim()))
                .peekable();
            if rows.peek().is_none() {
                continue;
            }
            found = true;
            list = list.child(heading(group)).child(
                div()
                    .when(self.in_settings, settings_card)
                    .when(self.in_settings, |d| d.py_0())
                    .children(rows.enumerate().map(|(i, &(label, key))| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_h(px(43.))
                            .py_1()
                            .when(i > 0, |d| {
                                d.border_t_1().border_color(rgba(if appearance::dark() {
                                    0xffffff1c
                                } else {
                                    0x00000012
                                }))
                            })
                            .child(div().flex_1().min_w_0().child(label))
                            .child(
                                div()
                                    .flex_none()
                                    .px_2()
                                    .py(px(2.))
                                    .min_w(px(28.))
                                    .rounded(px(6.))
                                    .bg(tone(0xeff4f9))
                                    .border_1()
                                    .border_color(appearance::surface_border())
                                    .text_center()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tone(0x18191c))
                                    .text_size(rems(12. / 13.))
                                    .child(key),
                            )
                    })),
            );
        }
        list.when(!found, |d| {
            d.child(div().py_3().child(tr::no_matching_commands()))
        })
    }

    pub(super) fn drawer(
        &self,
        docked: bool,
        windowed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let info = !self.in_settings && self.info_depth() > 0;
        let width = f32::from(w.viewport_size().width);
        let compact = width < view::COMPACT_WIDTH;
        let sidebar = if compact {
            0.
        } else {
            self.appearance.sidebar_width(width)
        };
        let profile_modal = self.in_settings && self.panel == Panel::Manage;
        let account_modal = self.in_settings && matches!(self.panel, Panel::Logout | Panel::Forget);
        let sheet = profile_modal || account_modal;
        let section = if profile_modal {
            self.manager.from_settings.unwrap_or(Panel::General)
        } else if account_modal {
            Panel::Account
        } else {
            self.panel
        };
        let (title, content) = match section {
            Panel::Start => (
                if self.invitation.is_some() {
                    tr::invitation()
                } else if self.creating_group {
                    tr::create_group()
                } else {
                    tr::new_chat_title()
                },
                self.start_panel(cx).into_any_element(),
            ),
            Panel::Manage => (
                self.management_title(),
                self.management_panel(cx).into_any_element(),
            ),
            Panel::Devices => (tr::devices(), self.device_panel(cx).into_any_element()),
            Panel::Backup => (tr::key_backup(), self.account_panel(cx).into_any_element()),
            Panel::Appearance => (
                tr::appearance(),
                self.appearance_panel(w, cx).into_any_element(),
            ),
            Panel::Notifications => (
                tr::notifications_title(),
                self.notice_controls(cx).into_any_element(),
            ),
            Panel::Security => (tr::security(), self.security_panel(cx).into_any_element()),
            Panel::Shortcuts => (
                tr::keyboard_shortcuts(),
                self.shortcut_list(cx).into_any_element(),
            ),
            Panel::General => (tr::general(), self.general_panel(cx).into_any_element()),
            Panel::Account => (
                if self.in_settings {
                    tr::account()
                } else {
                    tr::settings_title()
                },
                self.settings_panel(cx).into_any_element(),
            ),
            _ => unreachable!(),
        };
        if self.in_settings {
            let name = format!("{title} — Federra");
            if w.window_title() != name {
                w.set_window_title(&name);
            }
        }
        div()
            .track_focus(&self.drawer_focus)
            .tab_group()
            .absolute()
            .inset_0()
            .flex()
            // Leave the room list interactive beside a read-only inspector.
            .when(info && self.can_leave_room_info(), |d| d.left(px(sidebar)))
            .overflow_hidden()
            .when(!docked && !info, |d| d.flex_row_reverse())
            .when(self.in_settings, |d| d.child(self.settings_sections(cx)))
            .occlude()
            .when(!self.in_settings, |d| {
                d.child(
                    div()
                        .id("scrim")
                        .flex_1()
                        .when(!docked && !info, |d| d.bg(appearance::scrim()))
                        .on_click(cx.listener(|v, _, w, cx| v.close_drawer(w, cx))),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .h_full()
                    .id("info-panel")
                    .when(!self.in_settings && !info, |d| d.opacity(self.motion.panel))
                    .test_support()
                    .map(|d| {
                        if self.in_settings {
                            d.flex_1().min_w_0()
                        } else if info {
                            let size = if docked { WIDTH } else { width - sidebar };
                            d.flex_none()
                                .w(px(size))
                                .relative()
                                .left(px(size * self.navigation.offset))
                        } else {
                            d.w(px(WIDTH)).relative().left(px(
                                (if docked { 9. } else { -9. }) * (1. - self.motion.panel)
                            ))
                        }
                    })
                    .max_w_full()
                    .bg(tone(0xffffff))
                    .when(!self.in_settings && !docked, |d| d.shadow_lg())
                    .when(!self.in_settings && docked, |d| {
                        d.border_l_1().border_color(tone(0xe6ecf2))
                    })
                    .when(self.in_settings, |d| {
                        d.bg(tone(0xf7f7f8))
                            .text_color(tone(0x18191c))
                            .text_size(rems(1.))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .px_4()
                            .when(windowed && !docked && (!info || compact), |d| {
                                d.pl(view::WINDOW_CONTROLS_INSET)
                            })
                            .gap_2()
                            .h(px(if docked { 54. } else { 60. }))
                            .when(self.in_settings, |d| {
                                d.h(px(57.))
                                    .px(px(18.))
                                    .relative()
                                    .child(div().absolute().inset_0().child(title_area()))
                                    .when(
                                        !sheet
                                            && !(section == Panel::Devices
                                                && self.devices.has_selection()),
                                        |d| d.child(self.settings_navigation(cx)),
                                    )
                            })
                            .flex_none()
                            .when(!self.in_settings, |d| d.border_b_1())
                            .border_color(tone(0xe6ecf2))
                            .when(
                                section == Panel::Manage
                                    || self.panel == Panel::Devices
                                        && (!self.in_settings || self.devices.has_selection())
                                    || !self.in_settings
                                        && matches!(
                                            self.panel,
                                            Panel::Security
                                                | Panel::Shortcuts
                                                | Panel::Notifications
                                                | Panel::Appearance
                                                | Panel::Backup
                                        )
                                    || self.creating_group,
                                |d| {
                                    d.child(
                                        view::tool(
                                            match self.panel {
                                                Panel::Devices => "device-back",
                                                Panel::Backup => "cancel",
                                                _ => "manage-back",
                                            },
                                            include_bytes!("icons/arrow-left.svg"),
                                            tr::back(),
                                        )
                                        .on_click(cx.listener(|v, _, w, cx| v.escape(w, cx))),
                                    )
                                },
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_lg()
                                    .when(self.in_settings, |d| d.text_size(rems(17. / 13.)))
                                    .child(title),
                            )
                            .when(!self.in_settings, |d| {
                                d.child(
                                    view::tool(
                                        if matches!(self.panel, Panel::Manage | Panel::Backup) {
                                            "manage-close"
                                        } else {
                                            "cancel"
                                        },
                                        include_bytes!("icons/x.svg"),
                                        tr::close(),
                                    )
                                    .on_click(cx.listener(|v, _, w, cx| v.close_drawer(w, cx))),
                                )
                            }),
                    )
                    .when(!sheet, |d| d.children(self.error_banner()))
                    .child(
                        div()
                            .id(SharedString::from(format!("drawer-content-{title}")))
                            .flex_1()
                            .min_h_0()
                            .when(self.in_settings, |d| d.max_w(px(760.)))
                            .overflow_y_scroll()
                            .when(section == Panel::Manage, |d| {
                                d.track_scroll(&self.manager.scroll)
                            })
                            .px_3()
                            .py_4()
                            .when(self.in_settings, |d| d.px(px(22.)).pt(px(6.)))
                            .child(
                                div()
                                    .when(
                                        self.in_settings
                                            && !matches!(
                                                section,
                                                Panel::General
                                                    | Panel::Account
                                                    | Panel::Appearance
                                                    | Panel::Notifications
                                                    | Panel::Security
                                                    | Panel::Shortcuts
                                            ),
                                        settings_card,
                                    )
                                    .when(self.in_settings, |d| {
                                        d.opacity(0.45 + 0.55 * self.motion.section)
                                    })
                                    .child(content),
                            ),
                    ),
            )
            .when(profile_modal, |d| d.child(self.profile_sheet(cx)))
            .when(account_modal, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .occlude()
                        .bg(appearance::scrim())
                        .p_4()
                        .tab_group()
                        .child(self.account_panel(cx)),
                )
            })
            .children(self.danger_warning_sheet(cx))
    }

    pub(super) fn close_drawer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        match self.panel {
            Panel::Backup => self.account_back(w, cx),
            Panel::Devices => {
                self.device_back(w, cx);
                self.devices = Default::default();
            }
            _ => {}
        }
        self.manager = Default::default();
        self.creating_group = false;
        self.room_review = None;
        self.invitation = None;
        self.error = None;
        self.panel = Panel::Chats;
        if self.current.is_some() {
            self.composer().update(cx, |field, cx| field.focus(w, cx));
        }
        cx.notify();
    }

    pub(super) fn select_section(&mut self, panel: Panel, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.panel == panel {
            return;
        }
        if self.in_settings {
            let current = self.manager.from_settings.unwrap_or(self.panel);
            self.settings_history.leave(settings::Section::App(current));
        }
        self.show_section(panel, w, cx);
    }

    pub(super) fn show_section(&mut self, panel: Panel, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.panel, Panel::Backup | Panel::Devices | Panel::Manage) {
            self.close_drawer(w, cx);
        }
        self.error = None;
        if panel == Panel::Security || self.panel == Panel::Security {
            self.reset_lock_form(w, cx);
        }
        if panel == Panel::Devices {
            self.panel = Panel::Account;
            return self.list_devices(w, cx);
        }
        self.panel = panel;
        self.drawer_focus.focus(w, cx);
        match panel {
            Panel::Shortcuts => self.shortcut_search.update(cx, |f, cx| {
                f.set_value("", w, cx);
                f.focus(w, cx);
            }),
            Panel::Notifications => self.load_notification_keywords(w, cx),
            Panel::Backup => self.check_backup_status(w, cx),
            _ => {}
        }
        cx.notify();
    }

    fn settings_sections(&self, cx: &Context<Self>) -> Div {
        let query = if self.in_settings {
            self.search.read(cx).value().trim().to_lowercase()
        } else {
            String::new()
        };
        let mut sections = Vec::new();
        let mut selected = None;
        for (panel, id, icon, label, keywords) in [
            (
                Panel::Account,
                "settings-account",
                &include_bytes!("icons/user.svg")[..],
                tr::account(),
                tr::profile_sign_out(),
            ),
            (
                Panel::General,
                "general",
                &include_bytes!("icons/settings.svg")[..],
                tr::general(),
                tr::profile_language_app_messages_text_preview(),
            ),
            (
                Panel::Appearance,
                "appearance",
                include_bytes!("icons/palette.svg"),
                tr::appearance(),
                tr::increase_contrast_animation_readers_receipts_theme_wallpaper(),
            ),
            (
                Panel::Notifications,
                "notifications",
                include_bytes!("icons/bell.svg"),
                tr::notifications_title(),
                tr::sound_alerts_banners(),
            ),
            (
                Panel::Security,
                "security",
                include_bytes!("icons/lock-keyhole.svg"),
                tr::security(),
                tr::lock_pin_timeout_erase(),
            ),
            (
                Panel::Shortcuts,
                "shortcuts",
                include_bytes!("icons/keyboard.svg"),
                tr::keyboard_shortcuts(),
                tr::commands(),
            ),
            (
                Panel::Devices,
                "devices",
                include_bytes!("icons/monitor-smartphone.svg"),
                tr::devices(),
                tr::security_keyword(),
            ),
            (
                Panel::Backup,
                "backup",
                include_bytes!("icons/key-round.svg"),
                tr::key_backup_title(),
                tr::security_recovery(),
            ),
        ] {
            if !self.in_settings && matches!(panel, Panel::Account | Panel::General)
                || !label.to_lowercase().contains(&query)
                    && !keywords.to_lowercase().contains(&query)
            {
                continue;
            }
            let item = if self.in_settings {
                let active = self.panel == panel
                    || self.panel == Panel::Manage && self.manager.from_settings == Some(panel);
                let color = match panel {
                    Panel::General => 0x858c97,
                    Panel::Account => 0x26b586,
                    Panel::Appearance => 0xaa57df,
                    Panel::Notifications => 0xff5148,
                    Panel::Shortcuts => 0x596579,
                    Panel::Devices => 0x5856d6,
                    Panel::Backup => 0xe59a25,
                    _ => 0x308be9,
                };
                if active {
                    selected = Some(sections.len());
                }
                let item = settings_item(id, label, active);
                if panel == Panel::Account {
                    let account = self
                        .session
                        .as_ref()
                        .map(|s| s.device_label())
                        .unwrap_or_default();
                    let user = account.split(" · ").next().unwrap_or_default();
                    let name = self
                        .settings_name
                        .as_deref()
                        .filter(|n| !n.is_empty())
                        .unwrap_or(label);
                    let initial = name.chars().take(1).collect::<String>().to_uppercase();
                    item.mb_2()
                        .child(identity(self.profile_photo(initial, cx), name, user))
                } else {
                    item.child(settings_icon(icon, color))
                        .child(div().flex_1().min_w_0().child(label))
                }
            } else {
                if panel == Panel::Appearance {
                    sections.push(heading(tr::application()).into_any_element());
                }
                if panel == Panel::Devices {
                    sections.push(heading(tr::security()).into_any_element());
                }
                row(id, icon, label, false)
            };
            sections.push(
                item.test_support()
                    .on_click(cx.listener(move |v, _, w, cx| v.select_section(panel, w, cx)))
                    .into_any_element(),
            );
        }
        if sections.is_empty() {
            sections.push(
                div()
                    .px_2()
                    .text_color(tone(0x536980))
                    .child(tr::no_search_results())
                    .into_any_element(),
            );
        }
        if self.in_settings {
            settings_sidebar(&self.search, cx).child(
                div()
                    .id("settings-list")
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(settings_list(self.appearance.motion, sections, selected)),
            )
        } else {
            div().flex().flex_col().children(sections)
        }
    }

    fn general_panel(&self, cx: &Context<Self>) -> Div {
        use component::switch::Switch;
        let label = tr::show_message_previews_in_chat_list();
        let secondary = if cfg!(target_os = "macos") {
            "⌘ Return"
        } else {
            "Ctrl + Enter"
        };
        use appearance::{Preference, preference_menu};
        let languages = appearance::languages();
        let selected = languages
            .iter()
            .position(|(code, _)| *code == self.appearance.language.as_deref())
            .unwrap_or_default();
        let language = preference_menu(
            "language",
            languages.map(|(code, name)| (name, Preference::Language(code.map(str::to_owned)))),
            selected,
        );
        let send = preference_menu(
            "send-with",
            [
                (
                    if cfg!(target_os = "macos") {
                        "Return"
                    } else {
                        "Enter"
                    },
                    Preference::Send(false),
                ),
                (secondary, Preference::Send(true)),
            ],
            self.appearance.modified_enter as usize,
        );
        let preview = Switch::new("chat-preview")
            .color(rgb(0x087aff))
            .accessibility_label(label)
            .checked(!self.appearance.hide_preview)
            .on_change(cx.listener(|v, on: &bool, w, cx| {
                let mut value = v.appearance.clone();
                value.hide_preview = !*on;
                v.change_appearance(value, w, cx)
            }));
        let toolbar_label = tr::show_formatting_toolbar_on_selection();
        let toolbar = Switch::new("format-toolbar")
            .color(rgb(0x087aff))
            .accessibility_label(toolbar_label)
            .checked(self.appearance.format_toolbar)
            .on_change(cx.listener(|v, on: &bool, w, cx| {
                let mut value = v.appearance.clone();
                value.format_toolbar = *on;
                v.change_appearance(value, w, cx)
            }));
        let typing_label = tr::send_typing_indicator();
        let typing_switch = Switch::new("send-typing")
            .color(rgb(0x087aff))
            .accessibility_label(typing_label)
            .checked(self.appearance.send_typing)
            .on_change(cx.listener(|v, on: &bool, w, cx| {
                let mut value = v.appearance.clone();
                value.send_typing = *on;
                v.change_appearance(value, w, cx)
            }));
        let receipts_label = tr::send_public_read_receipts();
        let receipts_switch = Switch::new("public-receipts")
            .color(rgb(0x087aff))
            .accessibility_label(receipts_label)
            .checked(self.appearance.public_receipts)
            .on_change(cx.listener(|v, on: &bool, w, cx| {
                let mut value = v.appearance.clone();
                value.public_receipts = *on;
                v.change_appearance(value, w, cx)
            }));
        let app = form_group()
            .child(
                form_row()
                    .child(img(account::app_icon()).size(px(34.)).rounded(px(8.)))
                    .child(form_label(
                        "Federra",
                        format!("{} {}", tr::version(), env!("CARGO_PKG_VERSION")),
                    )),
            )
            .child(separator())
            .child(form_row().child(tr::language()).child(language));
        #[cfg(target_os = "macos")]
        let app = app.child(separator()).child(
            form_row().child(tr::open_at_login()).child(
                Button::new("login-items")
                    .compact()
                    .label(tr::set_up_in_macos())
                    .on_click(cx.listener(|v, _, _, cx| {
                        if open::that_detached(
                            "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
                        )
                        .is_err()
                        {
                            v.error = Some(ChatError::Storage);
                            cx.notify();
                        }
                    })),
            ),
        );
        div()
            .flex()
            .flex_col()
            .child(heading(tr::application()))
            .child(app)
            .when(self.appearance.language != self.start_language, |d| {
                d.child(
                    div()
                        .pt(px(4.))
                        .px(px(3.))
                        .text_size(rems(12. / 13.))
                        .text_color(tone(0x697383))
                        .child(tr::language_changes_after_restarting_federra()),
                )
            })
            .child(heading(tr::messages()))
            .child(
                form_group()
                    .child(form_row().child(tr::send_with()).child(send))
                    .child(separator())
                    .child(
                        form_row()
                            .child(div().flex_1().min_w_0().child(label))
                            .child(preview),
                    )
                    .child(separator())
                    .child(
                        form_row()
                            .child(div().flex_1().min_w_0().child(toolbar_label))
                            .child(toolbar),
                    )
                    .child(separator())
                    .child(
                        form_row()
                            .child(div().flex_1().min_w_0().child(typing_label))
                            .child(typing_switch),
                    )
                    .child(separator())
                    .child(
                        form_row()
                            .child(div().flex_1().min_w_0().child(receipts_label))
                            .child(receipts_switch),
                    ),
            )
    }

    fn settings_panel(&self, cx: &Context<Self>) -> Div {
        let label = self
            .session
            .as_ref()
            .map(|s| s.device_label())
            .unwrap_or_default();
        let (user, device) = label.split_once(" · ").unwrap_or((&label, ""));
        let initial = user
            .trim_start_matches('@')
            .chars()
            .take(1)
            .collect::<String>()
            .to_uppercase();
        let page = if self.in_settings {
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    form_group().child(
                        form_row().child(tr::my_profile()).child(
                            Button::new("edit-profile")
                                .label(tr::edit_dialog())
                                .on_click(cx.listener(|v, _, w, cx| {
                                    v.manage(element_native::Manage::Profile, String::new(), w, cx)
                                })),
                        ),
                    ),
                )
                .child(
                    form_group()
                        .child(
                            form_row().child(tr::blocked_users()).child(
                                Button::new("blocked-users")
                                    .compact()
                                    .label(tr::open())
                                    .accessibility_label(tr::blocked_users())
                                    .on_click(cx.listener(|v, _, w, cx| {
                                        v.manage(
                                            element_native::Manage::BlockedUsers,
                                            String::new(),
                                            w,
                                            cx,
                                        )
                                    })),
                            ),
                        )
                        .child(separator())
                        .child(
                            form_row().child(tr::privacy_policy()).child(
                                Button::new("account-privacy-policy")
                                    .compact()
                                    .label(tr::open())
                                    .accessibility_label(tr::privacy_policy())
                                    .on_click(|_, _, cx| {
                                        cx.open_url(crate::account::login::PRIVACY_POLICY_URL)
                                    }),
                            ),
                        )
                        .child(separator())
                        .child(
                            form_row().child(tr::terms_of_use()).child(
                                Button::new("account-terms-of-use")
                                    .compact()
                                    .label(tr::open())
                                    .accessibility_label(tr::terms_of_use())
                                    .on_click(|_, _, cx| {
                                        cx.open_url(crate::account::login::TERMS_OF_USE_URL)
                                    }),
                            ),
                        ),
                )
                .child(heading(tr::on_this_computer()))
                .child(
                    form_group()
                        .child(
                            form_row().child(tr::device()).child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(tone(0x697383))
                                    .child(device.to_string()),
                            ),
                        )
                        .child(separator())
                        .child(
                            form_row().child(tr::account()).child(
                                Button::new("switch")
                                    .compact()
                                    .label(tr::switch_or_add())
                                    .on_click(cx.listener(|v, _, w, cx| v.sign_out(true, w, cx))),
                            ),
                        ),
                )
                .pb(px(14.))
        } else {
            div().flex().flex_col().child(
                div()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_3()
                            .py_2()
                            .child(self.profile_photo(initial, cx).size(px(48.)).flex_none())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child(
                                        matrix_id(
                                            user.to_owned(),
                                            self.is_copied(user),
                                            matrix_to_url(user).is_some_and(|u| self.is_copied(&u)),
                                            cx,
                                        ),
                                    ))
                                    .child(
                                        div()
                                            .text_size(rems(12. / 13.))
                                            .text_color(tone(0x567085))
                                            .truncate()
                                            .child(device.to_owned()),
                                    ),
                            ),
                    )
                    .child(div().px_3().child(separator()))
                    .child(
                        row(
                            "profile",
                            include_bytes!("icons/pencil.svg"),
                            tr::edit_profile(),
                            false,
                        )
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.manage(element_native::Manage::Profile, String::new(), w, cx)
                        })),
                    )
                    .child(
                        row(
                            "switch",
                            include_bytes!("icons/users.svg"),
                            tr::switch_or_add_account(),
                            false,
                        )
                        .on_click(cx.listener(|v, _, w, cx| v.sign_out(true, w, cx))),
                    )
                    .child(self.settings_sections(cx)),
            )
        };
        page.child(
            div()
                .flex()
                .flex_wrap()
                .justify_between()
                .gap_2()
                .child(
                    Button::new("logout")
                        .compact()
                        .label(tr::sign_out())
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.panel = Panel::Logout;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("delete-account")
                        .compact()
                        .danger()
                        .label(tr::delete_account())
                        .on_click(cx.listener(|v, _, _, cx| {
                            if v.in_settings {
                                cx.emit(settings::Change::OpenDeletion);
                            } else if !v.busy {
                                v.error = None;
                                v.panel = Panel::DeleteAccount;
                                cx.notify();
                            }
                        })),
                )
                .when(self.desktop.keep_running(), |d| {
                    d.child(
                        Button::new("quit")
                            .compact()
                            .label(tr::quit_federra())
                            .on_click(cx.listener(|_, _, _, cx| cx.quit())),
                    )
                }),
        )
        .when(!self.in_settings, |d| {
            d.child(
                div()
                    .text_center()
                    .pt_3()
                    .text_xs()
                    .text_color(tone(0x718196))
                    .child(concat!("Federra ", env!("CARGO_PKG_VERSION"))),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::matches_shortcut;

    #[test]
    fn matrix_to_url_encodes_room_alias_and_user_ids() {
        assert_eq!(
            super::matrix_to_url("@alice:example.org").as_deref(),
            Some("https://matrix.to/#/@alice:example.org")
        );
        assert_eq!(
            super::matrix_to_url("#general:example.org").as_deref(),
            Some("https://matrix.to/#/%23general:example.org")
        );
        assert_eq!(
            super::matrix_to_url("!room123:example.org").as_deref(),
            Some("https://matrix.to/#/%21room123:example.org")
        );
        assert_eq!(super::matrix_to_url("plain text"), None);
    }

    #[test]
    fn settings_shortcuts_match_action_or_combination() {
        assert!(matches_shortcut("Новый чат", "⌘N", "ЧАТ"));
        assert!(!matches_shortcut("Настройки", "⌘,", "чат"));
        assert!(matches_shortcut("Global search", "⌘⇧F", "cmd+shift+f"));
        assert!(matches_shortcut(
            "Global search",
            "Ctrl+Shift+F",
            "ctrl shift f"
        ));
        assert!(matches_shortcut("Find chats", "⌘K", "⌘ K"));
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod window_tests {
    use super::{Messenger, Panel};
    use gpui_kit::{TestAppContext, test::TestWindowExt};
    #[test]
    fn sidebar_filters_sections_and_leaving_backup_clears_the_key() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.in_settings = true;
            v.preview = true;
            v.panel = Panel::Backup;
            v.recovery.update(cx, |f, cx| f.set_value("fixture", w, cx));
            v.search
                .update(cx, |f, cx| f.set_value(crate::tr::theme_heading(), w, cx));
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("appearance").is_some());
            assert!(w.try_find("notifications").is_none());
            w.click("appearance", cx);
            assert!(view.read(cx).panel == Panel::Appearance);
            assert!(view.read(cx).recovery.read(cx).value().is_empty());
            view.update(cx, |v, cx| {
                v.search.update(cx, |f, cx| f.set_value("", w, cx))
            });
            w.render_frame(cx);
            assert!(w.try_find("theme-choice").is_some());
            assert!(w.try_find("devices").is_some());
            assert!(w.try_find("backup").is_some());
            w.click("notifications", cx);
            assert!(view.read(cx).panel == Panel::Notifications);
        });
    }

    #[test]
    fn shortcut_search_accepts_typing_and_filters_commands() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.in_settings = true;
            v.preview = true;
            v.restored = true;
            v.panel = Panel::Account;
            v.select_section(Panel::Shortcuts, w, cx);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.input("Enter", cx);
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).shortcut_search.read(cx).value().as_ref(),
                "Enter"
            );
        });
    }
    #[test]
    fn settings_choices_fit_the_minimum_window() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.in_settings = true;
            v.preview = true;
            v.panel = Panel::Appearance;
            v
        });
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(640.), gpui_kit::px(440.)));
        cx.update(|w, cx| {
            w.render_frame(cx);
            let area = w.find("info-panel").bounds();
            let incoming = w.find(("bubble", 0usize)).bounds();
            let outgoing = w.find(("bubble", 1usize)).bounds();
            let delivery = w.find(("delivery", 1usize)).bounds();
            assert!(incoming.bottom() < outgoing.top());
            assert!(incoming.left() < outgoing.left() && incoming.right() < outgoing.right());
            assert!(delivery.right() <= outgoing.right() && delivery.bottom() <= outgoing.bottom());
            for i in 0usize..4 {
                let control = w.find(("color-control", i)).bounds();
                assert!(control.left() >= area.left() && control.right() <= area.right());
            }
            for id in [
                "theme-choice",
                "width-choice",
                "font-choice",
                "message-font",
            ] {
                if w.find(id).bounds().bottom() > area.bottom() {
                    w.scroll(
                        "info-panel",
                        gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                            gpui_kit::px(0.),
                            gpui_kit::px(-240.),
                        )),
                        cx,
                    );
                    w.render_frame(cx);
                }
                let segment = w.find(id).bounds();
                assert!(segment.left() >= area.left() && segment.right() <= area.right());
                assert!(
                    segment.top() >= area.top() && segment.bottom() <= area.bottom(),
                    "{id}: {segment:?} {area:?}"
                );
            }
        });
    }

    #[test]
    fn settings_has_its_own_window_and_preserves_chat_draft() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.draft
                .update(cx, |field, cx| field.set_value("draft", w, cx));
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            view.update(cx, |v, cx| v.open_settings(w, cx));
        });
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 2);
        cx.update(|w, cx| {
            view.update(cx, |v, cx| v.open_settings(w, cx));
            view.update(cx, |v, cx| v.open_notification_settings(w, cx));
            let settings = view
                .read(cx)
                .settings_view
                .as_ref()
                .unwrap()
                .upgrade()
                .unwrap();
            assert!(settings.read(cx).panel == Panel::Notifications);
            assert!(view.read(cx).panel == Panel::Chats);
            assert_eq!(view.read(cx).draft.read(cx).value().as_ref(), "draft");
        });
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 2);
        cx.update(|_, cx| {
            view.read(cx)
                .settings_window
                .unwrap()
                .update(cx, |_, w, cx| {
                    w.render_frame(cx);
                    assert!(
                        w.find("appearance").bounds().right()
                            <= w.find("info-panel").bounds().left()
                    );
                    assert!(w.try_find("general").is_some());
                    w.click("settings-account", cx);
                    w.render_frame(cx);
                    assert!(w.try_find("blocked-users").is_some());
                    w.click("settings-back", cx);
                    w.render_frame(cx);
                    assert!(w.try_find("blocked-users").is_none());
                    w.click("settings-next", cx);
                    w.render_frame(cx);
                    assert!(w.try_find("blocked-users").is_some());
                    w.click("general", cx);
                    w.render_frame(cx);
                    w.click("appearance", cx);
                    w.render_frame(cx);
                    assert!(w.try_find("theme-choice").is_some());
                    assert!(w.try_find("notifications").is_some());
                    w.press("escape", cx);
                    w.render_frame(cx);
                    assert!(w.try_find("appearance").is_some());
                    w.press("escape", cx);
                })
                .unwrap();
        });
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1);
    }
}
