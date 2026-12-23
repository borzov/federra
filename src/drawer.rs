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
        .text_size(rems(1.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tone(0x172438))
        .child(label)
}

pub(super) fn separator() -> Div {
    div().h(px(1.)).bg(tone(0xe4e9ef))
}

pub(super) fn settings_card(d: Div) -> Div {
    d.bg(tone(0xffffff))
        .border_1()
        .border_color(tone(0xe4e9ef))
        .rounded(px(12.))
        .px_3()
        .py_2()
        .text_size(rems(1.))
}

pub(super) fn settings_sidebar(search: &Entity<InputState>, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .w(px(210.))
        .flex_none()
        .h_full()
        .bg(tone(0xebeef3))
        .border_r_1()
        .border_color(tone(0xe4e9ef))
        .px(px(10.))
        .py_4()
        .gap(px(2.))
        .text_size(rems(1.))
        .child(
            Messenger::settings_search(search, tr("Поиск настроек", "Search settings"), cx)
                .mb(px(11.))
                .bg(tone(0xffffff)),
        )
}

pub(super) fn settings_item(
    id: impl Into<ElementId>,
    icon: &'static [u8],
    label: &'static str,
    color: u32,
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
        .gap_2()
        .px_2()
        .py(px(5.))
        .rounded(px(7.))
        .cursor_pointer()
        .border_1()
        .border_color(rgba(0))
        .focus_visible(|d| d.border_color(tone(if active { 0xffffff } else { 0x2484e8 })))
        .when(active, |d| {
            d.bg(rgb(0x0872df))
                .text_color(rgb(0xffffff))
                .font_weight(FontWeight::MEDIUM)
        })
        .when(!active, |d| d.hover(|d| d.bg(tone(0xeff4f9))))
        .child(
            div()
                .size(px(22.))
                .flex_none()
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(color))
                .child(svg().data(icon).size(px(16.)).text_color(rgb(0xffffff))),
        )
        .child(div().flex_1().min_w_0().child(label))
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
        Self::filter_input(
            w,
            cx,
            tr(
                "Команда или сочетание клавиш",
                "Action or keyboard shortcut",
            ),
        )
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
            .h(px(30.))
            .flex_none()
            .rounded(px(8.))
            .text_size(rems(1.))
            .bg(tone(0xececf0))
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
            tr(
                "Команда или сочетание клавиш",
                "Action or keyboard shortcut",
            ),
            cx,
        ));
        let mut found = false;
        for (group, commands) in [
            (
                tr("Поиск", "Search"),
                &[
                    (
                        tr("Поиск в переписке", "Find messages"),
                        if mac { "⌘F" } else { "Ctrl+F" },
                    ),
                    (
                        tr("Поиск везде", "Search everywhere"),
                        if mac { "⌘⇧F" } else { "Ctrl+Shift+F" },
                    ),
                    (
                        tr("Перейти к поиску", "Focus search"),
                        if mac { "⌘K" } else { "Ctrl+K" },
                    ),
                    (tr("Выбрать результат", "Select a search result"), "↑ / ↓"),
                ][..],
            ),
            (
                tr("Навигация", "Navigation"),
                &[
                    (
                        tr("Новый чат", "New chat"),
                        if mac { "⌘N" } else { "Ctrl+N" },
                    ),
                    (
                        tr("Предыдущий чат", "Previous chat"),
                        if mac { "⌘PgUp" } else { "Ctrl+PgUp" },
                    ),
                    (
                        tr("Следующий чат", "Next chat"),
                        if mac { "⌘PgDn" } else { "Ctrl+PgDn" },
                    ),
                    (
                        tr("Настройки", "Settings"),
                        if mac { "⌘," } else { "Ctrl+," },
                    ),
                    (tr("Назад или закрыть поиск", "Back or close search"), "Esc"),
                ][..],
            ),
            (
                tr("Переписка", "Messages"),
                &[
                    (tr("Правка при пустом вводе", "Edit with empty input"), "↑"),
                    (tr("Отправить сообщение", "Send message"), "Enter"),
                    (
                        tr("Новая строка", "New line"),
                        if mac { "⇧Enter" } else { "Shift+Enter" },
                    ),
                ][..],
            ),
            (
                tr("Фото", "Photos"),
                &[
                    (tr("Листать фото", "Browse photos"), "← / →"),
                    (tr("Фото на весь экран", "Toggle full screen photo"), "F"),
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
                            .min_h(px(36.))
                            .py_1()
                            .when(i > 0, |d| d.border_t_1().border_color(tone(0xe4e9ef)))
                            .child(div().flex_1().min_w_0().child(label))
                            .child(
                                div()
                                    .flex_none()
                                    .px_2()
                                    .py(px(2.))
                                    .min_w(px(28.))
                                    .text_center()
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(tone(0xe6ecf2))
                                    .bg(tone(0xf5f5f7))
                                    .text_size(rems(12. / 13.))
                                    .child(key),
                            )
                    })),
            );
        }
        list.when(!found, |d| {
            d.child(
                div()
                    .py_3()
                    .child(tr("Такой команды нет.", "No matching commands.")),
            )
        })
    }

    pub(super) fn drawer(&self, docked: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let sheet = self.in_settings && self.panel == Panel::Manage;
        let section = if sheet {
            self.manager.from_settings.unwrap_or(Panel::General)
        } else {
            self.panel
        };
        let (title, content) = match section {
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
            Panel::Security => (
                tr("Безопасность", "Security"),
                self.security_panel(cx).into_any_element(),
            ),
            Panel::Shortcuts => (
                tr("Горячие клавиши", "Keyboard shortcuts"),
                self.shortcut_list(cx).into_any_element(),
            ),
            Panel::General => (
                tr("Основные", "General"),
                self.general_panel(cx).into_any_element(),
            ),
            Panel::Account => (
                if self.in_settings {
                    tr("Аккаунт", "Account")
                } else {
                    tr("Настройки", "Settings")
                },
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
            .when(self.in_settings, |d| d.child(self.settings_sections(cx)))
            .occlude()
            .when(!self.in_settings, |d| {
                d.child(
                    div()
                        .id("scrim")
                        .flex_1()
                        .when(!docked, |d| d.bg(rgba(0x0b1c3640)))
                        .on_click(cx.listener(|v, _, w, cx| v.close_drawer(w, cx))),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .h_full()
                    .id("info-panel")
                    .test_support()
                    .map(|d| {
                        if self.in_settings {
                            d.flex_1().min_w_0()
                        } else {
                            d.w(px(WIDTH))
                        }
                    })
                    .max_w_full()
                    .bg(tone(0xffffff))
                    .when(!self.in_settings, |d| d.shadow_lg())
                    .when(self.in_settings, |d| {
                        d.bg(tone(0xf5f5f7)).text_size(rems(1.))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .px_4()
                            .gap_2()
                            .h(px(60.))
                            .when(self.in_settings, |d| d.h(px(54.)).px_5())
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
                                    .when(self.in_settings, |d| d.text_size(rems(15. / 13.)))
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
                                        tr("Закрыть", "Close"),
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
                            .overflow_y_scroll()
                            .px_3()
                            .py_4()
                            .when(self.in_settings, |d| d.px_5().pt_0())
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
                                    .child(content),
                            ),
                    ),
            )
            .when(sheet, |d| d.child(self.profile_sheet(cx)))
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
        let mut sections = if self.in_settings {
            settings_sidebar(&self.search, cx)
        } else {
            div().flex().flex_col()
        };
        let mut found = false;
        for (panel, id, icon, label, keywords) in [
            (
                Panel::General,
                "general",
                &include_bytes!("icons/settings.svg")[..],
                tr("Основные", "General"),
                tr(
                    "профиль язык приложение сообщения текст предпросмотр",
                    "profile language app messages text preview",
                ),
            ),
            (
                Panel::Appearance,
                "appearance",
                include_bytes!("icons/palette.svg"),
                tr("Оформление", "Appearance"),
                tr(
                    "тема фон обои узор цвет шрифт размер текста сообщений интерфейса ширина списка чатов",
                    "theme wallpaper background pattern color font text size messages interface chat list width",
                ),
            ),
            (
                Panel::Notifications,
                "notifications",
                include_bytes!("icons/bell.svg"),
                tr("Уведомления", "Notifications"),
                tr("звук баннер уведомления", "sound alerts banners"),
            ),
            (
                Panel::Security,
                "security",
                include_bytes!("icons/lock-keyhole.svg"),
                tr("Безопасность", "Security"),
                tr(
                    "пин pin код блокировка таймер удаление автоудаление уничтожение лимит попытки",
                    "lock pin timeout erase",
                ),
            ),
            (
                Panel::Shortcuts,
                "shortcuts",
                include_bytes!("icons/keyboard.svg"),
                tr("Горячие клавиши", "Keyboard shortcuts"),
                tr("команды", "commands"),
            ),
            (
                Panel::Account,
                "settings-account",
                &include_bytes!("icons/user.svg")[..],
                tr("Аккаунт", "Account"),
                tr("профиль выйти", "profile sign out"),
            ),
            (
                Panel::Devices,
                "devices",
                include_bytes!("icons/monitor-smartphone.svg"),
                tr("Устройства", "Devices"),
                tr("безопасность", "security"),
            ),
            (
                Panel::Backup,
                "backup",
                include_bytes!("icons/key-round.svg"),
                tr("Резервная копия", "Key backup"),
                tr("безопасность ключей восстановление", "security recovery"),
            ),
        ] {
            if self.in_settings
                && query.is_empty()
                && matches!(panel, Panel::Devices | Panel::Backup)
                || !self.in_settings && matches!(panel, Panel::Account | Panel::General)
                || !label.to_lowercase().contains(&query) && !keywords.contains(&query)
            {
                continue;
            }
            found = true;
            let item = if self.in_settings {
                let active = self.panel == panel
                    || query.is_empty()
                        && panel == Panel::Security
                        && matches!(self.panel, Panel::Devices | Panel::Backup)
                    || self.panel == Panel::Manage && self.manager.from_settings == Some(panel);
                let color = match panel {
                    Panel::General => 0x808995,
                    Panel::Account => 0x26aa78,
                    Panel::Appearance => 0xa357dc,
                    Panel::Notifications => 0xf34c46,
                    Panel::Shortcuts => 0x637185,
                    Panel::Backup => 0xe59a25,
                    _ => 0x2685ee,
                };
                settings_item(id, icon, label, color, active)
            } else {
                if panel == Panel::Appearance {
                    sections = sections.child(heading(tr("Приложение", "Application")));
                }
                if panel == Panel::Devices {
                    sections = sections.child(heading(tr("Безопасность", "Security")));
                }
                row(id, icon, label, false)
            };
            sections = sections.child(
                item.test_support()
                    .on_click(cx.listener(move |v, _, w, cx| v.select_section(panel, w, cx))),
            );
        }
        sections.when(!found, |d| {
            d.child(
                div()
                    .px_2()
                    .text_color(tone(0x536980))
                    .child(tr("Ничего не найдено", "No results")),
            )
        })
    }

    fn general_panel(&self, cx: &Context<Self>) -> Div {
        use component::switch::Switch;
        let label = tr(
            "Показывать текст в списке чатов",
            "Show message previews in chat list",
        );
        let account = self
            .session
            .as_ref()
            .map(|s| s.device_label())
            .unwrap_or_default();
        let (user, device) = account.split_once(" · ").unwrap_or((&account, ""));
        let initial = user
            .trim_start_matches('@')
            .chars()
            .take(1)
            .collect::<String>()
            .to_uppercase();
        let line = || {
            div()
                .flex()
                .gap_2()
                .items_center()
                .justify_between()
                .min_h(px(43.))
        };
        div()
            .flex()
            .flex_col()
            .child(
                settings_card(div()).child(
                    line()
                        .child(self.profile_photo(initial, cx).size(px(42.)).flex_none())
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(user.to_owned()),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(rems(12. / 13.))
                                        .text_color(tone(0x536980))
                                        .child(device.to_owned()),
                                ),
                        )
                        .child(
                            Button::new("edit-profile")
                                .compact()
                                .label(tr("Изменить…", "Edit…"))
                                .on_click(cx.listener(|v, _, w, cx| {
                                    v.manage(element_native::Manage::Profile, String::new(), w, cx)
                                })),
                        ),
                ),
            )
            .child(heading(tr("Приложение", "Application")))
            .child(
                settings_card(div())
                    .py_0()
                    .child(
                        line().child(tr("Язык", "Language")).child(
                            div()
                                .text_color(tone(0x536980))
                                .child(tr("Русский", "English")),
                        ),
                    )
                    .child(separator())
                    .child(
                        line().child(tr("Версия", "Version")).child(
                            div()
                                .text_color(tone(0x536980))
                                .child(env!("CARGO_PKG_VERSION")),
                        ),
                    ),
            )
            .child(heading(tr("Сообщения", "Messages")))
            .child(
                settings_card(div())
                    .py_0()
                    .child(
                        line().child(div().flex_1().min_w_0().child(label)).child(
                            Switch::new("chat-preview")
                                .accessibility_label(label)
                                .checked(!self.appearance.hide_preview)
                                .on_change(cx.listener(|v, on: &bool, w, cx| {
                                    let mut value = v.appearance.clone();
                                    value.hide_preview = !*on;
                                    v.change_appearance(value, w, cx)
                                })),
                        ),
                    )
                    .child(separator())
                    .child(
                        line().child(tr("Клавиши отправки", "Send shortcut")).child(
                            Button::new("show-keys")
                                .compact()
                                .label(tr("Горячие клавиши…", "Shortcuts…"))
                                .on_click(cx.listener(|v, _, w, cx| {
                                    v.select_section(Panel::Shortcuts, w, cx)
                                })),
                        ),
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
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .when(self.in_settings, |d| settings_card(d).px_1().py_1())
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
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(matrix_id(user.to_owned(), cx)),
                                    )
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
                            tr("Изменить профиль", "Edit profile"),
                            false,
                        )
                        .when(self.in_settings, |d| d.min_h(px(38.)).py_1())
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
                        .when(self.in_settings, |d| d.min_h(px(38.)).py_1())
                        .on_click(cx.listener(|v, _, w, cx| v.sign_out(true, w, cx))),
                    )
                    .when(!self.in_settings, |d| d.child(self.settings_sections(cx)))
                    .when(self.in_settings, |d| d.mb_3()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_2()
                    .child(
                        Button::new("logout")
                            .compact()
                            .label(tr("Выйти…", "Sign out…"))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.panel = Panel::Logout;
                                cx.notify();
                            })),
                    )
                    .when(self.desktop.keep_running(), |d| {
                        d.child(
                            Button::new("quit")
                                .compact()
                                .label(tr("Завершить Federra", "Quit Federra"))
                                .on_click(cx.listener(|_, _, _, cx| cx.quit())),
                        )
                    }),
            )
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

#[cfg(test)]
mod tests {
    use super::matches_shortcut;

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
            v.search.update(cx, |f, cx| {
                f.set_value(crate::tr(" ТЕМА ", " THEME "), w, cx)
            });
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
            for id in [
                "theme-choice",
                "font-choice",
                "message-font",
                "width-choice",
            ] {
                let segment = w.find(id).bounds();
                assert!(segment.left() >= area.left() && segment.right() <= area.right());
                assert!(segment.bottom() <= area.bottom());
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
