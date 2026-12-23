use super::*;
use element_native::{RoomChange, RoomOptions};
use gpui_kit::base::Disableable;

pub(super) struct RoomSettings {
    id: String,
    options: Option<RoomOptions>,
    section: usize,
    pending: Option<RoomChange>,
}

impl Messenger {
    pub(super) fn open_room_settings(
        &mut self,
        id: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.privacy.locked || self.connection == Some(Connection::Expired) || self.busy {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let owner = cx.entity();
        let task =
            gpui_kit::open_window(window_size::Kind::Settings.options(cx), cx, move |w, cx| {
                w.set_window_title(tr("Настройки комнаты", "Room settings"));
                cx.new(|cx| {
                    let mut v = Self::new(w, cx);
                    v.search = Self::filter_input(w, cx, tr("Поиск настроек", "Search settings"));
                    v.address = Self::filter_input(
                        w,
                        cx,
                        tr("Название или #адрес:сервер", "Name or #alias:server"),
                    );
                    let main = owner.read(cx);
                    v.in_settings = true;
                    v.restored = true;
                    v.appearance = main.appearance.clone();
                    v.privacy.activity = main.privacy.activity.clone();
                    v.session = Some(session.clone());
                    v.rooms = main.rooms.clone();
                    v.room_settings = Some(RoomSettings {
                        id: id.clone(),
                        options: None,
                        section: 0,
                        pending: None,
                    });
                    let room_id = id.clone();
                    let valid = move |m: &Messenger| {
                        !m.privacy.locked
                            && m.connection != Some(Connection::Expired)
                            && m.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, &session))
                            && m.rooms.iter().any(|r| r.id == id && !r.invited)
                    };
                    if !valid(main) {
                        w.remove_window();
                        return v;
                    }
                    cx.observe_release_in(&owner, w, |_, _, w, _| w.remove_window())
                        .detach();
                    cx.observe_in(&owner, w, move |child, owner, w, cx| {
                        let main = owner.read(cx);
                        if !valid(main) {
                            w.remove_window();
                            return;
                        }
                        child.rooms.clone_from(&main.rooms);
                        cx.notify();
                    })
                    .detach();
                    v.load_room_sound(&room_id, cx);
                    v.change_room(None, None, w, cx);
                    v
                })
            });
        cx.spawn_in(w, async move |this, cx| {
            if task.await.is_err() {
                let _ = this.update(cx, |v, cx| {
                    v.error = Some(ChatError::Storage);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn change_room(
        &mut self,
        change: Option<RoomChange>,
        submitted: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(s), Some(settings)) = (self.session.clone(), self.room_settings.as_mut()) else {
            return;
        };
        let id = settings.id.clone();
        settings.pending = None;
        self.run(
            w,
            cx,
            move || {
                let rights = change
                    .is_none()
                    .then(|| s.group_permissions(&id).unwrap_or_default());
                Ok((s.room_options(id, change)?, rights))
            },
            move |v, (options, rights), w, cx| {
                if let Some(rights) = rights {
                    v.manager.rights = rights;
                }
                if let Some(settings) = &mut v.room_settings {
                    settings.options = Some(options);
                }
                v.finish_alias(submitted.as_deref(), w, cx);
            },
        );
    }

    fn finish_alias(&self, submitted: Option<&str>, w: &mut Window, cx: &mut Context<Self>) {
        if submitted == Some(self.address.read(cx).value().as_ref()) {
            self.address.update(cx, |f, cx| f.set_value("", w, cx));
        }
    }

    pub(super) fn render_room_settings(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Div {
        let settings = self.room_settings.as_ref().unwrap();
        let Some(chat) = self.rooms.iter().find(|r| r.id == settings.id) else {
            return div();
        };
        let sections: [(&str, &[u8], u32, &str); 4] = [
            (
                tr("Обзор", "Overview"),
                include_bytes!("icons/users.svg"),
                0x858c97,
                "описание название фото избранное description name photo favorites",
            ),
            (
                tr("Адреса", "Addresses"),
                include_bytes!("icons/link.svg"),
                0xaa57df,
                "ссылка каталог публикация alias link directory publish",
            ),
            (
                tr("Доступ", "Access"),
                include_bytes!("icons/lock-keyhole.svg"),
                0xff5148,
                "безопасность шифрование история вступление пространства security encryption history join spaces",
            ),
            (
                tr("Уведомления", "Notifications"),
                include_bytes!("icons/bell.svg"),
                0x308be9,
                "звук sound",
            ),
        ];
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut sidebar = drawer::settings_sidebar(&self.search, cx);
        let mut found = false;
        for (i, (label, icon, color, tags)) in sections.into_iter().enumerate() {
            if label.to_lowercase().contains(&query) || tags.contains(&query) {
                found = true;
                sidebar = sidebar.child(
                    drawer::settings_item(
                        ("room-tab", i),
                        icon,
                        label,
                        color,
                        settings.section == i,
                    )
                    .test_support()
                    .on_click(cx.listener(move |v, _, _, cx| v.select_room_section(i, cx))),
                );
            }
        }
        if !found {
            sidebar = sidebar.child(tr("Ничего не найдено", "No results"));
        }
        let mut body = drawer::settings_card(div())
            .flex()
            .flex_col()
            .gap_3()
            .py_4()
            .w_full()
            .max_w(px(660.));
        if settings.section == 0 {
            let room = chat.clone();
            let id = room.id.clone();
            let favourite = room.favourite;
            body = body
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(self.avatar(chat, 44., cx))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(chat.title.clone()),
                        )
                        .when(self.can_edit_group(chat), |d| {
                            d.child(
                                Button::new("edit-group")
                                    .label(tr("Изменить…", "Edit…"))
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.edit_group(room.clone(), w, cx)
                                    })),
                            )
                        }),
                )
                .child(drawer::separator())
                .child(
                    div().child(tr("Описание", "Description")).child(
                        div().mt_1().text_color(tone(0x536980)).child(
                            chat.topic
                                .clone()
                                .filter(|t| !t.is_empty())
                                .unwrap_or_else(|| tr("Нет описания", "No description").into()),
                        ),
                    ),
                )
                .child(drawer::separator())
                .when_some(settings.options.as_ref(), |d, o| {
                    d.child(
                        drawer::row(
                            "overview-address",
                            include_bytes!("icons/link.svg"),
                            o.main.clone().unwrap_or_else(|| {
                                tr("Настроить адрес…", "Set up address…").to_string()
                            }),
                            false,
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.select_room_section(1, cx))),
                    )
                })
                .child(
                    drawer::row(
                        "room-favourite",
                        include_bytes!("icons/star.svg"),
                        if favourite {
                            tr("Убрать из избранного", "Remove from favorites")
                        } else {
                            tr("В избранное", "Add to favorites")
                        },
                        false,
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        let Some(s) = v.session.clone() else { return };
                        let id = id.clone();
                        v.run(
                            w,
                            cx,
                            move || s.set_favourite(id, !favourite),
                            |v, _, w, cx| v.refresh(w, cx),
                        );
                    })),
                )
                .child(
                    drawer::row(
                        "overview-alerts",
                        include_bytes!("icons/bell.svg"),
                        sections[3].0,
                        false,
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.select_room_section(3, cx))),
                );
        } else if settings.section == 3 {
            body = body.child(self.room_notification_controls(&settings.id, cx));
        } else if let Some(options) = &settings.options {
            body = body.child(self.room_controls(settings, options, &chat.title, cx));
        } else if self.busy {
            body = body.child(tr("Загрузка…", "Loading…"));
        }
        div()
            .size_full()
            .flex()
            .relative()
            .bg(tone(0xf5f5f7))
            .text_color(tone(0x101010))
            .child(sidebar)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .px_5()
                    .pb_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .h(px(54.))
                            .flex_none()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(rems(15. / 13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(sections[settings.section].0),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(tone(0x536980))
                                    .child(chat.title.clone()),
                            )
                            .child(
                                Button::new("reload-room")
                                    .ghost()
                                    .label(tr("Обновить", "Refresh"))
                                    .disabled(self.busy)
                                    .on_click(
                                        cx.listener(|v, _, w, cx| v.change_room(None, None, w, cx)),
                                    ),
                            ),
                    )
                    .children(self.error_banner())
                    .child(
                        div()
                            .id((
                                "room-scroll",
                                settings.section + 4 * usize::from(settings.pending.is_some()),
                            ))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(body),
                    ),
            )
            .children(self.group_editor(cx))
    }

    fn select_room_section(&mut self, section: usize, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.room_settings {
            p.section = section;
            p.pending = None;
            cx.notify();
        }
    }

    fn room_controls(
        &self,
        settings: &RoomSettings,
        o: &RoomOptions,
        title: &str,
        cx: &Context<Self>,
    ) -> Div {
        use RoomChange::*;
        let heading = |label: &'static str| {
            div()
                .mt_2()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label)
        };
        if let Some(change) = &settings.pending {
            let (label, text) = confirmation(o, change, title);
            let section = settings.section;
            let change = change.clone();
            return div()
                .flex()
                .flex_col()
                .gap_3()
                .child(heading(label))
                .child(text)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Button::new("cancel-change")
                                .label(tr("Отмена", "Cancel"))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.select_room_section(section, cx)
                                })),
                        )
                        .child(
                            Button::new("confirm-change")
                                .label(label)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.change_room(Some(change.clone()), None, w, cx)
                                })),
                        ),
                );
        }
        let mut index = 0usize;
        let mut action = |label: String, change: RoomChange, selected: bool, allowed: bool| {
            index += 1;
            if matches!(change, Access { .. } | History { .. }) {
                return component::radio::Radio::new(("room-change", index))
                    .label(label)
                    .checked(selected)
                    .disabled(self.busy || !allowed || selected)
                    .on_change(cx.listener(move |v, on: &bool, w, cx| {
                        if *on {
                            v.request_change(change.clone(), w, cx)
                        }
                    }))
                    .into_any_element();
            }
            Button::new(("room-change", index))
                .label(label)
                .when(selected, |b| b.primary())
                .disabled(self.busy || !allowed || selected)
                .on_click(cx.listener(move |v, _, w, cx| v.request_change(change.clone(), w, cx)))
                .into_any_element()
        };
        let mut form = div().flex().flex_col().gap_2();
        if settings.section == 1 {
            form = form
                .child(heading(tr("Публичные адреса", "Public addresses")))
                .child(tr(
                    "Сначала создайте адрес на своём сервере, затем опубликуйте его в комнате.",
                    "Create an alias on your server before publishing it in the room.",
                ))
                .child(format!(
                    "{} · {}",
                    tr("Главный адрес", "Main address"),
                    o.main.as_deref().unwrap_or(tr("Не задан", "None"))
                ));
            for address in o.main.iter().chain(&o.public) {
                let main = o.main.as_ref() == Some(address);
                form = form.child(
                    div()
                        .flex()
                        .gap_2()
                        .flex_wrap()
                        .child(div().w_full().child(address.clone()))
                        .when(o.can_address, |d| {
                            d.child(action(
                                if main {
                                    tr("Снять основной", "Clear main")
                                } else {
                                    tr("Сделать главным", "Set as main")
                                }
                                .into(),
                                Main {
                                    address: (!main).then(|| address.clone()),
                                },
                                false,
                                true,
                            ))
                            .child(action(
                                tr("Скрыть", "Unpublish").into(),
                                Unpublish {
                                    address: address.clone(),
                                },
                                false,
                                true,
                            ))
                        }),
                );
            }
            form = form
                .child(heading(tr("Локальные адреса", "Local addresses")))
                .child(format!("#…:{}", o.server));
            match &o.local {
                None => form = form.child(tr("Список недоступен", "List unavailable")),
                Some(local) if local.is_empty() => {
                    form = form.child(tr("Нет локальных адресов", "No local addresses"))
                }
                Some(local) => {
                    for address in local {
                        let published =
                            o.main.as_ref() == Some(address) || o.public.contains(address);
                        form = form.child(
                            div()
                                .flex()
                                .gap_2()
                                .flex_wrap()
                                .child(div().w_full().child(address.clone()))
                                .when(o.can_address, |d| {
                                    if published {
                                        d.child(tr("Опубликован", "Published"))
                                    } else {
                                        d.child(action(
                                            tr("Опубликовать", "Publish").into(),
                                            Publish {
                                                address: address.clone(),
                                            },
                                            false,
                                            true,
                                        ))
                                        .child(action(
                                            tr("Удалить", "Remove").into(),
                                            RemoveLocal {
                                                address: address.clone(),
                                            },
                                            false,
                                            true,
                                        ))
                                    }
                                }),
                        );
                    }
                }
            }
            if o.can_address {
                let ready = !self.address.read(cx).value().trim().is_empty();
                form = form
                    .child(
                        Input::new(&self.address).aria_label(tr("Адрес комнаты", "Room address")),
                    )
                    .child(
                        div().flex().flex_wrap().gap_2().children(
                            [
                                tr("Добавить локальный", "Add local"),
                                tr("Опубликовать существующий", "Publish existing"),
                            ]
                            .into_iter()
                            .enumerate()
                            .map(|(i, label)| {
                                Button::new(("submit-alias", i))
                                    .label(label)
                                    .disabled(self.busy || !ready)
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        let submitted = v.address.read(cx).value().to_string();
                                        let address = submitted.trim().to_owned();
                                        let change = if i == 0 {
                                            AddLocal { address }
                                        } else {
                                            Publish { address }
                                        };
                                        v.change_room(Some(change), Some(submitted), w, cx)
                                    }))
                            }),
                        ),
                    );
            }
            form = form.child(heading(tr("Каталог", "Directory")));
            if let Some(listed) = o.listed {
                let status = if listed {
                    tr("Опубликовано", "Listed")
                } else {
                    tr("Не опубликовано", "Not listed")
                };
                form = form.child(format!("{} · {status}", o.server)).child(
                    div().flex().child(action(
                        if listed {
                            tr("Убрать из каталога", "Unlist from directory")
                        } else {
                            tr("Опубликовать в каталоге", "List in directory")
                        }
                        .into(),
                        Directory { listed: !listed },
                        false,
                        o.can_address && (listed || o.access == "public"),
                    )),
                );
                if !listed && o.access != "public" {
                    form = form.child(tr(
                        "Для публикации откройте доступ всем.",
                        "Allow anyone to join before listing the room.",
                    ));
                }
            } else {
                form = form.child(tr("Каталог недоступен", "Directory unavailable"));
            }
            return form;
        }
        form = form.child(heading(tr("Шифрование", "Encryption")));
        if o.encrypted {
            form = form.child(tr(
                "Сквозное шифрование включено.",
                "End-to-end encryption is enabled.",
            ));
        } else {
            form = form.child(action(
                tr("Включить шифрование", "Enable encryption").into(),
                EnableEncryption,
                false,
                o.can_encrypt,
            ));
        }
        form = form.child(heading(tr("Кто может вступить?", "Who can join?")));
        for rule in ["invite", "public"] {
            let label = rule_label(rule);
            form = form.child(action(
                label.into(),
                Access { rule: rule.into() },
                o.access == rule,
                o.can_access,
            ));
        }
        if !matches!(o.access.as_str(), "invite" | "public") {
            form = form.child(format!(
                "{} · {}",
                rule_label(&o.access),
                o.allowed_spaces.join(", ")
            ));
            if !o.allowed_spaces.is_empty() {
                form = form.child(tr(
                    "Выбор общего доступа или входа по приглашению заменит список пространств.",
                    "Choosing public or invite-only access replaces the space list.",
                ));
            }
        }
        for space in self
            .rooms
            .iter()
            .filter(|r| r.space && !r.invited && r.id != settings.id)
        {
            let allowed = o.allowed_spaces.contains(&space.id);
            let label = if allowed {
                tr(
                    "Убрать доступ для участников",
                    "Remove access for members of",
                )
            } else {
                tr(
                    "Разрешить участникам пространства",
                    "Allow members of space",
                )
            };
            form = form.child(action(
                format!("{label} · {}", space.title),
                Space {
                    id: space.id.clone(),
                    allowed: !allowed,
                },
                false,
                o.can_access,
            ));
        }
        form = form
            .child(heading(tr(
                "Кто может читать историю?",
                "Who can read history?",
            )))
            .child(tr(
                "Изменения затронут только новые сообщения.",
                "Changes apply only to new messages.",
            ));
        for value in ["invited", "shared", "joined", "world_readable"] {
            let label = rule_label(value);
            form = form.child(action(
                label.into(),
                History {
                    visibility: value.into(),
                },
                o.history == value,
                o.can_history,
            ));
        }
        form
    }

    fn request_change(&mut self, change: RoomChange, w: &mut Window, cx: &mut Context<Self>) {
        use RoomChange::*;
        match change {
            Access { .. }
            | History { .. }
            | Space { .. }
            | EnableEncryption
            | RemoveLocal { .. } => {
                if let Some(p) = &mut self.room_settings {
                    p.pending = Some(change);
                    cx.notify();
                }
            }
            _ => self.change_room(Some(change), None, w, cx),
        }
    }
}

fn rule_label(rule: &str) -> &str {
    match rule {
        "invite" => tr("Только по приглашению", "Invite only"),
        "public" => tr("Любой", "Anyone"),
        "knock" => tr("По запросу", "By request"),
        "restricted" => tr("Участники пространств", "Space members"),
        "knock_restricted" => tr(
            "По запросу или через пространства",
            "By request or via spaces",
        ),
        "invited" => tr("С момента приглашения", "From invitation"),
        "shared" => tr("Участники · полная история", "Members · full history"),
        "joined" => tr("С момента вступления", "From joining"),
        "world_readable" => tr("Все, включая гостей", "Anyone, including guests"),
        other => other,
    }
}

fn confirmation(o: &RoomOptions, change: &RoomChange, title: &str) -> (&'static str, String) {
    use RoomChange::*;
    let access = tr("Изменить доступ", "Change access");
    let describe = |rule: &str, spaces: &[String]| {
        let label = rule_label(rule);
        if spaces.is_empty() {
            label.to_owned()
        } else {
            format!("{label} · {}", spaces.join(", "))
        }
    };
    let before = describe(&o.access, &o.allowed_spaces);
    match change {
        RemoveLocal { address } => (
            tr("Удалить адрес", "Delete address"),
            format!(
                "{address}\n«{title}»\n{}",
                tr(
                    "Комната останется, но ссылка перестанет открывать её.",
                    "The room will remain, but the link will stop opening it."
                )
            ),
        ),
        EnableEncryption => (
            tr("Включить шифрование", "Enable encryption"),
            tr(
                "После включения шифрование нельзя отключить. Продолжить?",
                "Encryption cannot be turned off once enabled. Continue?",
            )
            .into(),
        ),
        History { visibility } => (
            access,
            format!(
                "{}\n{} → {}\n{}",
                tr("Кто может читать историю?", "Who can read history?"),
                rule_label(&o.history),
                rule_label(visibility),
                tr(
                    "Изменения затронут только новые сообщения.",
                    "Changes apply only to new messages."
                )
            ),
        ),
        Access { rule } => (access, format!("{before} → {}", rule_label(rule))),
        Space { id, allowed } => {
            let mut spaces = o.allowed_spaces.clone();
            if *allowed {
                spaces.push(id.clone());
            } else {
                spaces.retain(|s| s != id);
            }
            let rule = match (spaces.is_empty(), o.access.as_str() == "knock_restricted") {
                (true, true) => "knock",
                (true, false) => "invite",
                (false, true) => "knock_restricted",
                (false, false) => "restricted",
            };
            (access, format!("{before} → {}", describe(rule, &spaces)))
        }
        _ => unreachable!(),
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Messenger, RoomChange, RoomOptions, RoomSettings, confirmation, rule_label};
    #[test]
    fn room_changes_require_confirmation_and_preserve_alias_drafts() {
        use RoomChange::*;
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.search = Messenger::filter_input(w, cx, "Search");
            let room = crate::view::tests::room();
            v.room_settings = Some(RoomSettings {
                id: room.id.clone(),
                options: Some(RoomOptions {
                    server: "example.org".into(),
                    main: None,
                    local: Some(vec!["#team:example.org".into()]),
                    public: vec![],
                    listed: Some(false),
                    encrypted: false,
                    access: "restricted".into(),
                    allowed_spaces: vec!["!space:example.org".into()],
                    history: "joined".into(),
                    can_address: true,
                    can_encrypt: true,
                    can_access: true,
                    can_history: true,
                }),
                section: 1,
                pending: None,
            });
            v.rooms.push(room);
            v
        });
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(640.), gpui_kit::px(440.)));
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click(("room-tab", 0usize), cx);
            w.render_frame(cx);
            assert!(w.try_find("edit-group").is_none());
            view.update(cx, |v, cx| {
                v.manager.rights.topic = true;
                cx.notify();
            });
            w.render_frame(cx);
            w.click("edit-group", cx);
            w.render_frame(cx);
            assert!(view.read(cx).group_editing());
            w.click("cancel-group", cx);
            view.update(cx, |v, cx| {
                v.search.update(cx, |f, cx| f.set_value("история", w, cx));
                v.address.update(cx, |f, cx| f.set_value("draft", w, cx));
                v.finish_alias(None, w, cx);
                v.finish_alias(Some("previous"), w, cx);
                assert_eq!(v.address.read(cx).value().as_ref(), "draft");
                v.finish_alias(Some("draft"), w, cx);
                assert!(v.address.read(cx).value().is_empty());
            });
            w.render_frame(cx);
            assert!(w.try_find(("room-tab", 0usize)).is_none());
            w.click(("room-tab", 2usize), cx);
            assert_eq!(view.read(cx).room_settings.as_ref().unwrap().section, 2);
            for (change, expected) in [
                (
                    RemoveLocal {
                        address: "#team:example.org".into(),
                    },
                    "#team:example.org",
                ),
                (
                    Access {
                        rule: "public".into(),
                    },
                    "!space:example.org",
                ),
                (
                    Space {
                        id: "!space:example.org".into(),
                        allowed: false,
                    },
                    rule_label("invite"),
                ),
                (
                    History {
                        visibility: "world_readable".into(),
                    },
                    rule_label("world_readable"),
                ),
            ] {
                view.update(cx, |v, cx| {
                    v.request_change(change, w, cx);
                    let p = v.room_settings.as_ref().unwrap();
                    let (_, text) = confirmation(
                        p.options.as_ref().unwrap(),
                        p.pending.as_ref().unwrap(),
                        "Room",
                    );
                    assert!(text.contains(expected));
                });
                w.render_frame(cx);
                w.click("cancel-change", cx);
                assert!(
                    view.read(cx)
                        .room_settings
                        .as_ref()
                        .unwrap()
                        .pending
                        .is_none()
                );
            }
        });
    }
}
