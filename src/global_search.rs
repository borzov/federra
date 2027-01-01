use super::*;
use crate::chat_header::HistoryFilter;
use component::date_picker::{DatePicker, DatePickerEvent, DatePickerState};
use element_native::{MediaKind, SearchHit, SearchIndex};
use gpui_kit::base::Disableable;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Scope {
    All,
    Archive,
    Room(String),
    Folder(String),
    Space(String, String),
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = messenger, no_json)]
pub(super) struct SearchScopeAction(Scope);

impl Scope {
    fn includes(&self, room: &Chat) -> bool {
        !room.invited
            && !room.space
            && match self {
                Self::All | Self::Space(..) => true,
                Self::Room(id) => *id == room.id,
                Self::Archive => room.archived,
                Self::Folder(name) => room.folders.contains(name),
            }
    }

    fn label(&self) -> String {
        match self {
            Self::All => tr::all_chats().into(),
            Self::Room(_) => tr::scope().into(),
            Self::Archive => tr::archive().into(),
            Self::Folder(name) => tr::folder_name(&name),
            Self::Space(_, name) => tr::space_name(&name),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab {
    #[default]
    All,
    Rooms,
    Authors,
    Messages,
}
impl Tab {
    fn label(self) -> &'static str {
        match self {
            Self::All => tr::all(),
            Self::Rooms => tr::chats(),
            Self::Authors => tr::authors(),
            Self::Messages => tr::messages(),
        }
    }
}
fn marked(text: &str, term: &str) -> StyledText {
    let mut ranges = Vec::new();
    if !term.is_empty() {
        let lower = text.to_lowercase();
        if lower.len() == text.len() {
            for (start, _) in lower.match_indices(term) {
                let range = start..start + term.len();
                if text.get(range.clone()).is_some() {
                    ranges.push((
                        range,
                        HighlightStyle {
                            background_color: Some(tone(0xffefd4).into()),
                            ..Default::default()
                        },
                    ));
                }
            }
        }
    }
    StyledText::new(text.to_owned()).with_highlights(ranges)
}

struct Row {
    room: String,
    tab: Tab,
    key: String,
    title: String,
    detail: String,
    stamp: String,
}
#[derive(Default)]
struct Remote {
    pending: Option<Arc<()>>,
    hits: Vec<(SearchHit, element_native::ArchiveHit)>,
    next: Option<String>,
    enabled: bool,
    failed: bool,
}
impl Remote {
    fn extend(&mut self, page: element_native::ServerPage) {
        self.enabled = true;
        self.next = page.next;
        for (h, context) in page.hits {
            if !self
                .hits
                .iter()
                .any(|(old, _)| old.room == h.room && old.event == h.event)
            {
                self.hits.push((h, context));
            }
        }
    }
}
pub(super) struct Global {
    blocked: Vec<String>,
    tab: Tab,
    author: Option<String>,
    names: HashMap<String, String>,
    authors: Vec<(String, String)>,
    remote: Remote,
    pub(super) date: Entity<DatePickerState>,
    filters: bool,
    scope: Scope,
    pub(super) choosing: bool,
    browsing: Option<BTreeSet<String>>,
    kind: Option<MediaKind>,
    index: Option<SearchIndex>,
    request: Option<Arc<()>>,
    hits: Vec<SearchHit>,
    more: bool,
    searched: bool,
    scroll: ScrollHandle,
    limit: usize,
}
impl Global {
    fn includes(&self, room: &Chat) -> bool {
        self.scope.includes(room)
            && self
                .browsing
                .as_ref()
                .is_none_or(|rooms| rooms.contains(&room.id))
    }
    pub(super) fn retain_rooms(&mut self, rooms: &[Chat]) {
        if let Scope::Space(id, _) = &self.scope
            && !rooms.iter().any(|r| r.id == *id && r.space && !r.invited)
        {
            self.scope = Scope::All;
            self.reset();
        }
        let allowed: std::collections::HashSet<_> = rooms
            .iter()
            .filter(|r| self.scope.includes(r))
            .map(|r| r.id.as_str())
            .collect();
        self.hits.retain(|h| allowed.contains(h.room.as_str()));
        self.remote
            .hits
            .retain(|(h, _)| allowed.contains(h.room.as_str()));
        self.authors
            .retain(|(_, room)| allowed.contains(room.as_str()));
        if let Some(index) = &mut self.index {
            index.retain_rooms(&allowed);
        }
    }
    fn reset(&mut self) {
        self.names.clear();
        self.request = None;
        self.remote = Remote::default();
        self.browsing = None;
        self.hits.clear();
        self.authors.clear();
        self.more = false;
        self.searched = false;
        self.scroll = Default::default();
        self.limit = 50;
    }
    fn messages(&self) -> Vec<(&SearchHit, bool)> {
        let mut hits: Vec<_> = self.hits.iter().map(|h| (h, false)).collect();
        if self.remote.enabled {
            let local: std::collections::HashSet<_> =
                self.hits.iter().map(|h| (&h.room, &h.event)).collect();
            for (h, _) in &self.remote.hits {
                if !local.contains(&(&h.room, &h.event)) {
                    hits.push((h, true));
                }
            }
            hits.sort_by_key(|(h, _)| std::cmp::Reverse(h.timestamp));
        }
        hits
    }
}
impl Messenger {
    pub(super) fn show_global(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.connection == Some(Connection::Expired) || self.inline_recording() {
            return;
        }
        self.focus_search(w, cx);
        if self.global.is_none() {
            self.begin_search(w, cx);
        } else if let Some(g) = &mut self.global {
            g.tab = Tab::All;
            if g.author.take().is_some() {
                self.run_global(false, w, cx);
            }
        }
    }
    fn begin_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let date = cx.new(|cx| {
            DatePickerState::new(w, cx).date_format(element_native::localize::date_formats().0)
        });
        cx.subscribe_in(&date, w, |v, input, _: &DatePickerEvent, w, cx| {
            if v.global.as_ref().is_some_and(|g| g.date == *input) {
                v.run_global(false, w, cx);
            }
        })
        .detach();
        self.global = Some(Global {
            blocked: self
                .session
                .as_ref()
                .map(|session| session.blocked_user_ids())
                .unwrap_or_default(),
            tab: Tab::All,
            author: None,
            names: HashMap::new(),
            authors: vec![],
            remote: Default::default(),
            date,
            filters: false,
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
            limit: 50,
        });
    }
    pub(super) fn refresh_search_blocks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.global.is_none() && self.archive.is_none() {
            return;
        }
        let Some(session) = &self.session else { return };
        let blocked = session.blocked_user_ids();
        if self
            .archive
            .as_ref()
            .is_some_and(|hit| hit.posts.iter().any(|post| blocked.contains(&post.sender)))
        {
            self.close_search();
        }
        if let Some(g) = &mut self.global
            && g.blocked != blocked
        {
            g.blocked = blocked;
            self.run_global(false, w, cx);
        }
    }

    pub(super) fn search_changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.search.read(cx).value().trim().is_empty()
            || self.connection == Some(Connection::Expired)
        {
            self.global = None;
            return;
        }
        if self.global.is_none() {
            self.begin_search(w, cx);
        }
        if let Some(g) = &mut self.global {
            g.author = None;
        }
        self.run_global(false, w, cx);
    }
    fn run_global(&mut self, older: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = &mut self.global else { return };
        if !older {
            g.reset();
            self.sidebar.search_choice = None;
        }
        cx.notify();
        if g.request.is_some() || self.connection == Some(Connection::Expired) {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        let query = if g.author.is_some() {
            String::new()
        } else {
            self.search.read(cx).value().trim().to_owned()
        };
        let date = g
            .date
            .read(cx)
            .date_time()
            .format("%Y-%m-%d")
            .unwrap_or_default();
        let Ok(filter) = HistoryFilter::new(g.author.as_deref().unwrap_or_default(), &date) else {
            return;
        };
        let before = g.hits.last().cloned();
        let kind = g.kind;
        let scope = g.scope.clone();
        let mut rooms: Vec<_> = self
            .rooms
            .iter()
            .filter(|r| scope.includes(r))
            .map(|r| r.id.clone())
            .collect();
        let token = Arc::downgrade(g.request.insert(Arc::new(())));
        let delay = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(if older {
                0
            } else {
                200
            }));
        cx.spawn_in(w, async move |this, cx| {
            delay.await;
            if token.strong_count() == 0 {
                return;
            }
            let Ok(index) =
                this.update_in(cx, |v, _, _| v.global.as_mut().and_then(|g| g.index.take()))
            else {
                return;
            };
            let pending = token.clone();
            let job = cx.background_spawn(async move {
                let mut index = index.unwrap_or_else(|| SearchIndex::new(&session));
                let browsing = if let Scope::Space(id, _) = scope {
                    let ids = session.local_space_rooms(&id)?;
                    rooms.retain(|id| ids.contains(id));
                    Some(rooms.iter().cloned().collect())
                } else {
                    None
                };
                let mut senders = HashMap::new();
                let hits = index.search(
                    &session,
                    &rooms,
                    &query,
                    before.as_ref(),
                    |h| {
                        let ok = kind.is_none_or(|k| h.media == Some(k))
                            && filter.matches(&h.sender, h.timestamp);
                        if ok && !older && !senders.contains_key(&h.sender) {
                            senders.insert(h.sender.clone(), h.room.clone());
                        }
                        ok
                    },
                    || pending.strong_count() == 0,
                )?;
                let names = session.search_names(&senders, || pending.strong_count() == 0);
                let term = query.to_lowercase();
                let mut authors: Vec<_> = senders
                    .into_iter()
                    .filter(|(id, _)| {
                        id.to_lowercase().contains(&term)
                            || names
                                .get(id)
                                .is_some_and(|n| n.to_lowercase().contains(&term))
                    })
                    .collect();
                authors.sort();
                Ok::<_, ChatError>((index, hits, browsing, names, authors))
            });
            let result = job.await;
            let _ = this.update_in(cx, |v, _, cx| {
                if token.strong_count() == 0 || v.connection == Some(Connection::Expired) {
                    return;
                }
                let Some(g) = &mut v.global else { return };
                g.request = None;
                match result {
                    Ok((index, mut hits, browsing, names, authors)) => {
                        g.browsing = browsing;
                        g.index = Some(index);
                        g.more = hits.len() > 50;
                        hits.truncate(50);
                        g.hits.extend(hits);
                        if older {
                            g.limit += 50;
                        }
                        if !older {
                            g.names = names;
                            g.authors = authors;
                        }
                        g.retain_rooms(&v.rooms);
                        g.searched = true;
                    }
                    Err(e) => v.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn server_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(g), Some(session)) = (&mut self.global, self.session.clone()) else {
            return;
        };
        let query = self.search.read(cx).value().trim().to_owned();
        if query.is_empty() || g.author.is_some() || g.remote.pending.is_some() || !g.searched {
            return;
        }
        let rooms: Vec<_> = self
            .rooms
            .iter()
            .filter(|r| !r.encrypted && g.includes(r))
            .map(|r| r.id.clone())
            .collect();
        let next = g.remote.next.clone();
        let pending = Arc::downgrade(g.remote.pending.insert(Arc::new(())));
        g.remote.failed = false;
        let job = cx.background_spawn(async move { session.search_server(query, &rooms, next) });
        cx.spawn_in(w, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |v, _, cx| {
                if pending.strong_count() == 0 || v.connection == Some(Connection::Expired) {
                    return;
                }
                let Some(g) = &mut v.global else { return };
                g.remote.pending = None;
                match result {
                    Ok(mut page) => {
                        let date = g
                            .date
                            .read(cx)
                            .date_time()
                            .format("%Y-%m-%d")
                            .unwrap_or_default();
                        let Ok(filter) = HistoryFilter::new("", &date) else {
                            return;
                        };
                        page.hits.retain(|(h, _)| {
                            g.kind.is_none_or(|k| h.media == Some(k))
                                && filter.matches(&h.sender, h.timestamp)
                                && v.rooms
                                    .iter()
                                    .any(|r| r.id == h.room && !r.encrypted && g.includes(r))
                        });
                        g.limit = g
                            .limit
                            .max(g.hits.len() + g.remote.hits.len() + page.hits.len());
                        g.remote.extend(page);
                    }
                    Err(_) => g.remote.failed = true,
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn clear_sidebar_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.global = None;
        self.sidebar.search_choice = None;
        self.search
            .update(cx, |field, cx| field.set_value("", w, cx));
        cx.notify();
    }

    fn open_search_result(
        &mut self,
        room: Chat,
        hit: Option<element_native::ArchiveHit>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_sidebar_search(w, cx);
        self.sidebar.select(0, None);
        self.open_at(room, hit, w, cx);
        self.focus_composer(w, cx);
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
                v.open_search_result(chat, Some(hit), w, cx);
            },
        );
    }

    fn change_scope(&mut self, scope: Scope, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(g) = &mut self.global {
            g.scope = scope;
            g.choosing = false;
            self.run_global(false, w, cx);
            cx.notify();
        }
    }

    pub(super) fn search_scope_action(
        &mut self,
        action: &SearchScopeAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_scope(action.0.clone(), w, cx);
    }

    fn scope_choices(&self) -> Vec<Scope> {
        let folders = self
            .rooms
            .iter()
            .filter(|r| !r.invited && !r.space)
            .flat_map(|r| r.folders.iter())
            .collect::<BTreeSet<_>>();
        [Scope::All, Scope::Archive]
            .into_iter()
            .chain(folders.into_iter().cloned().map(Scope::Folder))
            .chain(
                self.rooms
                    .iter()
                    .filter(|r| r.space && !r.invited)
                    .map(|r| Scope::Space(r.id.clone(), r.title.clone())),
            )
            .collect()
    }

    fn scope_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let choices = self.scope_choices();
        div()
            .id("search-scopes")
            .max_h(px(180.))
            .overflow_y_scroll()
            .children(choices.into_iter().enumerate().map(|(i, scope)| {
                let label = if self.global.as_ref().is_some_and(|g| g.scope == scope) {
                    format!("✓ {}", scope.label())
                } else {
                    scope.label()
                };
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
                            v.change_scope(scope.clone(), w, cx);
                        })),
                )
            }))
    }

    fn search_types(&self, g: &Global, cx: &Context<Self>) -> Div {
        let options = [
            (None, tr::all_search_results()),
            (Some(MediaKind::Photo), tr::photos()),
            (Some(MediaKind::Video), tr::video()),
            (Some(MediaKind::Document), tr::files()),
            (Some(MediaKind::Voice), tr::voice()),
            (Some(MediaKind::Audio), tr::audio()),
            (Some(MediaKind::Sticker), tr::stickers()),
        ];
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child({
                let trigger = Button::new("choose-scope")
                    .compact()
                    .label(format!("{} ▾", g.scope.label()))
                    .when(!matches!(g.scope, Scope::Room(_)), |b| b.primary());
                if cfg!(all(target_os = "macos", not(test))) {
                    let choices = self.scope_choices();
                    let active = g.scope.clone();
                    trigger
                        .on_click(move |event, w, cx| {
                            let menu = choices.iter().fold(
                                component::native_menu::NativeMenu::new(),
                                |menu, scope| {
                                    menu.menu_with_check(
                                        scope.label(),
                                        *scope == active,
                                        Box::new(SearchScopeAction(scope.clone())),
                                    )
                                },
                            );
                            menu.show(event.position(), w, cx);
                        })
                        .into_any_element()
                } else {
                    trigger
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(g) = &mut v.global {
                                g.choosing = !g.choosing;
                                cx.notify();
                            }
                        }))
                        .into_any_element()
                }
            })
            .when_some(
                self.current.as_ref().filter(|r| Scope::All.includes(r)),
                |d, room| {
                    let scope = Scope::Room(room.id.clone());
                    d.child(
                        Button::new("current-chat")
                            .compact()
                            .label(if g.scope == scope {
                                tr::this_chat()
                            } else {
                                tr::this_chat_scope()
                            })
                            .tooltip(room.title.clone())
                            .when(g.scope == scope, |b| b.primary())
                            .on_click(
                                cx.listener(move |v, _, w, cx| {
                                    v.change_scope(scope.clone(), w, cx)
                                }),
                            ),
                    )
                },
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
                            g.tab = Tab::Messages;
                            v.run_global(false, w, cx);
                            cx.notify();
                        }
                    }))
            }))
    }

    fn search_rows(&self, cx: &App) -> Vec<Row> {
        let Some(g) = &self.global else { return vec![] };
        let term = self.search.read(cx).value().trim().to_lowercase();
        let mut rows = vec![];
        if matches!(g.tab, Tab::All | Tab::Rooms)
            && (!matches!(g.scope, Scope::Space(..)) || g.browsing.is_some())
        {
            for chat in self
                .rooms
                .iter()
                .filter(|r| g.includes(r) && r.title.to_lowercase().contains(&term))
            {
                rows.push(Row {
                    tab: Tab::Rooms,
                    room: chat.id.clone(),
                    key: chat.id.clone(),
                    title: chat.title.clone(),
                    detail: if chat.encrypted {
                        tr::encrypted_chat()
                    } else {
                        tr::unencrypted_chat()
                    }
                    .into(),
                    stamp: String::new(),
                });
            }
        }
        if matches!(g.tab, Tab::All | Tab::Authors) {
            for (id, room) in &g.authors {
                rows.push(Row {
                    tab: Tab::Authors,
                    room: room.clone(),
                    key: id.clone(),
                    title: g.names.get(id).unwrap_or(id).clone(),
                    detail: id.clone(),
                    stamp: "›".into(),
                });
            }
        }
        if matches!(g.tab, Tab::All | Tab::Messages) {
            let messages = g.messages();
            if messages.is_empty() {
                return rows;
            }
            let rooms: HashMap<_, _> = self
                .rooms
                .iter()
                .filter(|r| g.includes(r))
                .map(|r| (r.id.as_str(), r))
                .collect();
            for (h, remote) in messages {
                let Some(room) = rooms.get(h.room.as_str()) else {
                    continue;
                };
                let sender = g.names.get(&h.sender).unwrap_or(&h.sender);
                let label = if remote { tr::server() } else { "" };
                rows.push(Row {
                    tab: Tab::Messages,
                    room: h.room.clone(),
                    key: h.event.clone(),
                    title: room.title.clone(),
                    detail: format!("{sender} · {}", h.preview.replace(['\n', '\r'], " ")),
                    stamp: format!("{label}{}", view::time(h.timestamp, true)),
                });
            }
        }
        rows
    }
    pub(super) fn move_global(&mut self, down: bool, cx: &mut Context<Self>) {
        let rows = self.search_rows(cx);
        if rows.is_empty() {
            return;
        }
        let last = rows.len() - 1;
        let current = rows
            .iter()
            .position(|row| Some(&row.key) == self.sidebar.search_choice.as_ref());
        let next = match (current, down) {
            (None, true) => 0,
            (None, false) => last,
            (Some(i), true) => (i + 1).min(last),
            (Some(i), false) => i.saturating_sub(1),
        };
        self.sidebar.search_choice = Some(rows[next].key.clone());
        let headings = 1 + rows[..=next]
            .windows(2)
            .filter(|pair| pair[0].tab != pair[1].tab)
            .count();
        if let Some(g) = &mut self.global {
            g.limit = g.limit.max(next + 1);
            g.scroll.scroll_to_item(next + headings);
        }
        cx.notify();
    }
    pub(super) fn choose_global(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.search_rows(cx).into_iter().find(|r| {
            self.sidebar
                .search_choice
                .as_ref()
                .is_none_or(|key| key == &r.key)
        }) {
            self.open_result(row.tab, &row.key, w, cx)
        }
    }
    fn open_result(&mut self, tab: Tab, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = &mut self.global else { return };
        if self.busy || self.connection == Some(Connection::Expired) {
            return;
        }
        match tab {
            Tab::Rooms => {
                if let Some(room) = self
                    .rooms
                    .iter()
                    .find(|r| r.id == key && g.includes(r))
                    .cloned()
                {
                    self.open_search_result(room, None, w, cx);
                }
            }
            Tab::Authors => {
                g.tab = Tab::Messages;
                g.author = Some(key.to_owned());
                self.run_global(false, w, cx);
            }
            Tab::Messages => {
                if let Some(hit) = g.hits.iter().find(|h| h.event == key) {
                    let room = hit.room.clone();
                    self.open_global_hit(room, key.into(), w, cx);
                } else if let Some((hit, context)) =
                    g.remote.hits.iter().find(|(h, _)| h.event == key)
                    && let Some(room) = self
                        .rooms
                        .iter()
                        .find(|r| r.id == hit.room && !r.encrypted && g.includes(r))
                        .cloned()
                {
                    let point = element_native::ArchiveHit {
                        target: key.into(),
                        posts: context.posts.clone(),
                    };
                    self.open_search_result(room, Some(point), w, cx);
                }
            }
            Tab::All => {}
        }
    }
    pub(super) fn global_view(&self, g: &Global, cx: &mut Context<Self>) -> Div {
        let rows = self.search_rows(cx);
        let mut list = div()
            .id("global-results")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&g.scroll);
        let term = self.search.read(cx).value().trim().to_lowercase();
        let font = self.appearance.font();
        let line = font + px(3.);
        let mut prior = Tab::All;
        let mut remaining = 0;
        let mut shown = 0;
        for (i, row) in rows.iter().enumerate() {
            let tab = row.tab;
            if tab != prior {
                prior = tab;
                shown = 0;
                let count = rows[i..].iter().take_while(|r| r.tab == tab).count();
                list = list.child(
                    div()
                        .px_4()
                        .pt_2()
                        .pb_1()
                        .text_size(font - px(1.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tone(0x567085))
                        .child(format!("{} · {count}", tab.label())),
                );
            }
            shown += 1;
            if shown > g.limit {
                remaining += 1;
                continue;
            }
            let key = row.key.clone();
            list = list.child(
                div()
                    .id(("search-row", i))
                    .when(tab == Tab::Rooms, |d| {
                        Self::room_context(d, key.clone(), cx)
                    })
                    .test_support()
                    .role(Role::Button)
                    .aria_label(format!("{} · {}", row.title, row.detail))
                    .tab_index(0)
                    .mx(px(5.))
                    .px(px(9.))
                    .py(px(8.))
                    .rounded(px(12.))
                    .text_size(font)
                    .line_height(line)
                    .cursor_pointer()
                    .hover(|d| d.bg(tone(0xeff4f9)))
                    .focus_visible(|d| d.bg(tone(0xe6f2ff)))
                    .when(self.sidebar.search_choice.as_ref() == Some(&key), |d| {
                        d.bg(tone(0xe6f2ff))
                    })
                    .flex()
                    .items_center()
                    .gap(px(11.))
                    .child(
                        self.search_portrait(
                            &row.room,
                            (tab == Tab::Authors).then_some(&row.key),
                            &row.title,
                            cx,
                        )
                        .flex_none(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(font + px(1.))
                                            .line_height(line + px(1.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(marked(&row.title, &term)),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(font - px(1.))
                                            .text_color(tone(0x718196))
                                            .child(row.stamp.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(font)
                                    .line_height(line)
                                    .text_color(tone(0x718196))
                                    .child(marked(&row.detail, &term)),
                            ),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| v.open_result(tab, &key, w, cx))),
            );
        }
        if remaining > 0 {
            list = list.child(
                Button::new("expand-results")
                    .compact()
                    .ghost()
                    .label(tr::show_more_remaining(&remaining))
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(g) = &mut v.global {
                            g.limit += 50;
                            cx.notify();
                        }
                    })),
            );
        }
        if rows.is_empty() {
            list = list.child(
                div()
                    .id("empty-chats")
                    .test_support()
                    .p_4()
                    .text_color(tone(0x567085))
                    .child(if g.request.is_some() {
                        tr::searching()
                    } else {
                        tr::no_matches()
                    }),
            );
        }
        let messages = matches!(g.tab, Tab::All | Tab::Messages);
        if messages && g.more && remaining == 0 {
            list = list.child(
                Button::new("more-local")
                    .ghost()
                    .disabled(g.request.is_some())
                    .label(tr::show_more())
                    .on_click(cx.listener(|v, _, w, cx| v.run_global(true, w, cx))),
            );
        }
        let footer = if messages
            && g.author.is_none()
            && g.searched
            && self.rooms.iter().any(|r| !r.encrypted && g.includes(r))
            && !self.search.read(cx).value().trim().is_empty()
        {
            Some(
                div()
                    .border_t_1()
                    .border_color(tone(0xe4e9ef))
                    .px_3()
                    .text_center()
                    .py_2()
                    .when(g.remote.failed, |d| {
                        d.child(tr::server_search_unavailable())
                    })
                    .when(!g.remote.enabled || g.remote.next.is_some(), |d| {
                        d.child(
                            Button::new("search-server")
                                .text_color(tone(0x146fc8))
                                .ghost()
                                .compact()
                                .disabled(g.remote.pending.is_some())
                                .label(if g.remote.pending.is_some() {
                                    tr::searching()
                                } else if g.remote.enabled {
                                    tr::more_from_server()
                                } else {
                                    tr::also_search_server()
                                })
                                .tooltip(tr::send_the_query_to_your_server_for())
                                .on_click(cx.listener(|v, _, w, cx| v.server_search(w, cx))),
                        )
                    })
                    .when(g.remote.enabled, |d| {
                        d.child(
                            Button::new("stop-server")
                                .ghost()
                                .compact()
                                .label(tr::disconnect_server())
                                .on_click(cx.listener(|v, _, _, cx| {
                                    if let Some(g) = &mut v.global {
                                        g.remote = Default::default();
                                        cx.notify();
                                    }
                                })),
                        )
                    }),
            )
        } else {
            None
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .text_size(font)
            .child(
                view::sidebar_tabs(self.appearance.motion, "search-indicator", g.tab as usize)
                    .opacity(self.motion.search)
                    .children(
                        [Tab::All, Tab::Rooms, Tab::Authors, Tab::Messages]
                            .into_iter()
                            .enumerate()
                            .map(|(i, tab)| {
                                view::sidebar_tab(("search-tab", i), tab.label(), tab == g.tab)
                                    .test_support()
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        if let Some(g) = &mut v.global {
                                            g.tab = tab;
                                            v.sidebar.search_choice = None;
                                            g.scroll = Default::default();
                                            if g.author.take().is_some() {
                                                v.run_global(false, w, cx);
                                            }
                                            v.focus_search(w, cx);
                                        }
                                    }))
                            }),
                    )
                    .child({
                        let active_filters = g.filters
                            || g.scope != Scope::All
                            || g.kind.is_some()
                            || g.date.read(cx).date_time().date().is_some();
                        view::tool(
                            "toggle-filters",
                            include_bytes!("icons/sliders-horizontal.svg"),
                            tr::filters(),
                        )
                        .when(active_filters, |b| b.bg(tone(0xe6f2ff)))
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(g) = &mut v.global {
                                g.filters = !g.filters;
                                g.choosing = false;
                                cx.notify();
                            }
                        }))
                    }),
            )
            .when_some(g.author.clone(), |d, id| {
                d.child(
                    Button::new("remove-author")
                        .compact()
                        .ghost()
                        .label(format!("{} ×", g.names.get(&id).unwrap_or(&id)))
                        .on_click(cx.listener(|v, _, w, cx| {
                            if let Some(g) = &mut v.global {
                                g.author = None;
                                g.tab = Tab::All;
                                v.run_global(false, w, cx);
                            }
                        })),
                )
            })
            .when(!g.filters && g.scope != Scope::All, |d| {
                let label = if let Scope::Room(id) = &g.scope {
                    self.rooms
                        .iter()
                        .find(|r| &r.id == id)
                        .map_or_else(|| id.clone(), |r| r.title.clone())
                } else {
                    g.scope.label()
                };
                d.child(
                    Button::new("reset-scope")
                        .compact()
                        .ghost()
                        .accessibility_label(tr::search_all_chats())
                        .tooltip(label.clone())
                        .child(div().truncate().child(label))
                        .child("×")
                        .on_click(cx.listener(|v, _, w, cx| v.change_scope(Scope::All, w, cx))),
                )
            })
            .when(!g.filters && g.kind.is_some(), |d| {
                let kind_label = match g.kind.unwrap() {
                    element_native::MediaKind::Photo => tr::photos(),
                    element_native::MediaKind::Video => tr::video(),
                    element_native::MediaKind::Document => tr::files(),
                    element_native::MediaKind::Voice => tr::voice(),
                    element_native::MediaKind::Audio => tr::audio(),
                    element_native::MediaKind::Sticker => tr::stickers(),
                };
                d.child(
                    Button::new("reset-kind")
                        .compact()
                        .ghost()
                        .label(format!("{kind_label} ×"))
                        .on_click(cx.listener(|v, _, w, cx| {
                            if let Some(g) = &mut v.global {
                                g.kind = None;
                                v.run_global(false, w, cx);
                            }
                        })),
                )
            })
            .when(
                !g.filters && g.date.read(cx).date_time().date().is_some(),
                |d| {
                    let date_label = g
                        .date
                        .read(cx)
                        .date_time()
                        .format(element_native::localize::date_formats().0)
                        .unwrap_or_default();
                    d.child(
                        Button::new("reset-date")
                            .compact()
                            .ghost()
                            .label(format!("{date_label} ×"))
                            .on_click(cx.listener(|v, _, w, cx| {
                                let fresh = cx.new(|cx| {
                                    DatePickerState::new(w, cx)
                                        .date_format(element_native::localize::date_formats().0)
                                });
                                cx.subscribe_in(
                                    &fresh,
                                    w,
                                    |v, input, _: &DatePickerEvent, w, cx| {
                                        if v.global.as_ref().is_some_and(|g| g.date == *input) {
                                            v.run_global(false, w, cx);
                                        }
                                    },
                                )
                                .detach();
                                if let Some(g) = &mut v.global {
                                    g.date = fresh;
                                    v.run_global(false, w, cx);
                                }
                            })),
                    )
                },
            )
            .when(g.filters, |d| {
                d.child(
                    div()
                        .id("global-filters")
                        .test_support()
                        .max_h(px(205.))
                        .overflow_y_scroll()
                        .px_3()
                        .pb_2()
                        .on_action(cx.listener(|v, _: &base::actions::Cancel, w, cx| {
                            v.focus_search(w, cx);
                            v.escape(w, cx);
                        }))
                        .child(self.search_types(g, cx))
                        .when(g.choosing, |d| d.child(self.scope_menu(cx)))
                        .child(
                            DatePicker::new(&g.date)
                                .cleanable(true)
                                .placeholder(tr::date())
                                .accessibility_label(tr::message_date()),
                        ),
                )
            })
            .child(list)
            .children(footer)
            .child(
                div()
                    .text_size(font - px(1.))
                    .text_center()
                    .text_color(tone(0x567085))
                    .py_1()
                    .child(if g.remote.enabled {
                        tr::device_and_server_duplicates_hidden()
                    } else if g.request.is_some() {
                        tr::searching_on_device()
                    } else {
                        tr::on_device_select_enter_open()
                    }),
            )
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
    fn search_scopes_keep_the_query_and_filters_start_collapsed() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.restored = true;
            v.preview = true;
            let room = crate::view::tests::room();
            v.current = Some(room.clone());
            v.replace_rooms(vec![room]);
            v.show_global(w, cx);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.input("Alps", cx);
            assert!(w.try_find("global-filters").is_none());
            w.click("toggle-filters", cx);
            w.render_frame(cx);
            assert!(w.try_find("global-filters").is_some());
            w.click("current-chat", cx);
            w.render_frame(cx);
            let g = view.read(cx).global.as_ref().unwrap();
            let mut room = crate::view::tests::room();
            assert!(g.scope.includes(&room));
            room.id = "!other:example.org".into();
            assert!(!g.scope.includes(&room));
            w.click("toggle-filters", cx);
            w.render_frame(cx);
            w.click("reset-scope", cx);
            w.render_frame(cx);
            assert!(view.read(cx).global.as_ref().unwrap().scope == super::Scope::All);
            w.click(("search-tab", 1usize), cx);
            w.render_frame(cx);
            assert!(view.read(cx).global.as_ref().unwrap().tab == super::Tab::Rooms);
            assert_eq!(view.read(cx).search.read(cx).value().as_ref(), "Alps");
            w.click("clear-sidebar-search", cx);
            w.render_frame(cx);
            assert!(view.read(cx).global.is_none());
            assert!(view.read(cx).search.read(cx).value().is_empty());
            assert!(w.try_find("clear-sidebar-search").is_none());
            assert!(w.try_find(("filter", 0usize)).is_some());
        });
    }

    #[test]
    fn sidebar_search_clears_after_selecting_a_room_or_server_hit() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.restored = true;
            v.preview = true;
            let mut room = crate::view::tests::room();
            room.encrypted = false;
            v.replace_rooms(vec![room]);
            v.focus_search(w, cx);
            v
        });
        let tab = cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("clear-sidebar-search").is_none());
            let tab = w.find(("filter", 0usize)).bounds();
            w.input("room", cx);
            tab
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            let search = w.find(("search-tab", 0usize)).bounds();
            assert_eq!(tab.top(), search.top());
            assert_eq!(tab.size.height, search.size.height);
            w.right_click(("search-row", 0usize), cx);
            let v = view.read(cx);
            assert_eq!(v.room_menu.as_ref().map(|m| &m.0), Some(&v.rooms[0].id));
            assert_eq!(v.search.read(cx).value().as_ref(), "room");
            view.update(cx, |v, cx| v.escape(w, cx));
            w.render_frame(cx);
            w.click(("search-row", 0usize), cx);
            w.render_frame(cx);
            assert!(view.read(cx).global.is_none());
            assert!(view.read(cx).search.read(cx).value().is_empty());
            view.update(cx, |v, cx| v.focus_search(w, cx));
            w.input("other", cx);
        });
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                let g = v.global.as_mut().unwrap();
                g.tab = super::Tab::Messages;
                g.remote.extend(element_native::ServerPage {
                    hits: vec![(
                        element_native::SearchHit {
                            room: v.rooms[0].id.clone(),
                            event: "$msg".into(),
                            sender: "@a:test".into(),
                            timestamp: 7,
                            media: None,
                            preview: "other".into(),
                        },
                        element_native::ArchiveHit {
                            target: "$msg".into(),
                            posts: vec![],
                        },
                    )],
                    next: None,
                });
                v.move_global(true, cx);
                v.choose_global(w, cx);
                assert!(v.global.is_none() && v.sidebar.search_choice.is_none());
                assert!(v.search.read(cx).value().is_empty());
            });
        });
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
                assert_eq!(v.search.read(cx).value().as_ref(), "private");
                assert!(g.scope == Scope::Folder("Work".into()));
                assert_eq!(g.hits[0].event, "$old");

                v.clear_account(w, cx);
                assert!(v.global.is_none());
            });
        });
    }

    #[test]
    fn typing_in_sidebar_groups_results_deduplicates_server_and_keeps_draft() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.restored = true;
            v.replace_rooms(vec![crate::view::tests::room()]);
            v.draft
                .update(cx, |field, cx| field.set_value("draft", w, cx));
            v.focus_search(w, cx);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("global-search").is_none());
            w.input("room", cx);
        });
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                let g = v
                    .global
                    .as_mut()
                    .expect("typing activates universal search");
                let room = v.rooms[0].id.clone();
                let sender = "@room:test".to_string();
                g.authors.push((sender.clone(), room.clone()));
                let hit = element_native::SearchHit {
                    room,
                    event: "$hit".into(),
                    sender,
                    timestamp: 2,
                    media: None,
                    preview: "room".into(),
                };
                g.hits.push(hit.clone());
                g.remote.extend(element_native::ServerPage {
                    hits: vec![(
                        hit,
                        element_native::ArchiveHit {
                            target: "$hit".into(),
                            posts: vec![],
                        },
                    )],
                    next: None,
                });
                let mut other = g.hits[0].clone();
                other.room = "!other:test".into();
                other.timestamp += 1;
                g.remote.hits.push((
                    other,
                    element_native::ArchiveHit {
                        target: "$hit".into(),
                        posts: vec![],
                    },
                ));
                let messages = g.messages();
                assert_eq!(messages.len(), 2);
                assert_eq!(messages[0].0.room, "!other:test");
                assert!(messages[0].1);
                assert!(!messages[1].1);
                // The second room is outside this account's chat list.
                let rows = v.search_rows(cx);
                assert_eq!(rows.len(), 3);
                assert!(
                    rows[0].tab == super::Tab::Rooms
                        && rows[1].tab == super::Tab::Authors
                        && rows[2].tab == super::Tab::Messages
                );
                v.move_global(true, cx);
                v.move_global(true, cx);
                v.choose_global(w, cx);
                let g = v.global.as_ref().unwrap();
                assert_eq!(g.author.as_deref(), Some("@room:test"));
                assert!(!g.remote.enabled);
                v.escape(w, cx);
                assert!(v.global.is_none());
                assert_eq!(v.draft.read(cx).value().as_ref(), "draft");
            });
        });
    }
}
