use super::*;
use crate::chat_header::HistoryFilter;
use element_native::{MediaKind, SearchHit, SearchIndex};
use std::collections::BTreeSet;

#[derive(Clone, PartialEq)]
enum Scope {
    All,
    Archive,
    Folder(String),
    Space(String, String),
}

impl Scope {
    fn includes(&self, room: &Chat) -> bool {
        !room.invited
            && !room.space
            && match self {
                Self::All | Self::Space(..) => true,
                Self::Archive => room.archived,
                Self::Folder(name) => room.folders.contains(name),
            }
    }

    fn label(&self) -> String {
        match self {
            Self::All => tr("Все чаты", "All chats").into(),
            Self::Archive => tr("Архив", "Archive").into(),
            Self::Folder(name) => translated_format!("Папка · {name}", "Folder · {name}"),
            Self::Space(_, name) => format!("Space · {name}"),
        }
    }
}

pub(super) struct Global {
    fields: [Entity<InputState>; 3],
    scope: Scope,
    choosing: bool,
    browsing: Option<BTreeSet<String>>,
    kind: Option<MediaKind>,
    index: Option<SearchIndex>,
    request: Option<Arc<()>>,
    hits: Vec<SearchHit>,
    more: bool,
    searched: bool,
    scroll: UniformListScrollHandle,
}

impl Global {
    pub(super) fn retain_rooms(&mut self, rooms: &[Chat]) {
        if let Scope::Space(id, _) = &self.scope
            && !rooms.iter().any(|r| r.id == *id && r.space && !r.invited)
        {
            self.reset();
            self.scope = Scope::All;
            return;
        }
        if self.hits.is_empty() && self.index.is_none() {
            return;
        }
        let allowed: std::collections::HashSet<_> = rooms
            .iter()
            .filter(|r| self.scope.includes(r))
            .map(|r| r.id.as_str())
            .collect();
        self.hits.retain(|hit| allowed.contains(hit.room.as_str()));
        if let Some(index) = &mut self.index {
            index.retain_rooms(&allowed);
        }
        if self.hits.is_empty() {
            self.more = false;
        }
    }

    fn reset(&mut self) {
        self.request = None;
        self.browsing = None;
        self.hits.clear();
        self.more = false;
        self.searched = false;
        self.scroll = Default::default();
    }
}

impl Messenger {
    pub(super) fn show_global(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.connection == Some(Connection::Expired) {
            return;
        }
        base::TextSelection::clear(w, cx);
        if let Some(mut search) = self.previous_global.take() {
            self.return_to_reading(cx);
            search.retain_rooms(&self.rooms);
            self.global = Some(search);
            self.error = None;
        }
        if let Some(g) = &self.global {
            g.fields[0].update(cx, |field, cx| field.focus(w, cx));
            cx.notify();
            return;
        }
        let fields = [
            tr("Текст или имя файла", "Text or filename"),
            tr("Автор · @имя:сервер", "Sender · @user:server"),
            tr("ГГГГ-ММ-ДД", "YYYY-MM-DD"),
        ]
        .map(|placeholder| {
            let field = cx.new(|cx| InputState::new(w, cx).placeholder(placeholder));
            cx.subscribe_in(&field, w, |v, input, event: &InputEvent, w, cx| {
                let Some(g) = &mut v.global else { return };
                if !g.fields.contains(input) {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        g.reset();
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => v.run_global(false, w, cx),
                    _ => {}
                }
            })
            .detach();
            field
        });
        let initial = self.search.read(cx).value();
        fields[0].update(cx, |field, cx| {
            field.set_value(initial, w, cx);
            field.focus(w, cx)
        });
        self.global = Some(Global {
            fields,
            scope: Scope::All,
            choosing: false,
            browsing: None,
            kind: None,
            index: None,
            request: None,
            hits: vec![],
            more: false,
            searched: false,
            scroll: Default::default(),
        });
        self.error = None;
        cx.notify();
    }

    fn run_global(&mut self, older: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = &mut self.global else {
            return;
        };
        if self.busy || g.request.is_some() || self.connection == Some(Connection::Expired) {
            return;
        }
        let [query, author, date] = g.fields.each_ref().map(|f| f.read(cx).value());
        let Ok(filter) = HistoryFilter::new(&author, &date) else {
            return;
        };
        if !older {
            g.reset();
        }
        let before = g.hits.last().cloned();
        let kind = g.kind;
        let scope = g.scope.clone();
        let browse = kind.is_none()
            && [query.as_ref(), author.as_ref(), date.as_ref()]
                .iter()
                .all(|s| s.trim().is_empty());
        let mut rooms: Vec<_> = self
            .rooms
            .iter()
            .filter(|r| scope.includes(r))
            .map(|r| r.id.clone())
            .collect();
        self.error = None;
        g.choosing = false;
        if browse && !matches!(scope, Scope::Space(..)) {
            g.browsing = Some(rooms.into_iter().collect());
            cx.notify();
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let pending = Arc::downgrade(g.request.insert(Arc::new(())));
        let token = pending.clone();
        let mut index = g.index.take().unwrap_or_else(|| SearchIndex::new(&session));
        let owner = Arc::downgrade(&session);
        let job = cx.background_spawn(async move {
            if let Scope::Space(id, _) = scope {
                let ids = session.local_space_rooms(&id)?;
                rooms.retain(|id| ids.contains(id));
            }
            if browse {
                return Ok((index, Vec::new(), Some(rooms.into_iter().collect())));
            }
            let matches = index.search(
                &session,
                &rooms,
                &query,
                before.as_ref(),
                |h| {
                    kind.is_none_or(|k| h.media == Some(k))
                        && filter.matches(&h.sender, h.timestamp)
                },
                || token.strong_count() == 0,
            )?;
            Ok::<_, ChatError>((index, matches, None))
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |v, _, cx| {
                if pending.strong_count() == 0
                    || v.connection == Some(Connection::Expired)
                    || !v
                        .session
                        .as_ref()
                        .is_some_and(|s| owner.ptr_eq(&Arc::downgrade(s)))
                {
                    return;
                }
                let Some(g) = &mut v.global else { return };
                g.request = None;
                match result {
                    Ok((index, mut hits, browsing)) => {
                        g.browsing = browsing;
                        g.index = Some(index);
                        g.more = hits.len() > 50;
                        hits.truncate(50);
                        g.hits.extend(hits);
                        g.retain_rooms(&v.rooms);
                        g.searched = true;
                    }
                    Err(e) => v.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open_global_hit(
        &mut self,
        room: String,
        event: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(session), Some(g)) = (self.session.clone(), self.global.as_ref()) else {
            return;
        };
        if !g.hits.iter().any(|h| h.room == room && h.event == event)
            || self.connection == Some(Connection::Expired)
        {
            return;
        }
        let owner = Arc::downgrade(&session);
        let timeline = Timeline::new(session, room.clone());
        self.run(
            w,
            cx,
            move || timeline.archive_event(event),
            move |v, hit, w, cx| {
                if !v.global.as_ref().is_some_and(|g| {
                    g.hits
                        .iter()
                        .any(|h| h.room == room && h.event == hit.target)
                }) || v.connection == Some(Connection::Expired)
                    || !v
                        .session
                        .as_ref()
                        .is_some_and(|s| owner.ptr_eq(&Arc::downgrade(s)))
                {
                    return;
                }
                let Some(chat) = v
                    .rooms
                    .iter()
                    .find(|r| r.id == room && !r.invited && !r.space)
                    .cloned()
                else {
                    v.error = Some(ChatError::MissingRoom);
                    return;
                };
                let search = v.take_global_results();
                v.open_at(chat, Some(hit), w, cx);
                v.previous_global = search;
            },
        );
    }

    fn take_global_results(&mut self) -> Option<Global> {
        let mut search = self.global.take()?;
        search.request = None;
        Some(search)
    }

    fn scope_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let folders = self
            .rooms
            .iter()
            .filter(|r| !r.invited && !r.space)
            .flat_map(|r| r.folders.iter())
            .collect::<BTreeSet<_>>();
        let choices = [Scope::All, Scope::Archive]
            .into_iter()
            .chain(folders.into_iter().cloned().map(Scope::Folder))
            .chain(
                self.rooms
                    .iter()
                    .filter(|r| r.space && !r.invited)
                    .map(|r| Scope::Space(r.id.clone(), r.title.clone())),
            );
        div()
            .id("search-scopes")
            .max_h(px(180.))
            .overflow_y_scroll()
            .children(choices.enumerate().map(|(i, scope)| {
                let label = scope.label();
                let tooltip = match &scope {
                    Scope::Space(id, _) => id.clone(),
                    _ => label.clone(),
                };
                div().child(
                    Button::new(("scope", i))
                        .ghost()
                        .label(label)
                        .tooltip(tooltip)
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if let Some(g) = &mut v.global {
                                g.scope = scope.clone();
                                g.reset();
                                g.choosing = false;
                                v.run_global(false, w, cx);
                                cx.notify();
                            }
                        })),
                )
            }))
    }

    fn search_types(&self, g: &Global, cx: &Context<Self>) -> Div {
        let options = [
            (None, tr("Всё", "All")),
            (Some(MediaKind::Photo), tr("Фото", "Photos")),
            (Some(MediaKind::Video), tr("Видео", "Video")),
            (Some(MediaKind::Document), tr("Файлы", "Files")),
            (Some(MediaKind::Voice), tr("Голосовые", "Voice")),
            (Some(MediaKind::Audio), tr("Аудио", "Audio")),
            (Some(MediaKind::Sticker), tr("Стикеры", "Stickers")),
        ];
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(
                Button::new("choose-scope")
                    .compact()
                    .label(format!("{} ▾", g.scope.label()))
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(g) = &mut v.global {
                            g.choosing = !g.choosing;
                            cx.notify();
                        }
                    })),
            )
            .children(options.into_iter().enumerate().map(|(i, (kind, label))| {
                Button::new(("global-type", i))
                    .compact()
                    .label(label)
                    .map(|b| {
                        if kind == g.kind {
                            b.primary()
                        } else {
                            b.ghost()
                        }
                    })
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if let Some(g) = &mut v.global {
                            g.kind = kind;
                            g.reset();
                            v.run_global(false, w, cx);
                            cx.notify();
                        }
                    }))
            }))
    }

    pub(super) fn global_view(&self, g: &Global, cx: &mut Context<Self>) -> Div {
        let [query, author, date] = &g.fields;
        let results = uniform_list(
            "global-results",
            g.hits.len(),
            cx.processor(|v, range: std::ops::Range<usize>, _, cx| {
                let Some(g) = &v.global else {
                    return Vec::new();
                };
                range
                    .filter_map(|i| {
                        let hit = g.hits.get(i)?;
                        let room = v
                            .rooms
                            .iter()
                            .find(|r| r.id == hit.room && g.scope.includes(r))?;
                        let when = chrono::DateTime::from_timestamp_millis(hit.timestamp as i64)
                            .map(|d| {
                                d.with_timezone(&chrono::Local)
                                    .format("%Y-%m-%d %H:%M")
                                    .to_string()
                            })
                            .unwrap_or_default();
                        let id = hit.room.clone();
                        let event = hit.event.clone();
                        Some(
                            div()
                                .id(("global-hit", i))
                                .test_support()
                                .role(Role::Button)
                                .tab_index(0)
                                .aria_label(format!(
                                    "{} · {} · {}",
                                    room.title, hit.sender, hit.preview
                                ))
                                .p_3()
                                .rounded_lg()
                                .cursor_pointer()
                                .hover(|d| d.bg(tone(0xeff6ff)))
                                .focus_visible(|d| d.bg(tone(0xe4f0ff)))
                                .child(
                                    div()
                                        .flex()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_1()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(room.title.clone()),
                                        )
                                        .child(
                                            div().text_xs().text_color(tone(0x567085)).child(when),
                                        ),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_sm()
                                        .text_color(tone(0x14689e))
                                        .child(hit.sender.clone()),
                                )
                                .child(div().truncate().child(
                                    hit.preview.split_whitespace().collect::<Vec<_>>().join(" "),
                                ))
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.open_global_hit(id.clone(), event.clone(), w, cx)
                                })),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&g.scroll);
        let title = div()
            .flex()
            .gap_2()
            .items_center()
            .child(
                view::tool(
                    "close-global",
                    include_bytes!("icons/arrow-left.svg"),
                    tr("Назад", "Back"),
                )
                .on_click(cx.listener(|v, _, w, cx| v.escape(w, cx))),
            )
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("Глобальный поиск", "Global search")),
            );
        let term = div()
            .flex()
            .gap_2()
            .child(
                Input::new(query)
                    .cleanable(true)
                    .flex_1()
                    .aria_label(tr("Текст или имя файла", "Text or filename")),
            )
            .child(
                Button::new("run-global")
                    .primary()
                    .label(tr("Найти", "Search"))
                    .on_click(cx.listener(|v, _, w, cx| v.run_global(false, w, cx))),
            );
        let filters = div()
            .flex()
            .gap_2()
            .child(
                Input::new(author)
                    .flex_1()
                    .min_w_0()
                    .cleanable(true)
                    .aria_label(tr("Matrix ID автора", "Sender Matrix ID")),
            )
            .child(
                Input::new(date)
                    .w(px(150.))
                    .cleanable(true)
                    .aria_label(tr("Дата сообщения", "Message date")),
            );
        let body = div()
            .w_full()
            .max_w(px(820.))
            .flex()
            .flex_col()
            .bg(tone(0xffffff))
            .p_4()
            .gap_2()
            .child(title)
            .child(term)
            .child(filters)
            .when(
                HistoryFilter::new("", &date.read(cx).value()).is_err(),
                |d| {
                    d.child(div().text_color(tone(0xa93324)).child(tr(
                        "Укажите дату в формате ГГГГ-ММ-ДД",
                        "Enter a date as YYYY-MM-DD",
                    )))
                },
            )
            .child(self.search_types(g, cx))
            .when(g.choosing, |d| d.child(self.scope_menu(cx)))
            .when(g.request.is_some(), |d| {
                d.child(tr(
                    "Поиск по локальной истории…",
                    "Searching local history…",
                ))
            });
        let body = if let Some(ids) = &g.browsing {
            let rooms: Vec<_> = self
                .rooms
                .iter()
                .enumerate()
                .filter(|(_, r)| g.scope.includes(r) && ids.contains(&r.id))
                .map(|(i, _)| i)
                .collect();
            let count = rooms.len();
            body.child(
                div()
                    .id("scope-chats")
                    .test_support()
                    .text_sm()
                    .child(translated_format!("Чаты · {count}", "Chats · {count}")),
            )
            .child(
                uniform_list(
                    "scoped-rooms",
                    count,
                    cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|i| v.rooms.get(*rooms.get(i)?))
                            .map(|room| v.room_row(room, cx))
                            .collect()
                    }),
                )
                .flex_1()
                .min_h_0(),
            )
        } else {
            body.when(g.request.is_none() && g.hits.is_empty(), |d| {
                let label = if g.searched {
                    tr("Не найдено", "No results")
                } else {
                    tr(
                        "Введите запрос или выберите папку, пространство или тип вложения.",
                        "Enter a query or choose a folder, Space or attachment type.",
                    )
                };
                d.child(div().text_sm().text_color(tone(0x567085)).child(label))
            })
            .child(results.flex_1().min_h_0())
            .when(g.more && g.request.is_none(), |d| {
                d.child(
                    Button::new("older-global")
                        .label(tr("Показать ещё", "Show more"))
                        .on_click(cx.listener(|v, _, w, cx| v.run_global(true, w, cx))),
                )
            })
        };
        div().flex_1().min_h_0().flex().justify_center().child(body)
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Messenger, Scope};
    use gpui_kit::{TestAppContext, test::TestWindowExt};

    #[test]
    fn folders_and_spaces_exclude_invites_and_unrelated_rooms() {
        let mut room = crate::view::tests::room();
        room.folders = vec!["Work".into()];
        let scope = Scope::Folder("Work".into());
        assert!(scope.includes(&room));
        assert!(!Scope::Folder("Other".into()).includes(&room));
        assert!(!Scope::Archive.includes(&room));
        room.invited = true;
        assert!(!scope.includes(&room));
        room.invited = false;
        room.space = true;
        assert!(!Scope::All.includes(&room));
    }

    #[test]
    fn back_from_message_restores_filtered_results_until_account_reset() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.restored = true;
            v.preview = true;
            let mut room = crate::view::tests::room();
            room.folders.push("Work".into());
            v.current = Some(room.clone());
            v.replace_rooms(vec![room]);
            v.show_global(w, cx);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.input("private", cx);
            view.update(cx, |v, cx| {
                let g = v.global.as_mut().unwrap();
                g.scope = Scope::Folder("Work".into());
                g.hits.push(element_native::SearchHit {
                    room: v.rooms[0].id.clone(),
                    event: "$old".into(),
                    sender: "@a:test".into(),
                    timestamp: 7,
                    media: None,
                    preview: "private".into(),
                });
                v.previous_global = v.take_global_results();
                v.archive = Some(element_native::ArchiveHit {
                    target: "$old".into(),
                    posts: vec![],
                });
                cx.notify();
            });
            w.render_frame(cx);
            w.click("back-global", cx);
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                let g = v.global.as_ref().unwrap();
                assert_eq!(g.fields[0].read(cx).value().as_ref(), "private");
                assert!(g.scope == Scope::Folder("Work".into()));
                assert_eq!(g.hits[0].event, "$old");
                v.previous_global = v.take_global_results();
                v.clear_account(w, cx);
                assert!(v.previous_global.is_none());
            });
        });
    }

    #[test]
    fn global_search_drops_fields_on_account_reset_and_preserves_chat_draft_on_escape() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.restored = true;
            v.preview = true;
            v.draft
                .update(cx, |field, cx| field.set_value("draft", w, cx));
            let mut work = crate::view::tests::room();
            work.folders = vec!["Work".into()];
            v.replace_rooms(vec![work]);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click("global-search", cx);
            w.render_frame(cx);
            assert!(w.try_find("run-global").is_some());
            w.click("choose-scope", cx);
            w.render_frame(cx);
            w.click(("scope", 2usize), cx);
            w.render_frame(cx);
            assert!(w.try_find("scope-chats").is_some());
            view.update(cx, |v, cx| {
                v.global.as_ref().unwrap().fields[0].update(cx, |field, cx| field.focus(w, cx))
            });
            w.input("private", cx);
            w.press("escape", cx);
            assert!(view.read(cx).global.is_none());
            assert_eq!(view.read(cx).draft.read(cx).value().as_ref(), "draft");
            view.update(cx, |v, cx| {
                v.show_global(w, cx);
                let g = v.global.as_mut().unwrap();
                g.hits.push(element_native::SearchHit {
                    room: v.rooms[0].id.clone(),
                    event: "$old".into(),
                    sender: "@a:test".into(),
                    timestamp: 7,
                    media: None,
                    preview: "private".into(),
                });
                g.request = Some(std::sync::Arc::new(()));
                let pending = std::sync::Arc::downgrade(g.request.as_ref().unwrap());
                v.replace_rooms(vec![]);
                assert!(v.global.as_ref().unwrap().hits.is_empty());
                v.clear_account(w, cx);
                assert!(pending.upgrade().is_none());
            });
            assert!(view.read(cx).global.is_none());
        });
    }
}
