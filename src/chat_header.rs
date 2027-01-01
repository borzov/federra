use super::*;
use component::date_picker::{DatePicker, DatePickerEvent, DatePickerState};
use gpui_kit::base::Disableable;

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
        let fallback = self
            .pins
            .cached
            .iter()
            .find(|post| post.id == event)
            .cloned();
        let Some(timeline) = self.timeline.clone() else {
            if let Some(post) = fallback {
                self.show_hit(
                    element_native::ArchiveHit {
                        target: event,
                        posts: vec![post],
                    },
                    cx,
                );
            }
            return;
        };
        self.run(
            w,
            cx,
            move || match timeline.archive_event(event.clone()) {
                Ok(hit) => Ok(hit),
                Err(ChatError::Archive) => fallback
                    .map(|post| element_native::ArchiveHit {
                        target: event,
                        posts: vec![post],
                    })
                    .ok_or(ChatError::Archive),
                Err(err) => Err(err),
            },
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
                    .label(tr::back_to_search_results())
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.return_to_reading(cx);
                        v.focus_search(w, cx)
                    }))
            } else {
                Button::new("archive-back")
                    .label(crate::tr::return_to_chat())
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
                                        .label(crate::tr::original_message())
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
            let fields = [tr::search_this_chat(), tr::name_or_matrix_id()].map(|placeholder| {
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
            let date = cx.new(|cx| {
                DatePickerState::new(window, cx)
                    .date_format(element_native::localize::date_formats().0)
            });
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
            .border_1()
            .border_color(appearance::surface_border())
            .rounded(px(14.))
            .shadow_lg()
            .p(px(6.))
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
                            .child(tr::mark_as_read()),
                    )
                    .child(
                        view::tool("cancel-read", include_bytes!("icons/x.svg"), tr::close())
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
                        tr::only_for_me(),
                        tr::only_you_and_the_server_see_the(),
                        ReadVisibility::Private,
                    ),
                    (
                        "public-read",
                        include_bytes!("icons/users.svg").as_slice(),
                        tr::notify_members(),
                        tr::chat_members_will_see_the_receipt(),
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
                            v.confirm_read(visibility, w, cx);
                        }))
                }),
            )
    }

    pub(super) fn confirm_read(
        &mut self,
        visibility: element_native::ReadVisibility,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let (Some(s), Some(chat), Some(target)) =
            (self.session.clone(), &self.current, self.read_target.take())
        else {
            return;
        };
        let id = chat.id.clone();
        #[cfg(target_os = "macos")]
        let tag = self.desktop.settings.tag.clone();
        self.run(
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
    }

    pub(super) fn latest_button(&self, cx: &Context<Self>) -> Button {
        view::tool(
            "latest",
            include_bytes!("icons/chevron-down.svg"),
            tr::latest_message(),
        )
        .on_click(cx.listener(|v, _, _, cx| {
            v.close_search();
            v.scroll.set_follow_mode(FollowMode::Tail);
            cx.notify();
        }))
    }

    fn room_commands(&self, chat: &Chat) -> AnyElement {
        use element_native::Alerts;
        use toolbar::{Command::*, Item};
        let mut items: Vec<Item> = vec![
            Item::Action(
                tr::chat_information(),
                include_bytes!("icons/users.svg"),
                Info,
            ),
            Item::Action(
                tr::media_and_files(),
                include_bytes!("icons/layers.svg"),
                Media,
            ),
            Item::Submenu(
                tr::notifications(),
                vec![
                    (
                        tr::default(),
                        chat.alerts == Alerts::Default,
                        SetAlert(Alerts::Default),
                    ),
                    (
                        tr::all_messages(),
                        chat.alerts == Alerts::All,
                        SetAlert(Alerts::All),
                    ),
                    (
                        tr::mentions_and_keywords(),
                        chat.alerts == Alerts::Mentions,
                        SetAlert(Alerts::Mentions),
                    ),
                    (
                        tr::mute(),
                        chat.alerts == Alerts::Silent,
                        SetAlert(Alerts::Silent),
                    ),
                ],
            ),
            Item::Action(
                if chat.favourite {
                    tr::remove_from_favorites()
                } else {
                    tr::add_to_favorites()
                },
                include_bytes!("icons/star.svg"),
                Favourite(!chat.favourite),
            ),
        ];
        if chat.unread > 0 && self.receipt_target().is_some() {
            items.push(Item::Submenu(
                tr::mark_chat_as_read(),
                vec![
                    (tr::only_for_me(), false, MarkRead(true)),
                    (tr::notify_members(), false, MarkRead(false)),
                ],
            ));
        } else if chat.marked_unread {
            items.push(Item::Action(
                tr::mark_chat_as_read(),
                include_bytes!("icons/check-check.svg"),
                SetUnread(false),
            ));
        } else {
            items.push(Item::Action(
                tr::mark_as_unread(),
                include_bytes!("icons/message-circle.svg"),
                SetUnread(true),
            ));
        }
        items.push(Item::Submenu(
            tr::export_chat(),
            vec![
                ("TXT", false, ExportChat(file_picker::ChatExportFormat::Txt)),
                (
                    "HTML",
                    false,
                    ExportChat(file_picker::ChatExportFormat::Html),
                ),
                (
                    "JSON",
                    false,
                    ExportChat(file_picker::ChatExportFormat::Json),
                ),
            ],
        ));
        items.push(Item::Separator);
        items.push(Item::Action(
            tr::room_settings(),
            include_bytes!("icons/settings.svg"),
            Settings,
        ));
        toolbar::commands(
            view::toolbar_button(
                "room-settings",
                include_bytes!("icons/ellipsis.svg"),
                tr::chat_actions(),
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
                    .when(self.space_return.is_some(), |d| {
                        d.child(
                            view::toolbar_button(
                                "back-space",
                                include_bytes!("icons/arrow-left.svg"),
                                tr::spaces(),
                            )
                            .on_click(cx.listener(|v, _, w, cx| v.return_to_space(w, cx))),
                        )
                    })
                    .when(
                        self.space_return.is_none() && width < px(view::COMPACT_WIDTH),
                        |d| {
                            d.child(
                                view::toolbar_button(
                                    "back-rooms",
                                    include_bytes!("icons/arrow-left.svg"),
                                    tr::back_to_chats(),
                                )
                                .on_click(cx.listener(|v, _, w, cx| v.show_rooms(w, cx))),
                            )
                        },
                    )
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
                            .role(Role::Button)
                            .aria_label(chat.title.clone())
                            .tab_index(0)
                            .occlude()
                            .cursor_pointer()
                            .rounded_lg()
                            .px(px(4.))
                            .py(px(2.))
                            .hover(|d| d.bg(tone(0xf4f8fc)))
                            .focus_visible(|d| d.bg(tone(0xe6f2ff)))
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
                                        let (shield_color, icon): (u32, &'static [u8]) =
                                            match self.people.trust.shield {
                                                TrustShield::Verified => (
                                                    0x1d8a4e,
                                                    include_bytes!("icons/circle-check.svg"),
                                                ),
                                                TrustShield::UnverifiedDevices => {
                                                    (0xc27803, include_bytes!("icons/flag.svg"))
                                                }
                                                TrustShield::IdentityChanged
                                                | TrustShield::PinChanged => {
                                                    (0xa93324, include_bytes!("icons/flag.svg"))
                                                }
                                                TrustShield::Incomplete
                                                | TrustShield::CrossSigned
                                                | TrustShield::Unencrypted => (
                                                    0x718196,
                                                    include_bytes!("icons/lock-keyhole.svg"),
                                                ),
                                            };
                                        let tip = self.people.trust.detail.clone();
                                        let aria = if tip.is_empty() {
                                            tr::encrypted_chat().to_owned()
                                        } else {
                                            tip.clone()
                                        };
                                        let has_unsigned =
                                            !self.people.trust.unsigned_users.is_empty();
                                        let info_room = chat.id.clone();
                                        d.child(
                                            div()
                                                .id("room-trust-shield")
                                                .role(Role::Button)
                                                .aria_label(aria)
                                                .tab_index(0)
                                                .cursor_pointer()
                                                .rounded(px(4.))
                                                .p(px(2.))
                                                .focus_visible(|d| d.bg(tone(0xe6f2ff)))
                                                .when(!tip.is_empty(), |el| {
                                                    el.tooltip(move |w, cx| {
                                                        component::tooltip::Tooltip::new(
                                                            tip.clone(),
                                                        )
                                                        .build(w, cx)
                                                    })
                                                })
                                                .on_click(cx.listener(move |v, _, w, cx| {
                                                    cx.stop_propagation();
                                                    if has_unsigned {
                                                        v.unsigned_members(w, cx);
                                                    } else {
                                                        v.manage(
                                                            element_native::Manage::Room {
                                                                id: info_room.clone(),
                                                            },
                                                            String::new(),
                                                            w,
                                                            cx,
                                                        );
                                                    }
                                                }))
                                                .child(
                                                    svg()
                                                        .data(icon)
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
                                                    tr::direct_chat()
                                                } else {
                                                    tr::group_chat()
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
                            let label = tr::first_unread_message_unread_messages(unread.count);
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
                            .when(
                                chat.encrypted
                                    && !chat.invited
                                    && !chat.space
                                    && self.current_call().is_none(),
                                |d| {
                                    d.child(
                                        view::toolbar_button(
                                            "voice-call",
                                            include_bytes!("icons/phone.svg"),
                                            tr::voice_call(),
                                        )
                                        .disabled(self.busy || self.inline_recording())
                                        .on_click(
                                            cx.listener(|v, _, w, cx| {
                                                v.offer_call(false, None, w, cx)
                                            }),
                                        ),
                                    )
                                    .child(
                                        view::toolbar_button(
                                            "video-call",
                                            include_bytes!("icons/video.svg"),
                                            tr::video_call(),
                                        )
                                        .disabled(self.busy || self.inline_recording())
                                        .on_click(
                                            cx.listener(|v, _, w, cx| {
                                                v.offer_call(true, None, w, cx)
                                            }),
                                        ),
                                    )
                                },
                            )
                            .child(
                                view::toolbar_button(
                                    "find",
                                    if self.query.is_some() {
                                        include_bytes!("icons/x.svg")
                                    } else {
                                        include_bytes!("icons/search.svg")
                                    },
                                    if self.query.is_some() {
                                        tr::close_search()
                                    } else {
                                        tr::search_this_chat()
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
                                        .label(tr::show_members())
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
                                .label(tr::devices())
                                .on_click(cx.listener(|v, _, w, cx| v.list_devices(w, cx))),
                        )
                        .child(
                            Button::new("recover-session")
                                .compact()
                                .label(tr::restore())
                                .on_click(cx.listener(|v, _, w, cx| v.offer_recovery(w, cx))),
                        ),
                )
            })
            .when(
                self.return_to.is_some() && self.query.is_none() && self.archive.is_none(),
                |d| {
                    d.child(
                        div()
                            .bg(tone(0xeff6ff))
                            .border_b_1()
                            .border_color(tone(0xe6ecf2))
                            .px_4()
                            .py_1()
                            .child(
                                Button::new("return-to-reading")
                                    .ghost()
                                    .compact()
                                    .label(tr::back_to_reading())
                                    .on_click(cx.listener(|v, _, _, cx| v.return_to_reading(cx))),
                            ),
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
                                    .aria_label(crate::tr::search_this_chat())
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .child(
                                div()
                                    .min_w(px(76.))
                                    .flex_none()
                                    .text_right()
                                    .text_xs()
                                    .text_color(tone(0x536980))
                                    .when(self.archive_task.is_some(), |d| {
                                        d.child(crate::tr::search())
                                    })
                                    .when(self.archive_task.is_none() && self.no_results, |d| {
                                        d.child(crate::tr::no_results())
                                    }),
                            )
                            .child(
                                Button::new("older-match")
                                    .ghost()
                                    .compact()
                                    .icon(
                                        component::Icon::default()
                                            .data(include_bytes!("icons/chevron-up.svg")),
                                    )
                                    .accessibility_label(crate::tr::previous_match())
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
                                    .accessibility_label(crate::tr::next_match())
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
                            .border_b_1()
                            .border_color(tone(0xe6ecf2))
                            .child(
                                Input::new(author)
                                    .aria_label(tr::sender_matrix_id())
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
                                            .placeholder(tr::date())
                                            .accessibility_label(tr::message_date())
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
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .px_4()
                        .py_2()
                        .bg(tone(0xffffff))
                        .border_b_1()
                        .border_color(tone(0xe6ecf2))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(tone(0x536980))
                                .child(tr::notifications()),
                        )
                        .children(
                            [
                                (Alerts::Default, crate::tr::default()),
                                (Alerts::All, crate::tr::all_messages()),
                                (Alerts::Mentions, crate::tr::mentions_and_keywords()),
                                (Alerts::Silent, crate::tr::mute()),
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
                        )
                        .child(div().flex_1())
                        .child(
                            view::tool("close-alerts", include_bytes!("icons/x.svg"), tr::close())
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.show_alerts = false;
                                    cx.notify();
                                })),
                        ),
                )
            })
    }
}

fn typing_label(users: &[String], direct: bool, names: &HashMap<String, String>) -> Option<String> {
    let id = users.first()?;
    if direct {
        return Some(tr::typing().into());
    }
    if users.len() > 1 {
        return Some(tr::several_people_are_typing().into());
    }
    let name = names
        .get(id)
        .map(String::as_str)
        .unwrap_or_else(|| id.split(':').next().unwrap_or(id).trim_start_matches('@'));
    Some(tr::is_typing(&name))
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn typing_label_distinguishes_direct_and_group() {
    let names = HashMap::from([("@a:test".into(), "Анна".into())]);
    let users = vec!["@a:test".into()];
    assert_eq!(typing_label(&[], false, &names), None);
    assert_eq!(
        typing_label(&users, false, &names).unwrap(),
        tr::is_typing(&"Анна")
    );
    assert_eq!(typing_label(&users, true, &names).unwrap(), tr::typing());
}

fn group_summary(n: u64, online: Option<u64>) -> String {
    let mut label = element_native::localize::members(n);
    if let Some(count) = online {
        label.push_str(&format!(", {}", tr::online(&count)));
    }
    label
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn group_counts_distinguish_missing_presence_from_zero() {
    assert_eq!(group_summary(1, None), tr::members_one(&1));
    assert_eq!(
        group_summary(22, Some(0)),
        format!(
            "{}, {}",
            element_native::localize::members(22),
            tr::online(&0)
        )
    );
    assert_eq!(
        group_summary(111, Some(3)),
        format!("{}, {}", tr::members_other(&111), tr::online(&3))
    );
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
