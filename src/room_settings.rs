use super::*;
use element_native::{RoomChange, RoomOptions};
use gpui_kit::base::Disableable;

pub(super) struct RoomSettings {
    id: String,
    options: Option<RoomOptions>,
    section: usize,
    confirm_encryption: bool,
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
                        confirm_encryption: false,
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
                    v.change_room(None, w, cx);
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

    fn change_room(&mut self, change: Option<RoomChange>, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), Some(settings)) = (self.session.clone(), self.room_settings.as_mut()) else {
            return;
        };
        let id = settings.id.clone();
        settings.confirm_encryption = false;
        let clear = matches!(
            change,
            Some(RoomChange::AddLocal { .. } | RoomChange::Publish { .. })
        );
        self.run(
            w,
            cx,
            move || s.room_options(id, change),
            move |v, options, w, cx| {
                if let Some(settings) = &mut v.room_settings {
                    settings.options = Some(options);
                }
                if clear {
                    v.address.update(cx, |f, cx| f.set_value("", w, cx));
                }
            },
        );
    }

    pub(super) fn render_room_settings(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Div {
        let settings = self.room_settings.as_ref().unwrap();
        let title = self
            .rooms
            .iter()
            .find(|r| r.id == settings.id)
            .map(|r| r.title.clone())
            .unwrap_or_default();
        let mut page = div()
            .size_full()
            .flex()
            .flex_col()
            .p_5()
            .gap_3()
            .bg(tone(0xf1f5fa))
            .text_color(tone(0x101010))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .children(
                        [
                            tr("Уведомления", "Notifications"),
                            tr("Адреса комнаты", "Room addresses"),
                            tr("Безопасность", "Security"),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, label)| {
                            Button::new(("room-tab", i))
                                .label(label)
                                .when(i == settings.section, |b| b.primary())
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(p) = &mut v.room_settings {
                                        p.section = i;
                                        p.confirm_encryption = false;
                                    }
                                    cx.notify();
                                }))
                        }),
                    )
                    .child(
                        Button::new("reload-room")
                            .ghost()
                            .label(tr("Обновить", "Refresh"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|v, _, w, cx| v.change_room(None, w, cx))),
                    ),
            )
            .children(self.error_banner());
        let mut body = drawer::settings_card(div())
            .flex()
            .flex_col()
            .gap_3()
            .py_4();
        if settings.section == 0 {
            body = body.child(self.room_notification_controls(&settings.id, cx));
        } else if let Some(options) = &settings.options {
            body = body.child(self.room_controls(settings, options, cx));
        } else if self.busy {
            page = page.child(tr("Загрузка…", "Loading…"));
        }
        page.child(
            div()
                .id(("room-scroll", settings.section))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(body),
        )
    }

    fn room_controls(&self, settings: &RoomSettings, o: &RoomOptions, cx: &Context<Self>) -> Div {
        use RoomChange::*;
        let heading = |label: &'static str| {
            div()
                .mt_2()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label)
        };
        let mut index = 0usize;
        let mut action = |label: String, change: RoomChange, selected: bool, allowed: bool| {
            index += 1;
            if matches!(change, Access { .. } | History { .. }) {
                return component::radio::Radio::new(("room-change", index))
                    .label(label)
                    .checked(selected)
                    .disabled(self.busy || !allowed)
                    .on_change(cx.listener(move |v, on: &bool, w, cx| {
                        if *on {
                            v.change_room(Some(change.clone()), w, cx)
                        }
                    }))
                    .into_any_element();
            }
            Button::new(("room-change", index))
                .label(label)
                .when(selected, |b| b.primary())
                .disabled(self.busy || !allowed || selected)
                .on_click(
                    cx.listener(move |v, _, w, cx| v.change_room(Some(change.clone()), w, cx)),
                )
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
                        .items_center()
                        .child(div().flex_1().child(address.clone()))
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
            if let Some(listed) = o.listed {
                form = form.child(action(
                    format!(
                        "{} · {}",
                        if listed {
                            tr("Убрать из каталога", "Unlist from directory")
                        } else {
                            tr("Опубликовать в каталоге", "List in directory")
                        },
                        o.server
                    ),
                    Directory { listed: !listed },
                    false,
                    o.can_address && (listed || o.access == "public"),
                ));
                if !listed && o.access != "public" {
                    form = form.child(tr(
                        "Для публикации откройте доступ всем.",
                        "Allow anyone to join before listing the room.",
                    ));
                }
            } else {
                form = form.child(tr("Каталог недоступен", "Directory unavailable"));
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
                                .items_center()
                                .child(div().flex_1().child(address.clone()))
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
                let address = self.address.read(cx).value().trim().to_owned();
                let ready = !address.is_empty();
                form = form
                    .child(
                        Input::new(&self.address).aria_label(tr("Адрес комнаты", "Room address")),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(action(
                                tr("Добавить локальный", "Add local").into(),
                                AddLocal {
                                    address: address.clone(),
                                },
                                false,
                                ready,
                            ))
                            .child(action(
                                tr("Опубликовать существующий", "Publish existing").into(),
                                Publish { address },
                                false,
                                ready,
                            )),
                    );
            }
            return form;
        }
        form = form.child(heading(tr("Шифрование", "Encryption")));
        if o.encrypted {
            form = form.child(tr(
                "Сквозное шифрование включено.",
                "End-to-end encryption is enabled.",
            ));
        } else if settings.confirm_encryption {
            form = form
                .child(tr(
                    "После включения шифрование нельзя отключить. Продолжить?",
                    "Encryption cannot be turned off once enabled. Continue?",
                ))
                .child(action(
                    tr("Подтвердить включение", "Confirm encryption").into(),
                    EnableEncryption,
                    false,
                    o.can_encrypt,
                ))
                .child(
                    Button::new("cancel-encrypt")
                        .label(tr("Отмена", "Cancel"))
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(p) = &mut v.room_settings {
                                p.confirm_encryption = false;
                            }
                            cx.notify();
                        })),
                );
        } else {
            form = form.child(
                Button::new("enable-encrypt")
                    .label(tr("Включить шифрование", "Enable encryption"))
                    .disabled(self.busy || !o.can_encrypt)
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(p) = &mut v.room_settings {
                            p.confirm_encryption = true;
                        }
                        cx.notify();
                    })),
            );
        }
        form = form.child(heading(tr("Кто может вступить?", "Who can join?")));
        for (rule, label) in [
            ("invite", tr("Только по приглашению", "Invite only")),
            ("public", tr("Любой", "Anyone")),
        ] {
            form = form.child(action(
                label.into(),
                Access { rule: rule.into() },
                o.access == rule,
                o.can_access,
            ));
        }
        if !matches!(o.access.as_str(), "invite" | "public") {
            form = form.child(format!("{} · {}", o.access, o.allowed_spaces.join(", ")));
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
        for (value, label) in [
            ("invited", tr("С момента приглашения", "From invitation")),
            (
                "shared",
                tr("Участники · полная история", "Members · full history"),
            ),
            ("joined", tr("С момента вступления", "From joining")),
            (
                "world_readable",
                tr("Все, включая гостей", "Anyone, including guests"),
            ),
        ] {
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
}
