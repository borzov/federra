use super::*;
use component::date_picker::{DatePicker, DatePickerEvent, DatePickerState};

#[derive(Clone)]
pub(super) struct ChatQuery {
    pub(super) fields: [Entity<InputState>; 2],
    pub(super) date: Entity<DatePickerState>,
    pub(super) authors: Vec<(String, String)>,
    pub(super) selected: usize,
}

impl ChatQuery {
    fn values(&self, cx: &App) -> [SharedString; 3] {
        let [term, author] = self.fields.each_ref().map(|field| field.read(cx).value());
        let date = self
            .date
            .read(cx)
            .date_time()
            .format("%Y-%m-%d")
            .unwrap_or_default();
        [term, author, date]
    }
}

pub(super) struct HistoryFilter {
    author: String,
    day: Option<jiff::civil::Date>,
}

impl HistoryFilter {
    pub(super) fn new(author: &str, date: &str) -> Result<Self, jiff::Error> {
        let date = date.trim();
        Ok(Self {
            author: author.trim().to_owned(),
            day: (!date.is_empty()).then(|| date.parse()).transpose()?,
        })
    }

    pub(super) fn matches(&self, sender: &str, ms: u64) -> bool {
        (self.author.is_empty() || self.author == sender)
            && self
                .day
                .is_none_or(|day| view::local_time(ms).is_some_and(|time| time.date() == day))
    }
}

pub(super) enum ReadingPosition {
    Latest,
    Event(String, Pixels),
}

impl Messenger {
    pub(super) fn return_to_reading(&mut self, cx: &mut Context<Self>) {
        match self.return_to.take() {
            Some(ReadingPosition::Latest) => self.scroll.set_follow_mode(FollowMode::Tail),
            Some(ReadingPosition::Event(id, offset)) => {
                if let Some(i) = self.posts.iter().position(|post| post.id == id) {
                    self.scroll.scroll_to(ListOffset {
                        item_ix: i + usize::from(self.older),
                        offset_in_item: offset,
                    });
                }
            }
            None => {}
        }
        self.close_search();
        cx.notify();
    }

    pub(super) fn close_search(&mut self) {
        self.return_to = None;
        self.archive_task = None;
        self.archive = None;
        self.query = None;
        self.found = None;
        self.no_results = false;
    }

    pub(super) fn reading_position(&self) -> Option<ReadingPosition> {
        let top = self.scroll.logical_scroll_top();
        let header = usize::from(self.older);
        if self.scroll.is_following_tail() {
            Some(ReadingPosition::Latest)
        } else {
            self.posts.get(top.item_ix.saturating_sub(header)).map(|p| {
                ReadingPosition::Event(
                    p.id.clone(),
                    if top.item_ix < header {
                        px(0.)
                    } else {
                        top.offset_in_item
                    },
                )
            })
        }
    }

    fn show_hit(&mut self, hit: element_native::ArchiveHit, cx: &mut Context<Self>) {
        if self.return_to.is_none() {
            self.return_to = self.reading_position();
        }
        self.no_results = false;
        self.found = Some(hit.target.clone());
        if let Some(i) = self.posts.iter().position(|p| p.id == hit.target) {
            self.archive = None;
            self.scroll.scroll_to(ListOffset {
                item_ix: i + usize::from(self.older),
                offset_in_item: px(0.),
            });
        } else {
            self.archive = Some(hit);
        }
        cx.notify();
    }

    pub(super) fn jump_to_event(&mut self, event: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.archive_task = None;
        if self.posts.iter().any(|post| post.id == event) {
            self.show_hit(
                element_native::ArchiveHit {
                    target: event,
                    posts: Vec::new(),
                },
                cx,
            );
            return;
        }
        let Some(timeline) = self.timeline.clone() else {
            return;
        };
        self.run(
            w,
            cx,
            move || timeline.archive_event(event),
            |v, hit, _, cx| v.show_hit(hit, cx),
        );
    }

    pub(super) fn search_posts(&mut self, older: bool, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(input), Some(timeline)) = (self.query.clone(), self.timeline.clone()) else {
            return;
        };
        let values = input.values(cx);
        if values.iter().all(|value| value.trim().is_empty()) {
            return;
        }
        let [term, author, date] = &values;
        let Ok(filter) = HistoryFilter::new(author, date) else {
            return;
        };
        let query = term.to_string();
        let from = self.found.clone();
        if self.archive_task.is_some() {
            return;
        }
        let task = cx.background_spawn(async move {
            timeline.search_filtered(&query, from, older, |p| {
                filter.matches(&p.sender, p.timestamp)
            })
        });
        self.no_results = false;
        self.archive_task = Some(cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |v, _, cx| {
                v.archive_task = None;
                if v.query.as_ref().is_none_or(|q| q.fields != input.fields)
                    || input.values(cx) != values
                {
                    return;
                }
                match result {
                    Ok(Some(hit)) => v.show_hit(hit, cx),
                    Ok(None) => {
                        v.archive = None;
                        v.no_results = true;
                        v.found = None;
                    }
                    Err(e) => v.error = Some(e),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn archive_view(&self, cx: &Context<Self>) -> impl IntoElement {
        let hit = self.archive.as_ref().expect("active archive");
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(if self.global.is_some() {
                Button::new("back-global")
                    .label(tr("К результатам поиска", "Back to search results"))
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.return_to_reading(cx);
                        v.focus_search(w, cx)
                    }))
            } else {
                Button::new("archive-back")
                    .label(crate::tr("Вернуться в чат", "Return to chat"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.return_to_reading(cx);
                    }))
            })
            .child(
                div()
                    .id(format!("archive-context-{}", hit.target))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(hit.posts.iter().map(|p| {
                        self.appearance
                            .message_style(div())
                            .p_3()
                            .mb_1()
                            .bg(tone(if p.id == hit.target {
                                0xffe6a1
                            } else {
                                0xffffff
                            }))
                            .child(
                                div()
                                    .text_size(self.appearance.message_caption())
                                    .text_color(tone(0x14689e))
                                    .child(self.sender_name(&p.sender)),
                            )
                            .child(rich_text::body(
                                p,
                                Some(cx.weak_entity()),
                                self.revealed_spoilers.contains(&p.id),
                            ))
                            .when_some(p.reply_to.clone(), |d, event| {
                                d.child(
                                    Button::new(format!("archive-reply-{}", p.id))
                                        .compact()
                                        .ghost()
                                        .label(crate::tr(
                                            "К исходному сообщению",
                                            "Original message",
                                        ))
                                        .on_click(cx.listener(move |v, _, w, cx| {
                                            v.jump_to_event(event.clone(), w, cx)
                                        })),
                                )
                            })
                    })),
            )
    }

    fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.query.is_some() {
            self.return_to_reading(cx);
            self.focus_composer(window, cx);
        } else {
            self.find_messages(window, cx);
        }
        cx.notify();
    }

    fn reset_matches(&mut self, cx: &mut Context<Self>) {
        self.archive_task = None;
        self.archive = None;
        self.found = None;
        self.no_results = false;
        cx.notify();
    }

    pub(super) fn select_author(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(q) = &mut self.query else { return };
        let Some((_, id)) = q.authors.get(index).cloned() else {
            return;
        };
        q.authors.clear();
        q.fields[1].update(cx, |field, cx| field.set_value(id, w, cx));
        q.fields[0].update(cx, |field, cx| field.focus(w, cx));
        self.reset_matches(cx);
    }

    pub(super) fn find_messages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rooms_only = false;
        if self.query.is_none() {
            let fields = [
                tr("Поиск в этом чате", "Search this chat"),
                tr("Имя или Matrix ID", "Name or Matrix ID"),
            ]
            .map(|placeholder| {
                let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
                cx.subscribe_in(&input, window, |v, field, event: &InputEvent, w, cx| {
                    let Some(q) = &mut v.query else { return };
                    if !q.fields.contains(field) {
                        return;
                    }
                    if let InputEvent::PressEnter { shift, .. } = event {
                        v.search_posts(!shift, w, cx);
                    } else if matches!(event, InputEvent::Change) {
                        q.authors.clear();
                        q.selected = 0;
                        let term = field.read(cx).value().trim().to_lowercase();
                        if *field == q.fields[1]
                            && !term.is_empty()
                            && !v.people.names.contains_key(term.as_str())
                        {
                            q.authors = v
                                .people
                                .names
                                .iter()
                                .filter(|(id, name)| {
                                    name.to_lowercase().contains(&term)
                                        || id.to_lowercase().contains(&term)
                                })
                                .map(|(id, name)| (name.clone(), id.clone()))
                                .collect();
                            q.authors.sort();
                            q.authors.truncate(5);
                        }
                        v.reset_matches(cx);
                    }
                })
                .detach();
                input
            });
            let date = cx
                .new(|cx| DatePickerState::new(window, cx).date_format(tr("%d.%m.%Y", "%m/%d/%Y")));
            cx.subscribe_in(&date, window, |v, field, _: &DatePickerEvent, _, cx| {
                if let Some(q) = &mut v.query
                    && q.date == *field
                {
                    q.authors.clear();
                    v.reset_matches(cx);
                }
            })
            .detach();
            self.query = Some(ChatQuery {
                fields,
                date,
                authors: vec![],
                selected: 0,
            });
        }
        if let Some(q) = &self.query {
            q.fields[0].update(cx, |f, cx| f.focus(window, cx));
        }
        cx.notify();
    }

    pub(super) fn read_options(&self, cx: &Context<Self>) -> impl IntoElement {
        use element_native::ReadVisibility;
        div()
            .id("receipt-options")
            .test_support()
            .absolute()
            .top(px(57.))
            .right_3()
            .w(px(332.))
            .max_w(relative(0.94))
            .occlude()
            .bg(tone(0xffffff))
            .rounded_xl()
            .shadow_lg()
            .p_2()
            .on_mouse_down_out(cx.listener(|v, ev: &MouseDownEvent, w, cx| {
                v.read_target = None;
                cx.notify();
                if ev.button == MouseButton::Left {
                    cx.stop_propagation();
                    w.prevent_default();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .pl_3()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("Отметить прочитанным", "Mark as read")),
                    )
                    .child(
                        view::tool(
                            "cancel-read",
                            include_bytes!("icons/x.svg"),
                            tr("Закрыть", "Close"),
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.read_target = None;
                            cx.notify();
                        })),
                    ),
            )
            .children(
                [
                    (
                        "private-read",
                        include_bytes!("icons/lock-keyhole.svg").as_slice(),
                        tr("Только для меня", "Only for me"),
                        tr(
                            "Отметку видите вы и сервер",
                            "Only you and the server see the receipt",
                        ),
                        ReadVisibility::Private,
                    ),
                    (
                        "public-read",
                        include_bytes!("icons/users.svg").as_slice(),
                        tr("Сообщить участникам", "Notify members"),
                        tr(
                            "Отметку увидят участники чата",
                            "Chat members will see the receipt",
                        ),
                        ReadVisibility::Public,
                    ),
                ]
                .into_iter()
                .map(|(key, icon, label, detail, visibility)| {
                    div()
                        .id(key)
                        .test_support()
                        .tab_index(0)
                        .role(Role::Button)
                        .aria_label(label)
                        .aria_description(detail)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_3()
                        .p_3()
                        .rounded_lg()
                        .hover(|d| d.bg(tone(0xeff4f9)))
                        .focus_visible(|d| d.bg(tone(0xe6f2ff)))
                        .child(
                            svg()
                                .data(icon)
                                .size(px(20.))
                                .flex_none()
                                .text_color(tone(0x146fc8)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label))
                                .child(div().text_xs().text_color(tone(0x536980)).child(detail)),
                        )
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if v.busy {
                                return;
                            }
                            let (Some(s), Some(chat), Some(target)) =
                                (v.session.clone(), &v.current, v.read_target.take())
                            else {
                                return;
                            };
                            let id = chat.id.clone();
                            #[cfg(target_os = "macos")]
                            let tag = v.desktop.settings.tag.clone();
                            v.run(
                                w,
                                cx,
                                move || {
                                    #[cfg(target_os = "macos")]
                                    let before = std::time::SystemTime::now();
                                    s.mark_read(id.clone(), target, visibility)?;
                                    #[cfg(target_os = "macos")]
                                    crate::desktop_notifications::clear_read(&id, &tag, before);
                                    Ok(())
                                },
                                |v, _, w, cx| v.refresh(w, cx),
                            );
                        }))
                }),
            )
    }

    pub(super) fn latest_button(&self, cx: &Context<Self>) -> Button {
        view::tool(
            "latest",
            include_bytes!("icons/chevron-down.svg"),
            tr("К последнему сообщению", "Latest message"),
        )
        .on_click(cx.listener(|v, _, _, cx| {
            v.close_search();
            v.scroll.set_follow_mode(FollowMode::Tail);
            cx.notify();
        }))
    }

    fn room_commands(&self, chat: &Chat) -> AnyElement {
        use toolbar::Command::*;
        let mut items: Vec<toolbar::Item> = vec![
            Some((
                tr("Информация о чате", "Chat information"),
                include_bytes!("icons/users.svg"),
                Info,
            )),
            Some((
                if chat.favourite {
                    tr("Убрать из избранного", "Remove from favorites")
                } else {
                    tr("В избранное", "Add to favorites")
                },
                include_bytes!("icons/star.svg"),
                Favourite(!chat.favourite),
            )),
            Some((
                tr("Уведомления…", "Notifications…"),
                include_bytes!("icons/bell.svg"),
                Alerts,
            )),
        ];
        if chat.unread > 0 && !self.posts.is_empty() {
            items.push(Some((
                tr("Отметить чат прочитанным…", "Mark chat as read…"),
                include_bytes!("icons/check-check.svg"),
                Read,
            )));
        }
        items.push(None);
        items.push(Some((
            tr("Настройки комнаты", "Room settings"),
            include_bytes!("icons/settings.svg"),
            Settings,
        )));
        toolbar::commands(
            view::toolbar_button(
                "room-settings",
                include_bytes!("icons/ellipsis.svg"),
                tr("Действия чата", "Chat actions"),
            ),
            chat.id.clone(),
            Anchor::TopRight,
            items,
        )
    }

    pub(super) fn chat_header(
        &self,
        chat: &Chat,
        width: Pixels,
        lights: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use element_native::Alerts;
        let chat = self.rooms.iter().find(|r| r.id == chat.id).unwrap_or(chat);
        let typing = self
            .session
            .as_ref()
            .filter(|_| self.connection == Some(Connection::Online))
            .and_then(|s| typing_label(&s.typing_users(&chat.id), chat.direct, &self.people.names));

        let open_info = || {
            let room_id = chat.id.clone();
            cx.listener(move |v, _, w, cx| {
                v.manage(
                    element_native::Manage::Room {
                        id: room_id.clone(),
                    },
                    String::new(),
                    w,
                    cx,
                )
            })
        };
        div()
            .flex()
            .flex_col()
            .child(
                view::window_header(lights)
                    .id("chat-header")
                    .test_support()
                    .border_b_1()
                    .border_color(tone(0xe6ecf2))
                    .when(width < px(view::COMPACT_WIDTH), |d| {
                        d.child(
                            view::toolbar_button(
                                "back-rooms",
                                include_bytes!("icons/arrow-left.svg"),
                                tr("К чатам", "Back to chats"),
                            )
                            .on_click(cx.listener(|v, _, w, cx| v.show_rooms(w, cx))),
                        )
                    })
                    .when(width >= px(460.), |d| {
                        d.child(
                            self.avatar(chat, 37., cx)
                                .id("chat-photo")
                                .test_support()
                                .occlude()
                                .flex_none()
                                .cursor_pointer()
                                .on_click(open_info()),
                        )
                    })
                    .child(
                        div()
                            .id("chat-title")
                            .occlude()
                            .cursor_pointer()
                            .on_click(open_info())
                            .min_w_0()
                            .flex_shrink(1.)
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .items_center()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(rems(14. / 13.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(chat.title.clone()),
                                    )
                                    .when(chat.encrypted, |d| {
                                        use element_native::TrustShield;
                                        let shield_color = match self.people.trust.shield {
                                            TrustShield::Verified => 0x1d8a4e,
                                            TrustShield::UnverifiedDevices => 0xc27803,
                                            TrustShield::IdentityChanged
                                            | TrustShield::PinChanged => 0xa93324,
                                            TrustShield::Incomplete
                                            | TrustShield::CrossSigned
                                            | TrustShield::Unencrypted => 0x718196,
                                        };
                                        let tip = self.people.trust.detail.clone();
                                        d.child(
                                            div()
                                                .id("room-trust-shield")
                                                .when(!tip.is_empty(), |el| {
                                                    el.tooltip(move |w, cx| {
                                                        component::tooltip::Tooltip::new(
                                                            tip.clone(),
                                                        )
                                                        .build(w, cx)
                                                    })
                                                })
                                                .child(
                                                    svg()
                                                        .data(include_bytes!(
                                                            "icons/lock-keyhole.svg"
                                                        ))
                                                        .size(px(14.))
                                                        .flex_none()
                                                        .text_color(tone(shield_color)),
                                                ),
                                        )
                                    }),
                            )
                            .when(width >= px(420.) || typing.is_some(), |d| {
                                d.child(
                                    div()
                                        .text_size(rems(12. / 13.))
                                        .truncate()
                                        .text_color(tone(if typing.is_some() {
                                            0x1976d2
                                        } else {
                                            0x718196
                                        }))
                                        .child(if let Some(label) = typing {
                                            label
                                        } else if chat.direct || self.people.joined == 0 {
                                            chat.topic.clone().unwrap_or_else(|| {
                                                if chat.direct {
                                                    tr("Личный чат", "Direct chat")
                                                } else {
                                                    tr("Групповой чат", "Group chat")
                                                }
                                                .to_owned()
                                            })
                                        } else {
                                            group_summary(
                                                self.people.joined,
                                                self.people.online.filter(|_| {
                                                    width >= px(460.)
                                                        && self.connection
                                                            == Some(Connection::Online)
                                                }),
                                            )
                                        }),
                                )
                            }),
                    )
                    .child(div().flex_1().min_w(px(12.)))
                    .when(self.archive.is_some(), |header| {
                        header.child(self.latest_button(cx))
                    })
                    .when_some(
                        self.first_unread
                            .as_ref()
                            .filter(|_| self.archive.is_none()),
                        |header, unread| {
                            let label = translated_format!(
                                "К первому непрочитанному. Непрочитанных сообщений: {}",
                                "First unread message. Unread messages: {}",
                                unread.count
                            );
                            header.child(
                                Button::new("first-unread")
                                    .compact()
                                    .primary()
                                    .label(unread.count.to_string())
                                    .accessibility_label(label.clone())
                                    .tooltip(label)
                                    .on_click(cx.listener(|v, _, w, cx| {
                                        if let Some(post) = v
                                            .first_unread
                                            .as_ref()
                                            .and_then(|u| v.posts.get(u.index))
                                        {
                                            v.jump_to_event(post.id.clone(), w, cx);
                                        }
                                    })),
                            )
                        },
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .rounded_full()
                            .bg(tone(0xeff4f9))
                            .px(px(4.))
                            .py(px(1.))
                            .child(
                                view::toolbar_button(
                                    "find",
                                    if self.query.is_some() {
                                        include_bytes!("icons/x.svg")
                                    } else {
                                        include_bytes!("icons/search.svg")
                                    },
                                    if self.query.is_some() {
                                        tr("Закрыть поиск", "Close search")
                                    } else {
                                        tr("Поиск в этом чате", "Search this chat")
                                    },
                                )
                                .on_click(cx.listener(|v, _, w, cx| v.toggle_search(w, cx))),
                            )
                            .child(self.room_commands(chat)),
                    ),
            )
            .when(
                chat.encrypted
                    && matches!(
                        self.people.trust.shield,
                        element_native::TrustShield::IdentityChanged
                            | element_native::TrustShield::PinChanged
                            | element_native::TrustShield::UnverifiedDevices
                    ),
                |d| {
                    let critical =
                        self.people.trust.shield != element_native::TrustShield::UnverifiedDevices;
                    d.child(
                        div()
                            .id("room-trust-banner")
                            .max_h(px(112.))
                            .overflow_y_scroll()
                            .px_4()
                            .py_1()
                            .text_size(rems(12. / 13.))
                            .bg(tone(if critical { 0xfff0ee } else { 0xfff8e6 }))
                            .text_color(tone(if critical { 0xa93324 } else { 0x8a5300 }))
                            .border_b_1()
                            .border_color(tone(if critical { 0xf5c2bb } else { 0xf0d58c }))
                            .child(self.people.trust.detail.clone())
                            .when(!self.people.trust.unsigned_users.is_empty(), |d| {
                                d.child(
                                    Button::new("unsigned-members")
                                        .ghost()
                                        .compact()
                                        .label(tr("Показать участников", "Show members"))
                                        .on_click(
                                            cx.listener(|v, _, w, cx| v.unsigned_members(w, cx)),
                                        ),
                                )
                            }),
                    )
                },
            )
            .when_some(
                self.session
                    .as_ref()
                    .and_then(|s| s.active_security_settings().notice()),
                |d, notice| {
                    d.child(
                        div()
                            .px_4()
                            .py_1()
                            .text_sm()
                            .text_color(tone(0xa93324))
                            .child(notice),
                    )
                },
            )
            .when_some(self.people.send_help.clone(), |d, help| {
                d.child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .px_4()
                        .py_1()
                        .child(div().flex_1().min_w_0().text_sm().child(help))
                        .child(
                            Button::new("verify-session")
                                .compact()
                                .label(tr("Устройства", "Devices"))
                                .on_click(cx.listener(|v, _, w, cx| v.list_devices(w, cx))),
                        )
                        .child(
                            Button::new("recover-session")
                                .compact()
                                .label(tr("Восстановить", "Restore"))
                                .on_click(cx.listener(|v, _, w, cx| v.offer_recovery(w, cx))),
                        ),
                )
            })
            .when(
                self.return_to.is_some() && self.query.is_none() && self.archive.is_none(),
                |d| {
                    d.child(
                        Button::new("return-to-reading")
                            .ghost()
                            .label(tr("Вернуться к месту чтения", "Back to reading"))
                            .on_click(cx.listener(|v, _, _, cx| v.return_to_reading(cx))),
                    )
                },
            )
            .when_some(
                self.query.as_ref(),
                |d,
                 ChatQuery {
                     fields: [query, author],
                     date,
                     authors,
                     selected,
                 }| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .bg(tone(0xffffff))
                            .gap_2()
                            .px_4()
                            .py_2()
                            .capture_action(cx.listener(
                                |v, _: &component::input::MoveUp, w, cx| {
                                    v.search_posts(true, w, cx);
                                    cx.stop_propagation();
                                },
                            ))
                            .capture_action(cx.listener(
                                |v, _: &component::input::MoveDown, w, cx| {
                                    v.search_posts(false, w, cx);
                                    cx.stop_propagation();
                                },
                            ))
                            .child(
                                Input::new(query)
                                    .aria_label(crate::tr("Поиск в этом чате", "Search this chat"))
                                    .flex_1(),
                            )
                            .when(self.archive_task.is_some(), |d| {
                                d.child(crate::tr("Поиск…", "Search…"))
                            })
                            .when(self.no_results, |d| {
                                d.child(crate::tr("Не найдено", "No results"))
                            })
                            .child(
                                Button::new("older-match")
                                    .ghost()
                                    .compact()
                                    .icon(
                                        component::Icon::default()
                                            .data(include_bytes!("icons/chevron-up.svg")),
                                    )
                                    .accessibility_label(crate::tr(
                                        "Предыдущее совпадение",
                                        "Previous match",
                                    ))
                                    .on_click(
                                        cx.listener(|v, _, w, cx| v.search_posts(true, w, cx)),
                                    ),
                            )
                            .child(
                                Button::new("newer-match")
                                    .ghost()
                                    .compact()
                                    .icon(
                                        component::Icon::default()
                                            .data(include_bytes!("icons/chevron-down.svg")),
                                    )
                                    .accessibility_label(crate::tr(
                                        "Следующее совпадение",
                                        "Next match",
                                    ))
                                    .on_click(
                                        cx.listener(|v, _, w, cx| v.search_posts(false, w, cx)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .px_4()
                            .pb_2()
                            .bg(tone(0xffffff))
                            .child(
                                Input::new(author)
                                    .aria_label(tr("Matrix ID автора", "Sender Matrix ID"))
                                    .cleanable(true)
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .child(
                                div()
                                    .id("local-date")
                                    .test_support()
                                    .w(px(150.))
                                    .on_action(cx.listener(
                                        |v, _: &base::actions::Cancel, w, cx| v.escape(w, cx),
                                    ))
                                    .child(
                                        DatePicker::new(date)
                                            .placeholder(tr("Дата", "Date"))
                                            .accessibility_label(tr(
                                                "Дата сообщения",
                                                "Message date",
                                            ))
                                            .cleanable(true),
                                    ),
                            ),
                    )
                    .when(!authors.is_empty(), |d| {
                        d.child(
                            div()
                                .id("author-options")
                                .bg(tone(0xffffff))
                                .max_h(px(120.))
                                .overflow_y_scroll()
                                .px_4()
                                .children(authors.iter().enumerate().map(|(i, (name, id))| {
                                    div().child(
                                        Button::new(("choose-author", i))
                                            .ghost()
                                            .compact()
                                            .w_full()
                                            .when(i == *selected, |b| b.primary())
                                            .label(format!("{name} · {id}"))
                                            .on_click(cx.listener(move |v, _, w, cx| {
                                                v.select_author(i, w, cx)
                                            })),
                                    )
                                })),
                        )
                    })
                },
            )
            .when(self.show_alerts, |d| {
                d.child(
                    div().flex().flex_wrap().children(
                        [
                            (Alerts::Default, crate::tr("По умолчанию", "Default")),
                            (Alerts::All, crate::tr("Все сообщения", "All messages")),
                            (
                                Alerts::Mentions,
                                crate::tr("Упоминания и ключевые слова", "Mentions and keywords"),
                            ),
                            (Alerts::Silent, crate::tr("Отключить", "Mute")),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, (mode, label))| {
                            Button::new(("alert-mode", i))
                                .compact()
                                .label(label)
                                .when(chat.alerts == mode, |b| b.primary())
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    let (Some(s), Some(c)) =
                                        (v.session.clone(), v.current.as_ref())
                                    else {
                                        return;
                                    };
                                    let id = c.id.clone();
                                    v.run(
                                        w,
                                        cx,
                                        move || s.set_alerts(id, mode),
                                        |v, _, w, cx| {
                                            v.show_alerts = false;
                                            v.refresh(w, cx);
                                        },
                                    );
                                }))
                        }),
                    ),
                )
            })
    }
}

fn typing_label(users: &[String], direct: bool, names: &HashMap<String, String>) -> Option<String> {
    let id = users.first()?;
    if direct {
        return Some(tr("печатает…", "typing…").into());
    }
    if users.len() > 1 {
        return Some(
            tr(
                "Несколько участников печатают…",
                "Several people are typing…",
            )
            .into(),
        );
    }
    let name = names
        .get(id)
        .map(String::as_str)
        .unwrap_or_else(|| id.split(':').next().unwrap_or(id).trim_start_matches('@'));
    Some(format!("{} {}", name, tr("печатает…", "is typing…")))
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn typing_label_distinguishes_direct_and_group() {
    let names = HashMap::from([("@a:test".into(), "Анна".into())]);
    let users = vec!["@a:test".into()];
    assert_eq!(typing_label(&[], false, &names), None);
    assert_eq!(
        typing_label(&users, false, &names).unwrap(),
        "Анна печатает…"
    );
    assert_eq!(typing_label(&users, true, &names).unwrap(), "печатает…");
}

fn group_summary(n: u64, online: Option<u64>) -> String {
    let noun = match (n % 100, n % 10) {
        (11..=14, _) => tr("участников", "members"),
        (_, 1) => tr("участник", if n == 1 { "member" } else { "members" }),
        (_, 2..=4) => tr("участника", "members"),
        _ => tr("участников", "members"),
    };
    let mut label = format!("{n} {noun}");
    if let Some(count) = online {
        label.push_str(&format!(", {count} {}", tr("в сети", "online")));
    }
    label
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn group_counts_distinguish_missing_presence_from_zero() {
    assert_eq!(group_summary(1, None), "1 участник");
    assert_eq!(group_summary(22, Some(0)), "22 участника, 0 в сети");
    assert_eq!(group_summary(111, Some(3)), "111 участников, 3 в сети");
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn filters_match_exact_authors_and_local_calendar_days() {
    let ms = 1_800_000_000_000;
    let day = view::local_time(ms).unwrap().date();
    let filter = HistoryFilter::new(" @bob:example.org ", &day.to_string()).unwrap();
    assert!(filter.matches("@bob:example.org", ms));
    assert!(!filter.matches("@bob:elsewhere", ms));
    assert!(!filter.matches("@bob:example.org", ms + 172800000));
    assert!(HistoryFilter::new("", "2026-02-29").is_err());
    assert!(
        HistoryFilter::new("", "")
            .unwrap()
            .matches("@any:server", 0)
    );
}
