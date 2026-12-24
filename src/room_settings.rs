use super::*;
use component::{
    menu::{DropdownMenu, PopupMenuItem},
    switch::Switch,
};
use drawer::{form_group, form_label, form_row, heading, separator};
use element_native::{RoomChange, RoomOptions};
use gpui_kit::base::Disableable;

pub(super) struct RoomSettings {
    id: String,
    options: Option<RoomOptions>,
    section: usize,
    pending: Option<RoomChange>,
    adding: bool,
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
                        adding: false,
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
            let opened = task.await;
            let _ = this.update_in(cx, |v, w, cx| {
                let Ok((_, child)) = opened else {
                    v.error = Some(ChatError::Storage);
                    cx.notify();
                    return;
                };
                cx.subscribe_in(&child, w, |v, _, change: &settings::Change, w, cx| {
                    if matches!(change, settings::Change::OpenNotifications) {
                        v.open_notification_settings(w, cx);
                    }
                })
                .detach();
            });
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

    fn finish_alias(&mut self, submitted: Option<&str>, w: &mut Window, cx: &mut Context<Self>) {
        if submitted == Some(self.address.read(cx).value().as_ref()) {
            self.address.update(cx, |f, cx| f.set_value("", w, cx));
            if let Some(settings) = &mut self.room_settings {
                settings.adding = false;
            }
        }
    }

    pub(super) fn render_room_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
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
        let title = format!("{} — {}", sections[settings.section].0, chat.title);
        if w.window_title() != title {
            w.set_window_title(&title);
        }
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
        let (_, t) =
            self.appearance
                .motion
                .sample(w, "room-section-motion", settings.section, 130, cx);
        let mut body = div()
            .opacity(0.45 + 0.55 * t)
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(660.));
        if settings.section == 0 {
            let room = chat.clone();
            let id = room.id.clone();
            let favourite = room.favourite;
            let kind = if room.space {
                tr("Пространство", "Space")
            } else if room.direct {
                tr("Личный чат", "Direct chat")
            } else {
                tr("Группа", "Group")
            };
            let favourite_label = tr("В избранном", "Favorite");
            body = body
                .child(
                    form_group()
                        .child(
                            form_row()
                                .child(self.avatar(chat, 42., cx))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(chat.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(rems(12. / 13.))
                                                .text_color(tone(0x536980))
                                                .child(kind),
                                        ),
                                )
                                .when(self.can_edit_group(chat), |d| {
                                    d.child(
                                        Button::new("edit-group")
                                            .compact()
                                            .label(tr("Изменить…", "Edit…"))
                                            .disabled(self.busy)
                                            .on_click(cx.listener(move |v, _, w, cx| {
                                                v.edit_group(room.clone(), w, cx)
                                            })),
                                    )
                                }),
                        )
                        .child(separator())
                        .child(
                            form_row().child(form_label(
                                tr("Описание", "Description"),
                                chat.topic
                                    .clone()
                                    .filter(|t| !t.is_empty())
                                    .unwrap_or_else(|| tr("Нет описания", "No description").into()),
                            )),
                        ),
                )
                .child(
                    form_group().child(
                        form_row()
                            .child(form_label(
                                tr("Адрес", "Address"),
                                settings
                                    .options
                                    .as_ref()
                                    .and_then(|o| o.main.clone())
                                    .unwrap_or_else(|| tr("Не указан", "None").into()),
                            ))
                            .child(
                                Button::new("overview-address")
                                    .compact()
                                    .label(tr("Адреса ›", "Addresses ›"))
                                    .on_click(
                                        cx.listener(|v, _, _, cx| v.select_room_section(1, cx)),
                                    ),
                            ),
                    ),
                )
                .child(heading(tr("Для меня", "For me")))
                .child(
                    form_group()
                        .child(
                            form_row().child(favourite_label).child(
                                Switch::new("room-favourite")
                                    .color(rgb(0x087aff))
                                    .accessibility_label(favourite_label)
                                    .checked(favourite)
                                    .disabled(self.busy)
                                    .on_change(cx.listener(move |v, on: &bool, w, cx| {
                                        let Some(s) = v.session.clone() else { return };
                                        let id = id.clone();
                                        let on = *on;
                                        v.run(
                                            w,
                                            cx,
                                            move || s.set_favourite(id, on),
                                            |v, _, w, cx| v.refresh(w, cx),
                                        );
                                    })),
                            ),
                        )
                        .child(separator())
                        .child(
                            form_row().child(sections[3].0).child(
                                Button::new("overview-alerts")
                                    .compact()
                                    .label(tr("Настроить…", "Configure…"))
                                    .on_click(
                                        cx.listener(|v, _, _, cx| v.select_room_section(3, cx)),
                                    ),
                            ),
                        ),
                );
        } else if settings.section == 3 {
            body = body.child(self.room_notification_controls(&settings.id, cx));
        } else if let Some(options) = &settings.options {
            body = body.child(self.room_controls(settings, options, chat, cx));
        } else if self.busy {
            body = body.child(tr("Загрузка…", "Loading…"));
        }
        div()
            .size_full()
            .flex()
            .relative()
            .bg(tone(0xf7f7f8))
            .text_color(tone(0x101010))
            .child(
                sidebar.child(div().flex_1()).child(
                    Button::new("reload-room")
                        .ghost()
                        .compact()
                        .label(tr("Обновить", "Refresh"))
                        .disabled(self.busy)
                        .on_click(cx.listener(|v, _, w, cx| v.change_room(None, None, w, cx))),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .pb_4()
                    .child(drawer::settings_title(format!(
                        "{}  /  {}",
                        chat.title, sections[settings.section].0
                    )))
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
                            .px(px(22.))
                            .pt(px(6.))
                            .child(body),
                    ),
            )
            .children(self.group_editor(cx))
    }

    fn select_room_section(&mut self, section: usize, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.room_settings {
            p.section = section;
            p.adding = false;
            p.pending = None;
            cx.notify();
        }
    }

    fn room_controls(
        &self,
        settings: &RoomSettings,
        o: &RoomOptions,
        chat: &Chat,
        cx: &Context<Self>,
    ) -> Div {
        use RoomChange::*;
        if let Some(change) = &settings.pending {
            let (label, text) = confirmation(o, change, &chat.title);
            let section = settings.section;
            let change = change.clone();
            return form_group()
                .pb_3()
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
                                .when(matches!(change, RemoveLocal { .. }), |b| b.danger())
                                .label(label)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.change_room(Some(change.clone()), None, w, cx)
                                })),
                        ),
                );
        }
        let menu = |id: ElementId, label: String, choices: Vec<(String, RoomChange, bool)>| {
            let owner = cx.weak_entity();
            Button::new(id)
                .compact()
                .label(format!("{label} ▾"))
                .disabled(self.busy)
                .dropdown_menu(move |mut menu, _, _| {
                    menu = menu.scrollable(true).max_h(px(260.));
                    for (i, (title, change, current)) in choices.clone().into_iter().enumerate() {
                        let owner = owner.clone();
                        let item = if matches!(change, RemoveLocal { .. }) {
                            if i > 0 {
                                menu = menu.separator();
                            }
                            PopupMenuItem::new(title).danger()
                        } else {
                            appearance::menu_choice(title)
                        }
                        .when(matches!(change, Access { .. } | History { .. }), |item| {
                            item.checked(current)
                        })
                        .disabled(current)
                        .on_click(move |_, w, cx| {
                            let _ = owner.update(cx, |v, cx| {
                                if !v.busy {
                                    v.request_change(change.clone(), w, cx);
                                }
                            });
                        });
                        menu = menu.item(item);
                    }
                    menu
                })
        };
        let mut form = div().flex().flex_col();
        let denied = tr(
            "У вас нет прав на изменение.",
            "You don’t have permission to change this.",
        );
        if settings.section == 1 {
            let mut local_group = form_group();
            let local = o.local.as_deref().unwrap_or_default();
            if local.is_empty() {
                let message = if o.local.is_none() {
                    tr("Список недоступен", "List unavailable")
                } else {
                    tr("Нет локальных адресов", "No local addresses")
                };
                local_group =
                    local_group.child(form_row().child(form_label(message, o.server.clone())));
            }
            for (i, address) in local.iter().enumerate() {
                let published = o.main.as_ref() == Some(address) || o.public.contains(address);
                let mut row = form_row().child(form_label(
                    address.clone(),
                    format!("{} {}", tr("Сервер", "Server"), o.server),
                ));
                if published {
                    row = row.child(tr("Опубликован", "Published"));
                } else if o.can_address {
                    row = row.child(menu(
                        ("local-actions", i).into(),
                        tr("Действия", "Actions").into(),
                        vec![
                            (
                                tr("Опубликовать", "Publish").into(),
                                Publish {
                                    address: address.clone(),
                                },
                                false,
                            ),
                            (
                                tr("Удалить…", "Remove…").into(),
                                RemoveLocal {
                                    address: address.clone(),
                                },
                                false,
                            ),
                        ],
                    ));
                }
                local_group = local_group.when(i > 0, |d| d.child(separator())).child(row);
            }
            form = form.child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .child(heading(tr("Локальные адреса", "Local addresses")))
                    .when(o.can_address, |d| {
                        d.child(
                            Button::new("add-address")
                                .compact()
                                .ghost()
                                .label(if settings.adding {
                                    tr("Отмена", "Cancel")
                                } else {
                                    tr("Добавить…", "Add…")
                                })
                                .disabled(self.busy)
                                .on_click(cx.listener(|v, _, _, cx| {
                                    if let Some(settings) = &mut v.room_settings {
                                        settings.adding = !settings.adding;
                                        cx.notify();
                                    }
                                })),
                        )
                    }),
            );
            if o.can_address && settings.adding {
                let ready = !self.address.read(cx).value().trim().is_empty();
                form = form.child(
                    form_group()
                        .mb_2()
                        .py_2()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            Input::new(&self.address)
                                .aria_label(tr("Адрес комнаты", "Room address")),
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
                                        .compact()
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
                        ),
                );
            }
            form = form.child(local_group);
            let main = tr("Основной адрес", "Main address");
            let mut publication = form_group();
            if o.main.is_none() {
                publication =
                    publication.child(form_row().child(form_label(main, tr("Не указан", "None"))));
            }
            for (i, address) in o.main.iter().chain(&o.public).enumerate() {
                let primary = o.main.as_ref() == Some(address);
                let mut row = form_row().child(form_label(
                    if primary {
                        main
                    } else {
                        tr("Опубликованный адрес", "Published address")
                    },
                    address.clone(),
                ));
                if o.can_address {
                    row = row.child(menu(
                        ("public-actions", i).into(),
                        tr("Действия", "Actions").into(),
                        vec![
                            (
                                (if primary {
                                    tr("Снять основной", "Clear main")
                                } else {
                                    tr("Сделать основным", "Set as main")
                                })
                                .into(),
                                Main {
                                    address: (!primary).then(|| address.clone()),
                                },
                                false,
                            ),
                            (
                                tr("Скрыть", "Unpublish").into(),
                                Unpublish {
                                    address: address.clone(),
                                },
                                false,
                            ),
                        ],
                    ));
                }
                publication = publication
                    .when(!primary, |d| d.child(separator()))
                    .child(row);
            }
            let directory = tr("Показывать в каталоге", "List in directory");
            let detail = match o.listed {
                None => tr("Каталог недоступен", "Directory unavailable"),
                Some(_) if !o.can_address => denied,
                Some(false) if o.access != "public" => tr(
                    "Для публикации откройте доступ всем.",
                    "Allow anyone to join before listing the room.",
                ),
                _ => &o.server,
            };
            publication = publication.child(separator()).child(
                form_row()
                    .child(form_label(directory, detail.to_owned()))
                    .when_some(o.listed, |d, listed| {
                        d.child(
                            Switch::new("room-listed")
                                .accessibility_label(directory)
                                .checked(listed)
                                .disabled(
                                    self.busy
                                        || !o.can_address
                                        || (!listed && o.access != "public"),
                                )
                                .on_change(cx.listener(|v, on: &bool, w, cx| {
                                    v.request_change(Directory { listed: *on }, w, cx)
                                })),
                        )
                    }),
            );
            return form
                .child(heading(tr("Публикация", "Publication")))
                .child(publication);
        }
        let encryption = tr("Сквозное шифрование", "End-to-end encryption");
        let mut encrypted = form_row();
        if o.encrypted {
            encrypted = encrypted
                .child(form_label(
                    encryption,
                    tr(
                        "Отключить шифрование в этой комнате нельзя.",
                        "Encryption cannot be turned off in this room.",
                    ),
                ))
                .child(tr("Включено", "On"));
        } else if o.can_encrypt {
            encrypted = encrypted.child(encryption).child(
                Button::new("enable-encryption")
                    .compact()
                    .label(tr("Включить…", "Enable…"))
                    .disabled(self.busy)
                    .on_click(cx.listener(|v, _, w, cx| v.request_change(EnableEncryption, w, cx))),
            );
        } else {
            encrypted = encrypted
                .child(form_label(encryption, denied))
                .child(tr("Выключено", "Off"));
        }
        let join = tr("Кто может вступить", "Who can join");
        let mut summary = rule_label(&o.access).to_owned();
        if !o.allowed_spaces.is_empty() {
            summary.push_str(" · ");
            summary.push_str(&o.allowed_spaces.join(", "));
        }
        let mut access = form_row();
        if o.can_access {
            let mut choices = vec![];
            for rule in ["invite", "public"] {
                choices.push((
                    rule_label(rule).into(),
                    Access { rule: rule.into() },
                    o.access == rule,
                ));
            }
            for space in self
                .rooms
                .iter()
                .filter(|r| r.space && !r.invited && r.id != settings.id)
            {
                let allowed = !o.allowed_spaces.contains(&space.id);
                let action = if allowed {
                    tr("Разрешить", "Allow")
                } else {
                    tr("Убрать доступ", "Remove access")
                };
                choices.push((
                    format!("{action} · {}", space.title),
                    Space {
                        id: space.id.clone(),
                        allowed,
                    },
                    false,
                ));
            }
            access = access.child(form_label(join, summary)).child(menu(
                "room-access".into(),
                tr("Изменить…", "Change…").into(),
                choices,
            ));
        } else {
            access = access.child(form_label(join, format!("{summary} · {denied}")));
        }
        let history = tr("История для новых участников", "History for new members");
        let mut history_row = form_row().child(form_label(
            history,
            if o.can_history {
                tr(
                    "Изменения затронут только новые сообщения.",
                    "Changes apply only to new messages.",
                )
            } else {
                denied
            },
        ));
        let current = rule_label(&o.history).to_owned();
        if o.can_history {
            history_row = history_row.child(menu(
                "room-history".into(),
                current,
                ["invited", "shared", "joined", "world_readable"]
                    .into_iter()
                    .map(|value| {
                        (
                            rule_label(value).to_owned(),
                            History {
                                visibility: value.into(),
                            },
                            o.history == value,
                        )
                    })
                    .collect(),
            ));
        } else {
            history_row = history_row.child(current);
        }
        let rights = self.manager.rights;
        let editable = self.can_edit_group(chat);
        let mut allowed = vec![];
        if editable && rights.name {
            allowed.push(tr("Название", "Name"));
        }
        if editable && rights.topic {
            allowed.push(tr("Описание", "Description"));
        }
        if editable && rights.avatar {
            allowed.push(tr("Фото", "Photo"));
        }
        form.child(heading(tr("Конфиденциальность", "Privacy")))
            .child(
                form_group()
                    .child(encrypted)
                    .child(separator())
                    .child(access)
                    .child(separator())
                    .child(history_row),
            )
            .child(heading(tr("Права", "Permissions")))
            .child(
                form_group().child(
                    form_row()
                        .child(tr("Редактирование комнаты", "Edit room"))
                        .child(if allowed.is_empty() {
                            tr("Только просмотр", "View only").into()
                        } else {
                            allowed.join(", ")
                        }),
                ),
            )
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
        "joined" => tr("После вступления", "From joining"),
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
        Access { rule } => {
            let mut transition = format!("{before} → {}", rule_label(rule));
            if !o.allowed_spaces.is_empty() {
                transition.push_str(tr(
                    "\nСписок пространств будет удалён.",
                    "\nThe space list will be removed.",
                ));
            }
            (access, transition)
        }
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
                adding: false,
            });
            v.rooms.push(room);
            v
        });
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(640.), gpui_kit::px(440.)));
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find(("submit-alias", 0usize)).is_none());
            w.click("add-address", cx);
            w.render_frame(cx);
            assert!(w.try_find(("submit-alias", 0usize)).is_some());
            w.click(("room-tab", 3usize), cx);
            w.render_frame(cx);
            assert!(w.try_find("room-alert-mode").is_some());
            assert!(w.try_find("general-notifications").is_some());
            #[cfg(target_os = "macos")]
            {
                assert!(w.try_find("room-sound").is_some());
                assert!(w.try_find("pick-sound").is_none());
            }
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
            w.render_frame(cx);
            assert!(w.try_find("room-access").is_some());
            assert!(w.try_find("room-history").is_some());
            view.update(cx, |v, cx| {
                let options = v.room_settings.as_mut().unwrap().options.as_mut().unwrap();
                options.can_access = false;
                options.can_history = false;
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("room-access").is_none());
            assert!(w.try_find("room-history").is_none());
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
