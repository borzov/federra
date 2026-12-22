use super::*;

pub(super) const WIDTH: f32 = 386.;

pub(super) fn matrix_id(text: String, cx: &Context<Messenger>) -> Div {
    div()
        .flex()
        .items_center()
        .max_w_full()
        .gap_1()
        .child(div().min_w_0().truncate().child(text.clone()))
        .when(!text.is_empty(), |d| {
            d.child(
                view::tool(
                    "copy-matrix-id",
                    include_bytes!("icons/copy.svg"),
                    tr("Скопировать Matrix ID", "Copy Matrix ID"),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                })),
            )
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
        .px_3()
        .pt_4()
        .pb_1()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tone(0x146fc8))
        .child(label)
}

fn shortcut_list() -> Div {
    let mac = cfg!(target_os = "macos");
    div().px_3().children(
        [
            (
                tr("Поиск в переписке", "Find messages"),
                if mac { "⌘F" } else { "Ctrl+F" },
            ),
            (
                tr("Глобальный поиск", "Global search"),
                if mac { "⌘⇧F" } else { "Ctrl+Shift+F" },
            ),
            (
                tr("Поиск чатов", "Find chats"),
                if mac { "⌘K" } else { "Ctrl+K" },
            ),
            (
                tr("Новый чат", "New chat"),
                if mac { "⌘N" } else { "Ctrl+N" },
            ),
            (
                tr("Настройки", "Settings"),
                if mac { "⌘," } else { "Ctrl+," },
            ),
            (
                tr("Соседний чат", "Previous / next chat"),
                if mac {
                    "⌘PgUp / PgDn"
                } else {
                    "Ctrl+PgUp / PgDn"
                },
            ),
            (tr("Правка при пустом вводе", "Edit with empty input"), "↑"),
            (tr("Выбор чата в поиске", "Select a search result"), "↑ / ↓"),
            (tr("Отправить сообщение", "Send message"), "Enter"),
            (tr("Новая строка", "New line"), "Shift+Enter"),
            (tr("Листать фото", "Browse photos"), "← / →"),
            (tr("Фото на весь экран", "Toggle full screen photo"), "F"),
            (tr("Назад или закрыть поиск", "Back or close search"), "Esc"),
        ]
        .into_iter()
        .map(|(label, key)| {
            div()
                .flex()
                .justify_between()
                .py_3()
                .child(label)
                .child(div().text_color(tone(0x2484e8)).child(key))
        }),
    )
}

impl Messenger {
    pub(super) fn drawer(&self, docked: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, content) = match self.panel {
            Panel::Start => (
                if self.invitation.is_some() {
                    tr("Приглашение", "Invitation")
                } else if self.creating_group {
                    tr("Создать группу", "Create group")
                } else {
                    tr("Новый чат", "New chat")
                },
                self.start_panel(cx).into_any_element(),
            ),
            Panel::Manage => (
                self.management_title(),
                self.management_panel(cx).into_any_element(),
            ),
            Panel::Devices => (
                tr("Устройства", "Devices"),
                self.device_panel(cx).into_any_element(),
            ),
            Panel::Backup => (
                tr("Резервная копия ключей", "Key backup"),
                self.account_panel(cx).into_any_element(),
            ),
            Panel::Appearance => (
                tr("Оформление", "Appearance"),
                self.appearance_panel(cx).into_any_element(),
            ),
            Panel::Notifications => (
                tr("Уведомления", "Notifications"),
                self.notice_controls(cx).into_any_element(),
            ),
            Panel::Shortcuts => (
                tr("Горячие клавиши", "Keyboard shortcuts"),
                shortcut_list().into_any_element(),
            ),
            Panel::Account => (
                tr("Настройки", "Settings"),
                self.settings_panel(cx).into_any_element(),
            ),
            _ => unreachable!(),
        };
        div()
            .track_focus(&self.drawer_focus)
            .tab_group()
            .absolute()
            .inset_0()
            .flex()
            .when(!docked, |d| d.flex_row_reverse())
            .occlude()
            .child(
                div()
                    .id("scrim")
                    .flex_1()
                    .when(!docked, |d| d.bg(rgba(0x0b1c3640)))
                    .on_click(cx.listener(|v, _, w, cx| v.close_drawer(w, cx))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .h_full()
                    .id("info-panel")
                    .test_support()
                    .w(px(WIDTH))
                    .max_w_full()
                    .bg(tone(0xffffff))
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .px_4()
                            .gap_2()
                            .h(px(60.))
                            .flex_none()
                            .border_b_1()
                            .border_color(tone(0xe6ecf2))
                            .when(
                                matches!(
                                    self.panel,
                                    Panel::Manage
                                        | Panel::Shortcuts
                                        | Panel::Notifications
                                        | Panel::Appearance
                                        | Panel::Devices
                                        | Panel::Backup
                                ) || self.creating_group,
                                |d| {
                                    d.child(
                                        view::tool(
                                            match self.panel {
                                                Panel::Devices => "device-back",
                                                Panel::Backup => "cancel",
                                                _ => "manage-back",
                                            },
                                            include_bytes!("icons/arrow-left.svg"),
                                            tr("Назад", "Back"),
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
                                    .child(title),
                            )
                            .child(
                                view::tool(
                                    if matches!(self.panel, Panel::Manage | Panel::Backup) {
                                        "manage-close"
                                    } else {
                                        "cancel"
                                    },
                                    include_bytes!("icons/x.svg"),
                                    tr("Закрыть", "Close"),
                                )
                                .on_click(cx.listener(|v, _, w, cx| v.close_drawer(w, cx))),
                            ),
                    )
                    .children(self.error_banner())
                    .child(
                        div()
                            .id("drawer-content")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px_3()
                            .py_4()
                            .child(content),
                    ),
            )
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
        self.invitation = None;
        self.error = None;
        self.panel = Panel::Chats;
        if self.current.is_some() {
            self.composer().update(cx, |field, cx| field.focus(w, cx));
        }
        cx.notify();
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
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .py_3()
                    .child(self.profile_photo(initial, cx))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .max_w_full()
                            .child(matrix_id(user.to_owned(), cx)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(tone(0x718196))
                            .max_w_full()
                            .truncate()
                            .child(device.to_owned()),
                    ),
            )
            .child(
                row(
                    "profile",
                    include_bytes!("icons/pencil.svg"),
                    tr("Изменить профиль", "Edit profile"),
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
                    tr("Сменить или добавить аккаунт", "Switch or add account"),
                    false,
                )
                .on_click(cx.listener(|v, _, w, cx| v.sign_out(true, w, cx))),
            )
            .child(heading(tr("Приложение", "Application")))
            .child(
                row(
                    "appearance",
                    include_bytes!("icons/palette.svg"),
                    tr("Оформление", "Appearance"),
                    false,
                )
                .test_support()
                .on_click(cx.listener(|v, _, w, cx| {
                    v.panel = Panel::Appearance;
                    v.drawer_focus.focus(w, cx);
                    cx.notify();
                })),
            )
            .child(
                row(
                    "notifications",
                    include_bytes!("icons/bell.svg"),
                    tr("Уведомления", "Notifications"),
                    false,
                )
                .test_support()
                .on_click(cx.listener(|v, _, w, cx| {
                    v.panel = Panel::Notifications;
                    v.drawer_focus.focus(w, cx);
                    cx.notify();
                })),
            )
            .child(
                row(
                    "shortcuts",
                    include_bytes!("icons/keyboard.svg"),
                    tr("Горячие клавиши", "Keyboard shortcuts"),
                    false,
                )
                .test_support()
                .on_click(cx.listener(|v, _, w, cx| {
                    v.panel = Panel::Shortcuts;
                    v.drawer_focus.focus(w, cx);
                    cx.notify();
                })),
            )
            .child(heading(tr("Безопасность", "Security")))
            .child(
                row(
                    "devices",
                    include_bytes!("icons/monitor-smartphone.svg"),
                    tr("Устройства", "Devices"),
                    false,
                )
                .on_click(cx.listener(|v, _, w, cx| v.list_devices(w, cx))),
            )
            .child(
                row(
                    "backup",
                    include_bytes!("icons/key-round.svg"),
                    tr("Резервная копия ключей", "Key backup"),
                    false,
                )
                .test_support()
                .on_click(cx.listener(|v, _, w, cx| {
                    v.panel = Panel::Backup;
                    v.check_backup_status(w, cx);
                    v.recovery.update(cx, |f, cx| f.focus(w, cx));
                    cx.notify();
                })),
            )
            .child(
                row(
                    "logout",
                    include_bytes!("icons/log-out.svg"),
                    tr("Выйти…", "Sign out…"),
                    true,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.panel = Panel::Logout;
                    cx.notify();
                })),
            )
            .when(self.desktop.keep_running(), |d| {
                d.child(
                    row(
                        "quit",
                        include_bytes!("icons/x.svg"),
                        tr("Завершить Federra", "Quit Federra"),
                        false,
                    )
                    .on_click(cx.listener(|_, _, _, cx| cx.quit())),
                )
            })
            .child(
                div()
                    .text_center()
                    .pt_3()
                    .text_xs()
                    .text_color(tone(0x718196))
                    .child(concat!("Federra ", env!("CARGO_PKG_VERSION"))),
            )
    }
}
