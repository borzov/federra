use super::*;
use component::{
    menu::{DropdownMenu, PopupMenuItem},
    radio::Radio,
    switch::Switch,
};
use drawer::{form_group, form_label, form_row, heading, separator};
use element_native::{RoomChange, RoomOptions, rule_label};
use gpui_kit::base::Disableable;

pub(super) struct RoomSettings {
    id: String,
    options: Option<RoomOptions>,
    pub(super) section: usize,
    pending: Option<RoomChange>,
    adding: bool,
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = messenger, no_json)]
pub(super) struct RoomSettingsMenuAction(RoomChange);

impl Messenger {
    pub(super) fn room_settings_menu_action(
        &mut self,
        action: &RoomSettingsMenuAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.busy {
            self.request_change(action.0.clone(), w, cx);
        }
    }

    pub(super) fn escape_room_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(settings) = &mut self.room_settings else {
            return false;
        };
        if settings.pending.take().is_some() {
            cx.notify();
        } else if settings.adding {
            settings.adding = false;
            cx.notify();
        } else {
            w.remove_window();
        }
        true
    }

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
        if let Some((open_id, handle)) = self.room_settings_window.clone() {
            if open_id == id
                && handle
                    .update(cx, |_, window, _| window.activate_window())
                    .is_ok()
            {
                return;
            }
            let _ = handle.update(cx, |_, window, _| window.remove_window());
            self.room_settings_window = None;
        }
        let owner = cx.entity();
        let target_id = id.clone();
        let kind = window_size::Kind::Settings;
        let task = gpui_kit::open_window(kind.options(cx), cx, move |w, cx| {
            w.set_window_title(tr::room_settings());
            cx.new(|cx| {
                kind.observe(w, cx);
                let mut v = Self::new(w, cx);
                v.search = Self::filter_input(w, cx, tr::search_settings());
                v.address = Self::filter_input(w, cx, tr::name_or_alias_server());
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
                let Ok((window, child)) = opened else {
                    v.error = Some(ChatError::Storage);
                    cx.notify();
                    return;
                };
                v.room_settings_window = Some((target_id.clone(), window));
                cx.observe_release_in(&child, w, move |v, _, _, _| {
                    if v.room_settings_window
                        .as_ref()
                        .is_some_and(|(_, h)| *h == window)
                    {
                        v.room_settings_window = None;
                    }
                })
                .detach();
                cx.subscribe_in(
                    &child,
                    w,
                    |v, _, change: &settings::Change, w, cx| match change {
                        settings::Change::OpenNotifications => v.open_notification_settings(w, cx),
                        settings::Change::RefreshRooms => v.refresh(w, cx),
                        _ => {}
                    },
                )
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
        let sections: [(&str, &[u8], u32, &[&str]); 5] = [
            (
                tr::overview(),
                include_bytes!("icons/users.svg"),
                0x858c97,
                &[
                    "описание название фото избранное description name photo favorites",
                    tr::description(),
                    tr::name(),
                    tr::photo(),
                    tr::favorite(),
                ],
            ),
            (
                tr::addresses(),
                include_bytes!("icons/link.svg"),
                0xaa57df,
                &[
                    "ссылка каталог публикация alias link directory publish",
                    tr::copy_link(),
                    tr::list_in_directory(),
                    tr::publication(),
                    tr::publish(),
                    tr::name_or_alias_server(),
                ],
            ),
            (
                tr::security(),
                include_bytes!("icons/lock-keyhole.svg"),
                0xff5148,
                &[
                    "доступ шифрование история вступление пространства запрос access encryption history join spaces knock",
                    tr::access(),
                    tr::end_to_end_encryption(),
                    tr::who_can_read_history(),
                    tr::who_can_join(),
                    tr::space_members(),
                ],
            ),
            (
                tr::permissions(),
                include_bytes!("icons/key-round.svg"),
                0xd78b28,
                &[
                    "роли редактирование права roles edit permissions",
                    tr::members_and_roles(),
                    tr::edit_room(),
                    tr::editing(),
                ],
            ),
            (
                tr::notifications_title(),
                include_bytes!("icons/bell.svg"),
                0x308be9,
                &["звук sound", tr::sound_alerts_banners(), tr::custom_sound()],
            ),
        ];
        let title = format!("{} — {}", sections[settings.section].0, chat.title);
        if w.window_title() != title {
            w.set_window_title(&title);
        }
        let query = self.search.read(cx).value().trim().to_lowercase();
        let kind = if chat.space {
            tr::space()
        } else if chat.direct {
            tr::direct_chat()
        } else {
            tr::group()
        };
        let mut sidebar = Vec::new();
        let mut selected = None;
        for (i, (label, icon, color, tags)) in sections.into_iter().enumerate() {
            if label.to_lowercase().contains(&query)
                || tags.iter().any(|tag| tag.to_lowercase().contains(&query))
                || (i == 0 && chat.title.to_lowercase().contains(&query))
            {
                if settings.section == i {
                    selected = Some(sidebar.len());
                }
                let item = drawer::settings_item(("room-tab", i), label, settings.section == i)
                    .test_support()
                    .on_click(cx.listener(move |v, _, _, cx| v.select_room_section(i, cx)));
                sidebar.push(
                    if i == 0 {
                        item.mb_2().child(drawer::identity(
                            self.avatar(chat, 36., cx),
                            &chat.title,
                            kind,
                        ))
                    } else {
                        item.child(drawer::settings_icon(icon, color))
                            .child(div().flex_1().min_w_0().child(label))
                    }
                    .into_any_element(),
                );
            }
        }
        if sidebar.is_empty() {
            sidebar.push(div().child(tr::no_search_results()).into_any_element());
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
            let favourite_label = tr::favorite();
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
                                            .label(tr::edit_dialog())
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
                                tr::description(),
                                chat.topic
                                    .clone()
                                    .filter(|t| !t.is_empty())
                                    .unwrap_or_else(|| tr::no_description().into()),
                            )),
                        ),
                )
                .child(heading(tr::for_me()))
                .child(
                    form_group().child(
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
                                        |v, _, w, cx| {
                                            v.refresh(w, cx);
                                            cx.emit(settings::Change::RefreshRooms);
                                        },
                                    );
                                })),
                        ),
                    ),
                );
        } else if settings.section == 4 {
            body = body.child(self.room_notification_controls(&settings.id, cx));
        } else if let Some(options) = &settings.options {
            body = body.child(self.room_controls(settings, options, chat, cx));
        } else if self.busy {
            body = body.child(tr::loading());
        }
        div()
            .size_full()
            .flex()
            .relative()
            .bg(tone(0xf7f7f8))
            .text_color(tone(0x101010))
            .child(
                drawer::settings_sidebar(&self.search, cx).child(
                    div()
                        .id("room-sections")
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(drawer::settings_list(
                            self.appearance.motion,
                            sidebar,
                            selected,
                        )),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .pb_4()
                    .child(
                        drawer::title_row(px(57.))
                            .px(px(18.))
                            .gap_2()
                            .child(self.settings_navigation(cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(rems(17. / 13.))
                                    .child(sections[settings.section].0),
                            )
                            .child(
                                view::tool(
                                    "reload-room",
                                    include_bytes!("icons/refresh-cw.svg"),
                                    tr::refresh(),
                                )
                                .rounded_full()
                                .size(px(32.))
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
                                settings.section
                                    + sections.len() * usize::from(settings.pending.is_some()),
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
        if let Some(p) = &self.room_settings
            && p.section != section
        {
            self.settings_history
                .leave(settings::Section::Room(p.section));
        }
        self.show_room_section(section, cx);
    }

    pub(super) fn show_room_section(&mut self, section: usize, cx: &mut Context<Self>) {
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
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("cancel-change")
                                .disabled(self.busy)
                                .label(tr::cancel())
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.select_room_section(section, cx)
                                })),
                        )
                        .child(
                            Button::new("confirm-change")
                                .disabled(self.busy)
                                .when(
                                    matches!(change, RemoveLocal { .. } | Unpublish { .. }),
                                    |b| b.danger(),
                                )
                                .when(
                                    !matches!(change, RemoveLocal { .. } | Unpublish { .. }),
                                    |b| b.primary(),
                                )
                                .label(label)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.change_room(Some(change.clone()), None, w, cx)
                                })),
                        ),
                );
        }
        let menu = |id: ElementId,
                    label: String,
                    choices: Vec<(String, RoomChange, bool)>|
         -> AnyElement {
            let owner = cx.weak_entity();
            let trigger = Button::new(id)
                .compact()
                .label(format!("{label} ▾"))
                .disabled(self.busy);
            if cfg!(all(target_os = "macos", not(test))) {
                return trigger
                    .on_click(move |event, w, cx| {
                        let mut native = component::native_menu::NativeMenu::new();
                        for (i, (title, change, current)) in choices.iter().enumerate() {
                            if matches!(change, RemoveLocal { .. }) && i > 0 {
                                native = native.separator();
                            }
                            let action = Box::new(RoomSettingsMenuAction(change.clone()));
                            native = native.menu_with_disabled(title.clone(), *current, action);
                        }
                        native.show(event.position(), w, cx);
                    })
                    .into_any_element();
            }
            trigger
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
                .into_any_element()
        };
        let mut form = div().flex().flex_col();
        let denied = tr::you_don_t_have_permission_to_change();
        if settings.section == 1 {
            let mut local_group = form_group();
            let local = o.local.as_deref().unwrap_or_default();
            if local.is_empty() {
                let message = if o.local.is_none() {
                    tr::list_unavailable()
                } else {
                    tr::no_local_addresses()
                };
                local_group =
                    local_group.child(form_row().child(form_label(message, o.server.clone())));
            }
            for (i, address) in local.iter().enumerate() {
                let published = o.main.as_ref() == Some(address) || o.public.contains(address);
                let mut row = form_row().child(form_label(
                    address.clone(),
                    format!("{} {}", tr::server_label(), o.server),
                ));
                if published {
                    row = row.child(tr::published());
                } else if o.can_address {
                    row = row.child(menu(
                        ("local-actions", i).into(),
                        tr::actions().into(),
                        vec![
                            (
                                tr::publish().into(),
                                Publish {
                                    address: address.clone(),
                                },
                                false,
                            ),
                            (
                                tr::remove_dialog().into(),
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
                    .child(heading(tr::local_addresses()))
                    .when(o.can_address, |d| {
                        d.child(
                            Button::new("add-address")
                                .compact()
                                .ghost()
                                .label(if settings.adding {
                                    tr::cancel()
                                } else {
                                    tr::add()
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
                        .child(Input::new(&self.address).aria_label(tr::room_address()))
                        .child(
                            div().flex().flex_wrap().gap_2().children(
                                [tr::add_local(), tr::publish_existing()]
                                    .into_iter()
                                    .enumerate()
                                    .map(|(i, label)| {
                                        Button::new(("submit-alias", i))
                                            .compact()
                                            .label(label)
                                            .disabled(self.busy || !ready)
                                            .on_click(cx.listener(move |v, _, w, cx| {
                                                let submitted =
                                                    v.address.read(cx).value().to_string();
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
            let main = tr::main_address();
            let mut publication = form_group();
            if o.main.is_none() {
                publication = publication.child(form_row().child(form_label(main, tr::none())));
            }
            for (i, address) in o.main.iter().chain(&o.public).enumerate() {
                let primary = o.main.as_ref() == Some(address);
                let mut row = form_row().child(form_label(
                    if primary {
                        main
                    } else {
                        tr::published_address()
                    },
                    address.clone(),
                ));
                if o.can_address {
                    row = row.child(menu(
                        ("public-actions", i).into(),
                        tr::actions().into(),
                        vec![
                            (
                                (if primary {
                                    tr::clear_main()
                                } else {
                                    tr::set_as_main()
                                })
                                .into(),
                                Main {
                                    address: (!primary).then(|| address.clone()),
                                },
                                false,
                            ),
                            (
                                tr::unpublish().into(),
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
            let share_target = o
                .main
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&settings.id);
            if let Some(share_url) = drawer::matrix_to_url(share_target) {
                let copied = self.is_copied(&share_url);
                publication = publication.child(separator()).child(
                    form_row()
                        .child(form_label(tr::copy_link(), share_url.clone()))
                        .child(
                            Button::new("copy-room-link")
                                .compact()
                                .label(if copied {
                                    format!("✓ {}", tr::copy_link())
                                } else {
                                    tr::copy_link().to_owned()
                                })
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        share_url.clone(),
                                    ));
                                    v.mark_copied(share_url.clone(), cx);
                                })),
                        ),
                );
            }
            let directory = tr::list_in_directory();
            let detail = match o.listed {
                None => tr::directory_unavailable(),
                Some(_) if !o.can_address => denied,
                Some(false) if o.access != "public" => {
                    tr::allow_anyone_to_join_before_listing_the()
                }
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
            return form.child(heading(tr::publication())).child(publication);
        }
        if settings.section == 3 {
            let rights = self.manager.rights;
            let editable = self.can_edit_group(chat);
            let mut allowed = vec![];
            if editable && rights.name {
                allowed.push(tr::name());
            }
            if editable && rights.topic {
                allowed.push(tr::description());
            }
            if editable && rights.avatar {
                allowed.push(tr::photo());
            }
            let mut rows = form_group().child(form_row().child(tr::edit_room()).child(
                if allowed.is_empty() {
                    tr::view_only().into()
                } else {
                    allowed.join(", ")
                },
            ));
            for (name, can) in [
                (tr::addresses(), o.can_address),
                (tr::who_can_join(), o.can_access),
                (tr::who_can_read_history(), o.can_history),
            ] {
                rows = rows
                    .child(separator())
                    .child(form_row().child(name).child(if can {
                        tr::editing()
                    } else {
                        tr::view_only()
                    }));
            }
            return form
                .child(heading(tr::permissions()))
                .child(rows.id("room-rights").test_support());
        }

        let public_history = o.history == "world_readable";
        let encryption = tr::end_to_end_encryption();
        let mut encrypted = form_row();
        if o.encrypted {
            encrypted = encrypted
                .child(form_label(
                    encryption,
                    tr::encryption_cannot_be_turned_off_in_this(),
                ))
                .child(tr::on());
        } else if o.can_encrypt {
            encrypted = encrypted.child(encryption).child(
                Button::new("enable-encryption")
                    .compact()
                    .label(tr::enable())
                    .disabled(self.busy || public_history)
                    .on_click(cx.listener(|v, _, w, cx| v.request_change(EnableEncryption, w, cx))),
            );
        } else {
            encrypted = encrypted
                .child(form_label(encryption, denied))
                .child(tr::off_status());
        }

        let note = |text: &'static str| {
            div()
                .px(px(3.))
                .pt(px(5.))
                .text_size(rems(12. / 13.))
                .text_color(tone(0x536980))
                .child(text)
        };
        form = form
            .child(form_group().child(encrypted))
            .when(o.encrypted, |d| d.child(note(tr::room_key_policy())))
            .when(public_history, |d| {
                d.child(note(tr::room_limit_history_first()))
            });

        let choices =
            |id: &'static str, current: &str, values: &[String], editable: bool, history: bool| {
                let mut group = form_group();
                if !editable {
                    return group
                        .child(form_row().child(form_label(rule_label(current).to_owned(), denied)))
                        .into_any_element();
                }
                for (i, value) in values.iter().enumerate() {
                    let change = if history {
                        History {
                            visibility: value.clone(),
                        }
                    } else {
                        Access {
                            rule: value.clone(),
                        }
                    };
                    let selected = current == value;
                    let radio = Radio::new((id, i))
                        .w_full()
                        .py(px(11.))
                        .text_size(rems(1.))
                        .label(rule_label(value).to_owned())
                        .checked(selected)
                        .disabled(self.busy || (!history && public_history))
                        .on_change(cx.listener(move |v, _, w, cx| {
                            if !selected {
                                v.request_change(change.clone(), w, cx);
                            }
                        }));
                    if i > 0 {
                        group = group.child(separator());
                    }
                    group = group.child(radio);
                }
                group.id(id).test_support().into_any_element()
            };
        form = form.child(heading(tr::who_can_join())).child(choices(
            "room-access",
            &o.access,
            &o.access_rules,
            o.can_access,
            false,
        ));

        let mut spaces = o.allowed_spaces.clone();
        if o.can_access && o.can_choose_spaces {
            spaces.extend(
                self.rooms
                    .iter()
                    .filter(|r| {
                        r.space
                            && !r.invited
                            && r.id != settings.id
                            && !o.allowed_spaces.contains(&r.id)
                    })
                    .map(|r| r.id.clone()),
            );
        }
        if !spaces.is_empty() {
            let mut group = form_group()
                .child(form_row().child(form_label(tr::space_members(), tr::room_space_hint())));
            for (i, id) in spaces.into_iter().enumerate() {
                let title = self
                    .rooms
                    .iter()
                    .find(|r| r.id == id)
                    .map_or_else(|| id.clone(), |r| r.title.clone());
                let allowed = o.allowed_spaces.contains(&id);
                group = group.child(separator()).child(
                    form_row()
                        .child(div().flex_1().min_w_0().truncate().child(title.clone()))
                        .child(
                            Switch::new(("room-space", i))
                                .accessibility_label(title)
                                .checked(allowed)
                                .disabled(
                                    self.busy
                                        || public_history
                                        || !o.can_access
                                        || !o.can_choose_spaces,
                                )
                                .on_change(cx.listener(move |v, on: &bool, w, cx| {
                                    v.request_change(
                                        Space {
                                            id: id.clone(),
                                            allowed: *on,
                                        },
                                        w,
                                        cx,
                                    )
                                })),
                        ),
                );
            }
            form = form.child(div().pt_2().child(group));
        }
        form.child(heading(tr::who_can_read_history()))
            .child(choices(
                "room-history",
                &o.history,
                &o.history_rules,
                o.can_history,
                true,
            ))
            .child(note(tr::changes_apply_only_to_new_messages()))
            .when(o.encrypted, |d| {
                d.child(note(
                    tr::device_verification_alone_does_not_guarantee_access(),
                ))
            })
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

fn confirmation(o: &RoomOptions, change: &RoomChange, title: &str) -> (&'static str, String) {
    element_native::room_confirmation(o, change, title).expect("pending room change")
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
                    access_rules: vec!["invite".into(), "restricted".into(), "public".into()],
                    can_choose_spaces: true,
                    history_rules: vec!["invited".into(), "shared".into(), "joined".into()],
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
            assert!(w.try_find("room-rights").is_some());
            w.click("settings-back", cx);
            w.render_frame(cx);
            assert!(w.try_find("add-address").is_some());
            w.click("settings-next", cx);
            w.render_frame(cx);
            assert!(w.try_find("room-rights").is_some());
            w.click(("room-tab", 4usize), cx);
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
                v.search.update(cx, |f, cx| {
                    f.set_value(crate::tr::who_can_read_history(), w, cx)
                });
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
            w.click(("room-access", 0usize), cx);
            w.render_frame(cx);
            let settings = view.read(cx).room_settings.as_ref().unwrap();
            assert_eq!(
                settings.pending,
                Some(Access {
                    rule: "invite".into()
                })
            );
            assert_eq!(settings.options.as_ref().unwrap().access, "restricted");
            w.click("cancel-change", cx);
            w.render_frame(cx);
            assert!(
                view.read(cx)
                    .room_settings
                    .as_ref()
                    .unwrap()
                    .pending
                    .is_none()
            );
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
