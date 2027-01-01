//! Desktop layout and controls.
use super::*;
use appearance::Readers;
use component::Sizable;
use std::rc::Rc;

#[derive(Default)]
pub(super) struct SidebarState {
    pub(super) filter: usize,
    pub(super) selected_folder: Option<String>,
    pub(super) search_choice: Option<String>,
    rooms_scroll: [UniformListScrollHandle; 5],
    pub(super) search_scroll: UniformListScrollHandle,
    cache: std::cell::RefCell<Option<SidebarCache>>,
}

impl SidebarState {
    pub(super) fn select(&mut self, filter: usize, folder: Option<String>) {
        self.filter = filter;
        self.selected_folder = folder;
    }
}

struct SidebarCache {
    filter: usize,
    query: String,
    indices: Rc<[usize]>,
}

// Lucide shapes from prototype/icons.js, see prototype/LUCIDE-LICENSE.
pub(super) fn tool(id: impl Into<ElementId>, data: &'static [u8], label: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .compact()
        .icon(component::Icon::default().data(data))
        .accessibility_label(label)
        .tooltip(label)
}

pub(super) fn toolbar_button(id: &'static str, data: &'static [u8], label: &'static str) -> Button {
    tool(id, data, label)
        .with_size(px(23.))
        .size(px(32.))
        .rounded_full()
}

pub(super) const COMPACT_WIDTH: f32 = 760.;

pub(super) const WINDOW_CONTROLS_INSET: Pixels = px(84.);

pub(super) fn window_header(lights: bool) -> Div {
    drawer::title_row(px(54.))
        .px(px(12.))
        .when(lights, |d| d.pl(WINDOW_CONTROLS_INSET))
        .gap(px(7.))
        .bg(tone(0xffffff))
}

pub(super) fn sidebar_tabs(mode: motion::Mode, key: &'static str, selected: usize) -> Div {
    // Measure the actual labels so the underline also fits custom fonts and translations.
    let bounds = Rc::new(std::cell::RefCell::new(Vec::<Bounds<Pixels>>::new()));
    let positions = bounds.clone();
    div()
        .relative()
        .on_children_prepainted(move |children, _, _| *positions.borrow_mut() = children)
        .child(
            canvas(
                |_, _, _| (),
                move |_, _, w, cx| {
                    let (previous, t) = mode.sample(w, key, selected, 145, cx);
                    let items = bounds.borrow();
                    // The absolute canvas is the first child.
                    let Some(to) = items.get(selected + 1) else {
                        return;
                    };
                    let from = items.get(previous + 1).unwrap_or(to);
                    let x = from.origin.x + (to.origin.x - from.origin.x) * t;
                    let width = from.size.width + (to.size.width - from.size.width) * t;
                    w.paint_quad(fill(
                        Bounds::new(point(x, to.bottom() - px(3.)), size(width, px(3.))),
                        tone(0x2484e8),
                    ));
                },
            )
            .absolute()
            .inset_0(),
        )
        .flex()
        .justify_between()
        .items_center()
        .gap(px(14.))
        .min_w_full()
        .px_4()
        .border_b_1()
        .border_color(tone(0xe6ecf2))
}

pub(super) fn sidebar_tab(
    id: (&'static str, usize),
    name: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    let name = name.into();
    div()
        .id(id)
        .tab_index(0)
        .role(Role::Button)
        .aria_label(name.clone())
        .aria_selected(selected)
        .cursor_pointer()
        .flex_none()
        .whitespace_nowrap()
        .py_3()
        .text_size(rems(1.))
        .text_color(tone(if selected { 0x2484e8 } else { 0x718196 }))
        .border_b(px(3.))
        .border_color(transparent_black())
        .hover(|d| d.text_color(tone(0x146fc8)))
        .focus_visible(|d| d.bg(tone(0xe6f2ff)))
        .child(name)
}

fn room_line(text: &str) -> String {
    // GPUI truncates long lines but still lays out explicit line breaks.
    if text.contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        text.to_owned()
    }
}

fn draft_preview(draft: &Draft) -> Option<&str> {
    if draft
        .html
        .as_ref()
        .is_some_and(|h| h.contains("data-mx-spoiler"))
    {
        return Some(tr::spoiler());
    }
    draft
        .text
        .trim()
        .lines()
        .next()
        .map(str::trim_end)
        .or_else(|| draft.reply.as_ref().map(|_| tr::reply_preview()))
}

fn grouped(a: &Post, b: &Post) -> bool {
    a.system.is_none()
        && b.system.is_none()
        && a.sender == b.sender
        && a.mine == b.mine
        && a.timestamp != 0
        && b.timestamp
            .checked_sub(a.timestamp)
            .is_some_and(|dt| dt < 300_000)
        && a.reactions.is_empty()
        && b.reply_to.is_none()
        && a.thread_root == b.thread_root
        && a.thread_replies == 0
        && b.thread_replies == 0
        && a.poll.is_none()
        && b.poll.is_none()
}

pub(super) use element_native::export::local_time;

pub(super) fn time(ms: u64, sidebar: bool) -> String {
    if ms == 0 {
        return String::new();
    }
    local_time(ms)
        .map(|local| {
            local
                .strftime(
                    if !sidebar || local.date() == jiff::ZonedDateTime::now().date() {
                        "%H:%M"
                    } else {
                        element_native::localize::date_formats().1
                    },
                )
                .to_string()
        })
        .unwrap_or_default()
}

impl Messenger {
    pub(super) fn error_banner(&self) -> Option<Div> {
        if self.error.is_none() && element_native::cleanup_pending() {
            return Some(
                div()
                    .p_2()
                    .bg(tone(0xffede9))
                    .text_color(tone(0xa93324))
                    .child(tr::some_local_files_remain_close_your_player()),
            );
        }
        self.error.as_ref().map(|e| {
            div()
                .bg(tone(0xffede9))
                .p_2()
                .text_color(tone(0xa93324))
                .child(e.to_string())
        })
    }

    pub(super) fn filtered_chats(&self, cx: &App) -> impl Iterator<Item = &Chat> {
        self.visible_rooms(cx).map(|i| &self.rooms[i])
    }

    pub(super) fn search_result(&self, cx: &App) -> Option<&Chat> {
        self.filtered_chats(cx).find(|room| {
            self.sidebar
                .search_choice
                .as_ref()
                .is_none_or(|id| id == &room.id)
        })
    }

    pub(super) fn room_list_scroll(&self, cx: &App) -> &UniformListScrollHandle {
        if self.search.read(cx).value().trim().is_empty()
            && self.sidebar.filter < self.sidebar.rooms_scroll.len()
        {
            &self.sidebar.rooms_scroll[self.sidebar.filter]
        } else {
            &self.sidebar.search_scroll
        }
    }

    fn sidebar_folders(&self) -> Vec<String> {
        let mut folders = std::collections::BTreeSet::new();
        for room in &self.rooms {
            if !room.invited && !room.space && !room.archived {
                for folder in &room.folders {
                    folders.insert(folder.clone());
                }
            }
        }
        folders.into_iter().collect()
    }

    fn move_result(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.global.is_some() {
            return self.move_global(down, cx);
        }
        let rooms: Vec<_> = self.visible_rooms(cx).collect();
        if rooms.is_empty() {
            return;
        }
        let last = rooms.len() - 1;
        let current = self
            .sidebar
            .search_choice
            .as_ref()
            .and_then(|id| rooms.iter().position(|&i| self.rooms[i].id == *id));
        let next = match (current, down) {
            (None, true) => 0,
            (None, false) => last,
            (Some(i), true) => (i + 1).min(last),
            (Some(i), false) => i.saturating_sub(1),
        };
        self.sidebar.search_choice = Some(self.rooms[rooms[next]].id.clone());
        self.room_list_scroll(cx)
            .scroll_to_item(next, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn visible_rooms(&self, cx: &App) -> impl Iterator<Item = usize> {
        let query = self.search.read(cx).value();
        let custom_folder = (self.sidebar.filter >= 5)
            .then(|| self.sidebar_folders().get(self.sidebar.filter - 5).cloned())
            .flatten();
        let filter = self.sidebar.filter;
        self.rooms
            .iter()
            .enumerate()
            .filter(move |(_, c)| {
                if let Some(folder) = custom_folder.as_deref() {
                    !c.invited && !c.space && !c.archived && c.folders.iter().any(|f| f == folder)
                } else {
                    element_native::room_matches_filter(
                        filter as u32,
                        c.invited,
                        c.space,
                        c.archived,
                        c.direct,
                        c.unread.max(u64::from(c.marked_unread)),
                        c.favourite,
                    )
                }
            })
            .filter(move |(_, chat)| element_native::room_title_matches(&chat.title, &query))
            .map(|(i, _)| i)
    }

    pub(super) fn room_row(
        &self,
        chat: &Chat,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let active = self
            .sidebar
            .search_choice
            .as_ref()
            .or_else(|| self.current.as_ref().map(|c| &c.id))
            == Some(&chat.id);
        let room = chat.clone();
        let target = chat.id.clone();
        let draft = self
            .drafts
            .get(&chat.id)
            .and_then(draft_preview)
            .filter(|_| !chat.invited);
        let subtitle = if chat.invited {
            tr::invitation()
        } else if self.appearance.hide_preview {
            ""
        } else {
            draft
                .or(chat.preview.as_deref())
                .or(chat.topic.as_deref())
                .unwrap_or_default()
        };
        let font = self.appearance.font();
        let line = font + px(3.);
        let mode = self.appearance.motion;
        let (row, hover) = motion::hover(
            mode,
            w,
            cx,
            format!("hover-room-{}", chat.id),
            div().id(format!("room-{}", chat.id)),
        );
        let selected = mode.scalar(
            w,
            format!("selected-room-{}", chat.id),
            f32::from(active),
            160,
            cx,
        );
        let (old, t) = mode.sample(w, format!("badge-{}", chat.id), chat.unread, 110, cx);
        let count = if chat.unread == 0 { old } else { chat.unread };
        let row = row.when(!chat.invited && !chat.space, |d| {
            Self::room_context(d, target, cx)
        });
        row.test_support()
            .tab_index(0)
            .role(Role::Button)
            .aria_label(chat.title.clone())
            .aria_selected(active)
            .w_full()
            .when(chat.unread > 0, |d| {
                d.aria_description(crate::tr::unread_messages(chat.unread))
            })
            .border_2()
            .border_color(rgba(0))
            .focus_visible(|s| s.border_color(tone(0x174c86)))
            .flex()
            .items_center()
            .gap(px(11.))
            .px(px(9.))
            .rounded(px(12.))
            .h(line * 3. + px(24.))
            .text_size(font)
            .line_height(line)
            .cursor_pointer()
            .bg(if active {
                // Keep white labels legible from the first selected frame.
                tone(0x1976d2).blend(rgb(0x101e38).alpha(0.36 * (1. - selected)))
            } else {
                tone(0xffffff).blend(tone(0xeef5fa).alpha((hover * 0.75).max(selected)))
            })
            .text_color(if active {
                rgb(0xffffff)
            } else {
                tone(0x101010)
            })
            .child(self.avatar(chat, 46., cx))
            .child(
                div()
                    .id("room-text")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(font + px(1.))
                                            .line_height(line + px(1.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(room_line(&chat.title)),
                                    )
                                    .when(chat.favourite && !chat.invited && !chat.space, |d| {
                                        d.child(
                                            svg()
                                                .data(include_bytes!("icons/star.svg"))
                                                .size(font - px(1.))
                                                .flex_none()
                                                .text_color(if active {
                                                    rgb(0xddebf7)
                                                } else {
                                                    tone(0x2484e8)
                                                }),
                                        )
                                    })
                                    .when(
                                        chat.alerts == element_native::Alerts::Silent
                                            && !chat.invited
                                            && !chat.space,
                                        |d| {
                                            d.child(
                                                div()
                                                    .id("room-muted")
                                                    .test_support()
                                                    .flex_none()
                                                    .aria_label(tr::notifications_muted())
                                                    .child(
                                                        svg()
                                                            .data(include_bytes!(
                                                                "icons/bell-off.svg"
                                                            ))
                                                            .size(font)
                                                            .text_color(if active {
                                                                rgb(0xddebf7)
                                                            } else {
                                                                tone(0x718196)
                                                            }),
                                                    ),
                                            )
                                        },
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(font - px(1.))
                                    .text_color(tone(if active { 0xe7f4ff } else { 0x718196 }))
                                    .child(time(chat.latest, true)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .h(line * 2.)
                            .gap_2()
                            .when(draft.is_some(), |row| {
                                row.child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if active {
                                            rgb(0xffffff)
                                        } else {
                                            tone(0xc43749)
                                        })
                                        .child(tr::draft()),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .line_clamp(2)
                                    .text_ellipsis()
                                    .text_color(tone(if active { 0xe7f4ff } else { 0x718196 }))
                                    .child(room_line(subtitle)),
                            )
                            .when(chat.mentioned && !chat.invited, |d| {
                                d.child(
                                    div()
                                        .id("unread-mention")
                                        .test_support()
                                        .self_end()
                                        .aria_label(tr::you_were_mentioned())
                                        .rounded_full()
                                        .size(line + px(4.))
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .bg(rgb(if active { 0xffffff } else { 0x2484e8 }))
                                        .text_color(rgb(if active { 0x146fc8 } else { 0xffffff }))
                                        .child("@"),
                                )
                            })
                            .when(count > 0, |d| {
                                let muted = chat.alerts == element_native::Alerts::Silent;
                                let badge_bg = if active {
                                    rgb(0xffffff)
                                } else if muted {
                                    rgb(if appearance::dark() {
                                        0x4b5563
                                    } else {
                                        0x9aa8b8
                                    })
                                } else {
                                    rgb(0x2484e8)
                                };
                                let badge_fg = if active { rgb(0x146fc8) } else { rgb(0xffffff) };
                                d.child(
                                    div()
                                        .opacity(if chat.unread == 0 {
                                            1. - t
                                        } else if old == 0 {
                                            t
                                        } else {
                                            1.
                                        })
                                        .self_end()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .min_w(line + px(4.))
                                        .h(line + px(4.))
                                        .rounded_full()
                                        .px(px(5.))
                                        .text_size(font - px(1.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .bg(badge_bg)
                                        .text_color(badge_fg)
                                        .child(count.to_string()),
                                )
                            })
                            .when(count == 0 && chat.marked_unread, |d| {
                                let muted = chat.alerts == element_native::Alerts::Silent;
                                let dot_bg = if active {
                                    rgb(0xffffff)
                                } else if muted {
                                    rgb(if appearance::dark() {
                                        0x4b5563
                                    } else {
                                        0x9aa8b8
                                    })
                                } else {
                                    rgb(0x2484e8)
                                };
                                d.child(
                                    div()
                                        .id("marked-unread-dot")
                                        .self_end()
                                        .mb(px(3.))
                                        .size(px(10.))
                                        .flex_none()
                                        .rounded_full()
                                        .bg(dot_bg),
                                )
                            }),
                    ),
            )
            .on_click(cx.listener(move |view, _, w, cx| view.open(room.clone(), w, cx)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum RoomMenuCmd {
    Info,
    ToggleUnread,
    Favourite,
    Mute,
    Edit,
    Archive,
    CopyId,
    Leave,
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = messenger, no_json)]
struct RoomMenuAction(String, RoomMenuCmd);

impl Messenger {
    fn show_native_room_menu(
        &self,
        id: String,
        position: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self
            .rooms
            .iter()
            .find(|r| r.id == id && !r.invited && !r.space)
        else {
            return;
        };
        let muted = chat.alerts == element_native::Alerts::Silent;
        let mut menu = component::native_menu::NativeMenu::new()
            .menu_with_icon(
                tr::chat_information(),
                component::Icon::default().data(include_bytes!("icons/users.svg").as_slice()),
                Box::new(RoomMenuAction(id.clone(), RoomMenuCmd::Info)),
            )
            .menu_with_icon(
                if chat.marked_unread {
                    tr::mark_chat_as_read()
                } else {
                    tr::mark_as_unread()
                },
                component::Icon::default().data(if chat.marked_unread {
                    include_bytes!("icons/check-check.svg").as_slice()
                } else {
                    include_bytes!("icons/message-circle.svg").as_slice()
                }),
                Box::new(RoomMenuAction(id.clone(), RoomMenuCmd::ToggleUnread)),
            )
            .menu_with_icon(
                if chat.favourite {
                    tr::remove_from_favorites()
                } else {
                    tr::add_to_favorites()
                },
                component::Icon::default().data(include_bytes!("icons/star.svg").as_slice()),
                Box::new(RoomMenuAction(id.clone(), RoomMenuCmd::Favourite)),
            )
            .menu_with_icon(
                if muted {
                    tr::unmute()
                } else {
                    tr::mute_chat_action()
                },
                component::Icon::default().data(if muted {
                    include_bytes!("icons/bell.svg").as_slice()
                } else {
                    include_bytes!("icons/bell-off.svg").as_slice()
                }),
                Box::new(RoomMenuAction(id.clone(), RoomMenuCmd::Mute)),
            )
            .separator();
        if self.can_edit_group(chat) {
            menu = menu.menu_with_icon(
                tr::edit_chat(),
                component::Icon::default().data(include_bytes!("icons/pencil.svg").as_slice()),
                Box::new(RoomMenuAction(id.clone(), RoomMenuCmd::Edit)),
            );
        }
        menu = menu
            .menu_with_icon(
                if chat.archived {
                    tr::unarchive()
                } else {
                    tr::archive_chat()
                },
                component::Icon::default().data(include_bytes!("icons/archive.svg").as_slice()),
                Box::new(RoomMenuAction(id.clone(), RoomMenuCmd::Archive)),
            )
            .menu_with_icon(
                tr::copy_room_id(),
                component::Icon::default().data(include_bytes!("icons/copy.svg").as_slice()),
                Box::new(RoomMenuAction(id.clone(), RoomMenuCmd::CopyId)),
            )
            .separator()
            .menu_with_icon(
                tr::leave(),
                component::Icon::default().data(include_bytes!("icons/log-out.svg").as_slice()),
                Box::new(RoomMenuAction(id, RoomMenuCmd::Leave)),
            );
        menu.show(position, w, cx);
    }

    pub(super) fn room_context(
        row: Stateful<Div>,
        target: String,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let key_target = target.clone();
        row.on_key_down(cx.listener(move |v, e: &KeyDownEvent, w, cx| {
            if e.keystroke.key == "f10" && e.keystroke.modifiers.shift && !v.busy {
                v.open_room_menu(key_target.clone(), w.viewport_size().center(), w, cx);
                cx.stop_propagation();
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                if v.panel == Panel::Chats && !v.busy {
                    v.open_room_menu(target.clone(), e.position, w, cx);
                    cx.stop_propagation();
                }
            }),
        )
    }

    fn open_room_menu(
        &mut self,
        id: String,
        position: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_popups();
        if cfg!(all(target_os = "macos", not(test))) {
            let Some(chat) = self
                .rooms
                .iter()
                .find(|r| r.id == id && !r.invited && !r.space)
            else {
                return;
            };
            self.manager.rights = element_native::GroupPermissions::default();
            if chat.direct {
                self.show_native_room_menu(id, position, w, cx);
                return;
            }
            let Some(session) = self.session.clone() else {
                self.show_native_room_menu(id, position, w, cx);
                return;
            };
            let expected_session = session.clone();
            let room_for_bg = id.clone();
            cx.spawn_in(w, async move |this, cx| {
                let rights = cx
                    .background_spawn(async move { session.group_permissions(&room_for_bg) })
                    .await
                    .unwrap_or_default();
                let _ = this.update_in(cx, |v, w, cx| {
                    if v.panel == Panel::Chats
                        && !v.privacy.locked
                        && !v.busy
                        && v.session
                            .as_ref()
                            .is_some_and(|s| Arc::ptr_eq(s, &expected_session))
                        && v.rooms.iter().any(|r| r.id == id && !r.invited && !r.space)
                    {
                        v.manager.rights = rights;
                        v.show_native_room_menu(id, position, w, cx);
                    }
                });
            })
            .detach();
            return;
        }
        self.load_menu_rights(id.clone(), w, cx);
        self.room_menu = Some((id, position));
        cx.notify();
    }

    fn room_menu_action(
        &mut self,
        action: &RoomMenuAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use element_native::{Alerts, Manage};
        if self.privacy.locked
            || self.panel != Panel::Chats
            || self.busy
            || self.has_modal_overlay()
            || self.connection == Some(Connection::Expired)
        {
            return;
        }
        let Some(chat) = self
            .rooms
            .iter()
            .find(|r| r.id == action.0 && !r.invited && !r.space)
            .cloned()
        else {
            return;
        };
        match action.1 {
            RoomMenuCmd::Info => {
                self.manage(Manage::Room { id: chat.id }, String::new(), w, cx);
            }
            RoomMenuCmd::ToggleUnread => {
                if let Some(s) = self.session.clone() {
                    let unread = !chat.marked_unread;
                    self.run(
                        w,
                        cx,
                        move || s.set_unread(chat.id, unread),
                        |v, _, w, cx| v.refresh(w, cx),
                    );
                }
            }
            RoomMenuCmd::Favourite => {
                if let Some(s) = self.session.clone() {
                    self.run(
                        w,
                        cx,
                        move || s.set_favourite(chat.id, !chat.favourite),
                        |v, _, w, cx| v.refresh(w, cx),
                    );
                }
            }
            RoomMenuCmd::Mute => {
                let mode = if chat.alerts == Alerts::Silent {
                    Alerts::Default
                } else {
                    Alerts::Silent
                };
                if let Some(s) = self.session.clone() {
                    self.run(
                        w,
                        cx,
                        move || s.set_alerts(chat.id, mode),
                        |v, _, w, cx| v.refresh(w, cx),
                    );
                }
            }
            RoomMenuCmd::Edit => self.edit_group(chat, w, cx),
            RoomMenuCmd::Archive => {
                if let Some(s) = self.session.clone() {
                    self.run(
                        w,
                        cx,
                        move || {
                            s.manage(
                                Manage::Archive {
                                    id: chat.id,
                                    enabled: !chat.archived,
                                },
                                String::new(),
                            )
                            .map(|_| ())
                        },
                        |v, _, w, cx| v.refresh(w, cx),
                    );
                }
            }
            RoomMenuCmd::CopyId => {
                cx.write_to_clipboard(ClipboardItem::new_string(chat.id));
                self.mark_copied("toast-copy", cx);
            }
            RoomMenuCmd::Leave => {
                self.manage(Manage::Leave { id: chat.id }, String::new(), w, cx);
            }
        }
    }
}

impl Messenger {
    fn room_actions(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        use element_native::{Alerts, Manage};
        let (id, position) = self.room_menu.as_ref()?;
        let chat = self
            .rooms
            .iter()
            .find(|r| r.id == *id && !r.invited && !r.space)?;
        let muted = chat.alerts == Alerts::Silent;
        let item =
            |name,
             icon,
             label: &'static str,
             action: fn(&mut Self, Chat, &mut Window, &mut Context<Self>)| {
                let room = chat.clone();
                actions::menu_item((name, 0), icon, label)
                    .w_full()
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.room_menu = None;
                        cx.notify();
                        action(v, room.clone(), w, cx);
                    }))
            };
        Some(deferred(
            anchored()
                .position(*position)
                .snap_to_window_with_margin(px(8.))
                .child(
                    div()
                        .id("room-actions")
                        .tab_group()
                        .track_focus(&self.menu_focus)
                        .max_h(relative(0.94))
                        .overflow_y_scroll()
                        .test_support()
                        .occlude()
                        .bg(tone(0xf7f7f8))
                        .border_1()
                        .border_color(appearance::surface_border())
                        .rounded(px(14.))
                        .shadow_lg()
                        .w(px(242.))
                        .p(px(6.))
                        .flex()
                        .flex_col()
                        .on_mouse_down_out(cx.listener(|v, e: &MouseDownEvent, w, cx| {
                            v.room_menu = None;
                            if e.button == MouseButton::Left {
                                cx.stop_propagation();
                                w.prevent_default();
                            }
                            cx.notify();
                        }))
                        .child(item(
                            "room-info",
                            include_bytes!("icons/users.svg"),
                            tr::chat_information(),
                            |v, r, w, cx| {
                                v.manage(Manage::Room { id: r.id }, String::new(), w, cx);
                            },
                        ))
                        .child(item(
                            "room-unread",
                            if chat.marked_unread {
                                include_bytes!("icons/check-check.svg")
                            } else {
                                include_bytes!("icons/message-circle.svg")
                            },
                            if chat.marked_unread {
                                tr::mark_chat_as_read()
                            } else {
                                tr::mark_as_unread()
                            },
                            |v, r, w, cx| {
                                if let Some(s) = v.session.clone() {
                                    let unread = !r.marked_unread;
                                    v.run(
                                        w,
                                        cx,
                                        move || s.set_unread(r.id, unread),
                                        |v, _, w, cx| v.refresh(w, cx),
                                    );
                                }
                            },
                        ))
                        .child(item(
                            "room-star",
                            include_bytes!("icons/star.svg"),
                            if chat.favourite {
                                tr::remove_from_favorites()
                            } else {
                                tr::add_to_favorites()
                            },
                            |v, r, w, cx| {
                                if let Some(s) = v.session.clone() {
                                    v.run(
                                        w,
                                        cx,
                                        move || s.set_favourite(r.id, !r.favourite),
                                        |v, _, w, cx| v.refresh(w, cx),
                                    );
                                }
                            },
                        ))
                        .child(item(
                            "room-mute",
                            if muted {
                                include_bytes!("icons/bell.svg")
                            } else {
                                include_bytes!("icons/bell-off.svg")
                            },
                            if muted {
                                tr::unmute()
                            } else {
                                tr::mute_chat_action()
                            },
                            |v, r, w, cx| {
                                let mode = if r.alerts == Alerts::Silent {
                                    Alerts::Default
                                } else {
                                    Alerts::Silent
                                };
                                if let Some(s) = v.session.clone() {
                                    v.run(
                                        w,
                                        cx,
                                        move || s.set_alerts(r.id, mode),
                                        |v, _, w, cx| v.refresh(w, cx),
                                    );
                                }
                            },
                        ))
                        .child(drawer::separator().my(px(2.)))
                        .when(self.can_edit_group(chat), |d| {
                            d.child(item(
                                "room-edit",
                                include_bytes!("icons/pencil.svg"),
                                tr::edit_chat(),
                                Self::edit_group,
                            ))
                        })
                        .child(item(
                            "room-archive",
                            include_bytes!("icons/archive.svg"),
                            if chat.archived {
                                tr::unarchive()
                            } else {
                                tr::archive_chat()
                            },
                            |v, r, w, cx| {
                                if let Some(s) = v.session.clone() {
                                    v.run(
                                        w,
                                        cx,
                                        move || {
                                            s.manage(
                                                Manage::Archive {
                                                    id: r.id,
                                                    enabled: !r.archived,
                                                },
                                                String::new(),
                                            )
                                            .map(|_| ())
                                        },
                                        |v, _, w, cx| v.refresh(w, cx),
                                    );
                                }
                            },
                        ))
                        .child(item(
                            "room-copy",
                            include_bytes!("icons/copy.svg"),
                            tr::copy_room_id(),
                            |v, r, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(r.id));
                                v.mark_copied("toast-copy", cx);
                            },
                        ))
                        .child(drawer::separator().my(px(2.)))
                        .child(item(
                            "room-leave",
                            include_bytes!("icons/log-out.svg"),
                            tr::leave(),
                            |v, r, w, cx| {
                                v.manage(Manage::Leave { id: r.id }, String::new(), w, cx);
                            },
                        )),
                ),
        ))
    }

    pub(super) fn replace_rooms(&mut self, rooms: Vec<Chat>) {
        self.rooms_loading = None;
        if let Some(search) = &mut self.global {
            search.retain_rooms(&rooms);
        }
        if let Some((id, _)) = &self.room_menu
            && !rooms.iter().any(|r| r.id == *id && !r.invited && !r.space)
        {
            self.room_menu = None;
        }
        #[cfg(target_os = "macos")]
        if !self.in_settings {
            self.desktop.update_dock(&rooms);
        }
        self.rooms = rooms;
        self.validate_folder();
        self.sidebar.cache.take();
    }

    pub(super) fn validate_folder(&mut self) {
        let folders = self.sidebar_folders();
        if let Some(folder) = &self.sidebar.selected_folder {
            if let Some(pos) = folders.iter().position(|f| f == folder) {
                self.sidebar.filter = 5 + pos;
            } else {
                self.sidebar.selected_folder = None;
                self.sidebar.filter = 0;
            }
        } else if self.sidebar.filter >= 5 + folders.len() {
            self.sidebar.filter = 0;
        }
    }

    fn sidebar_indices(&self, cx: &App) -> Rc<[usize]> {
        let query = self.search.read(cx).value();
        if let Some(cache) = self.sidebar.cache.borrow().as_ref()
            && cache.filter == self.sidebar.filter
            && cache.query == query.trim()
        {
            return cache.indices.clone();
        }
        let indices: Rc<[usize]> = self.visible_rooms(cx).collect();
        self.sidebar.cache.replace(Some(SidebarCache {
            filter: self.sidebar.filter,
            query: query.trim().to_owned(),
            indices: indices.clone(),
        }));
        indices
    }

    fn sidebar(&self, width: Pixels, lights: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let indices = self.sidebar_indices(cx);
        let empty = if !indices.is_empty() {
            None
        } else if !self.search.read(cx).value().trim().is_empty() {
            Some(tr::no_chats_found())
        } else if self.connection == Some(Connection::Online) {
            Some(match self.sidebar.filter {
                1 => tr::no_direct_chats_yet(),
                2 => tr::no_groups_yet(),
                3 => tr::all_caught_up(),
                4 => tr::choose_add_to_favorites_in_the_chat(),
                _ => tr::start_a_new_chat(),
            })
        } else {
            None
        };
        let rows = uniform_list(
            "rooms",
            indices.len(),
            cx.processor(move |v, range: std::ops::Range<usize>, w, cx| {
                range
                    .filter_map(|i| v.rooms.get(*indices.get(i)?))
                    .map(|chat| div().px(px(5.)).py(px(1.)).child(v.room_row(chat, w, cx)))
                    .collect()
            }),
        )
        .track_scroll(self.room_list_scroll(cx));
        div()
            .flex()
            .flex_col()
            .w(width)
            .when(self.can_leave_room_info(), |d| {
                d.capture_any_mouse_down(cx.listener(|v, _, w, cx| {
                    if v.can_leave_room_info() {
                        v.close_drawer(w, cx);
                    }
                }))
            })
            .flex_none()
            .bg(tone(0xffffff))
            .border_r_1()
            .border_color(tone(0xe6ecf2))
            .child(
                window_header(lights)
                    .id("sidebar-header")
                    .test_support()
                    .child(
                        toolbar_button(
                            "folders",
                            include_bytes!("icons/menu.svg"),
                            tr::folders_and_archive(),
                        )
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.manage(element_native::Manage::Home, String::new(), w, cx)
                        })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(rems(14. / 13.))
                            .child(tr::chats()),
                    )
                    .when(self.connection == Some(Connection::Offline), |d| {
                        d.child(
                            toolbar_button(
                                "refresh",
                                include_bytes!("icons/refresh-cw.svg"),
                                tr::refresh(),
                            )
                            .on_click(cx.listener(|v, _, w, cx| {
                                if let Some(session) = &v.session {
                                    session.sync_feed().retry();
                                    v.refresh(w, cx);
                                }
                            })),
                        )
                    })
                    .when(!self.search_visible, |d| {
                        d.child(
                            toolbar_button(
                                "open-search",
                                include_bytes!("icons/search.svg"),
                                tr::search_chats(),
                            )
                            .on_click(cx.listener(|v, _, w, cx| v.focus_search(w, cx))),
                        )
                    })
                    .child(
                        toolbar_button(
                            "start",
                            include_bytes!("icons/square-pen.svg"),
                            tr::new_chat_title(),
                        )
                        .on_click(cx.listener(|v, _, w, cx| v.new_chat(w, cx))),
                    ),
            )
            .when(self.search_visible, |d| {
                d.child(
                    div()
                        .id("sidebar-search-pill")
                        .track_focus(&self.search.read(cx).focus_handle(cx))
                        .mx(px(13.))
                        .mt(px(2.))
                        .px(px(10.))
                        .min_h(px(32.))
                        .py_1()
                        .flex()
                        .items_center()
                        .gap_2()
                        .rounded_xl()
                        .border_1()
                        .border_color(rgba(0))
                        .in_focus(|d| d.border_color(tone(0x2484e8)))
                        .bg(tone(0xeff4f9))
                        .capture_action(cx.listener(|v, _: &component::input::MoveUp, _, cx| {
                            v.move_result(false, cx);
                            cx.stop_propagation();
                        }))
                        .capture_action(cx.listener(|v, _: &component::input::MoveDown, _, cx| {
                            v.move_result(true, cx);
                            cx.stop_propagation();
                        }))
                        .child(
                            svg()
                                .data(include_bytes!("icons/search.svg"))
                                .size(px(18.))
                                .text_color(tone(0x718196)),
                        )
                        .child(
                            Input::new(&self.search)
                                .text_size(rems(1.))
                                .appearance(false)
                                .flex_1()
                                .aria_label(tr::chats_authors_and_messages()),
                        )
                        .when(!self.search.read(cx).value().is_empty(), |d| {
                            d.child(
                                div()
                                    .id("clear-sidebar-search")
                                    .opacity(self.motion.clear)
                                    .test_support()
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .aria_label(tr::clear_search())
                                    .cursor_pointer()
                                    .flex_none()
                                    .size(px(22.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .focus_visible(|d| d.bg(tone(0xb7dcff)))
                                    .child(
                                        div()
                                            .rounded_full()
                                            .size(px(15.))
                                            .bg(tone(0x8496ab))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .data(include_bytes!("icons/x.svg"))
                                                    .size(px(13.))
                                                    .text_color(tone(0xffffff)),
                                            ),
                                    )
                                    .on_click(cx.listener(|v, _, w, cx| {
                                        v.clear_sidebar_search(w, cx);
                                        v.focus_search(w, cx);
                                    })),
                            )
                        }),
                )
            })
            .map(|d| {
                if let Some(g) = &self.global {
                    d.child(self.global_view(g, cx))
                } else {
                    let folders = self.sidebar_folders();
                    let tab_labels = [
                        SharedString::from(tr::all_chats_tab()),
                        SharedString::from(tr::direct()),
                        SharedString::from(tr::groups()),
                        SharedString::from(tr::new()),
                        SharedString::from(tr::favorites()),
                    ]
                    .into_iter()
                    .chain(folders.iter().cloned().map(SharedString::from));
                    d.child(
                        div().id("sidebar-tabs-scroll").overflow_x_scroll().child(
                            sidebar_tabs(
                                self.appearance.motion,
                                "filter-indicator",
                                self.sidebar.filter,
                            )
                            .children(tab_labels.enumerate().map(
                                |(i, name)| {
                                    let folder_name = (i >= 5).then(|| folders[i - 5].clone());
                                    sidebar_tab(("filter", i), name, self.sidebar.filter == i)
                                        .test_support()
                                        .on_click(cx.listener(move |v, _, _, cx| {
                                            v.sidebar.search_choice = None;
                                            v.sidebar.select(i, folder_name.clone());
                                            v.sidebar
                                                .search_scroll
                                                .scroll_to_item_strict(0, ScrollStrategy::Top);
                                            cx.notify()
                                        }))
                                },
                            )),
                        ),
                    )
                    .when(self.rooms.iter().any(|c| c.space && !c.invited), |d| {
                        d.child(
                            div().id("space-list").overflow_x_scroll().child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .px_2()
                                    .py_1()
                                    .child(
                                        Button::new("all-spaces")
                                            .compact()
                                            .ghost()
                                            .label(tr::spaces())
                                            .on_click(cx.listener(|v, _, w, cx| {
                                                v.manage(
                                                    element_native::Manage::Spaces,
                                                    String::new(),
                                                    w,
                                                    cx,
                                                )
                                            })),
                                    )
                                    .children(
                                        self.rooms.iter().filter(|r| r.space && !r.invited).map(
                                            |r| {
                                                let id = r.id.clone();
                                                Button::new(format!("space-{}", r.id))
                                                    .compact()
                                                    .label(r.title.clone())
                                                    .on_click(cx.listener(move |v, _, w, cx| {
                                                        v.manage(
                                                            element_native::Manage::SpaceCard {
                                                                id: id.clone(),
                                                            },
                                                            String::new(),
                                                            w,
                                                            cx,
                                                        )
                                                    }))
                                            },
                                        ),
                                    ),
                            ),
                        )
                    })
                    .when_some(empty, |d, message| {
                        d.child(
                            div()
                                .px_4()
                                .py_3()
                                .text_sm()
                                .text_color(tone(0x536980))
                                .id("empty-chats")
                                .test_support()
                                .child(message),
                        )
                    })
                    .child(rows.flex_1().min_h_0())
                }
            })
            .child({
                let account = self
                    .session
                    .as_ref()
                    .map(|s| s.device_label())
                    .unwrap_or_default();
                let user = account.split(" · ").next().unwrap_or_default();
                let display_name = self.settings_name.as_deref().unwrap_or_else(|| {
                    user.trim_start_matches('@')
                        .split(':')
                        .next()
                        .unwrap_or(user)
                });
                let initial = display_name
                    .chars()
                    .take(1)
                    .collect::<String>()
                    .to_uppercase();
                let font = self.appearance.font();
                div()
                    .id("sidebar-footer")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py(px(8.))
                    .border_t_1()
                    .border_color(tone(0xe6ecf2))
                    .child(
                        div()
                            .id("sidebar-profile")
                            .tab_index(0)
                            .role(Role::Button)
                            .aria_label(tr::switch_or_add_account())
                            .cursor_pointer()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px(px(4.))
                            .py(px(3.))
                            .rounded_lg()
                            .hover(|d| d.bg(tone(0xeff4f9)))
                            .focus_visible(|d| d.bg(tone(0xe6f2ff)))
                            .on_click(cx.listener(|v, _, w, cx| v.show_profiles(w, cx)))
                            .child(self.profile_photo(initial, cx).size(px(30.)).flex_none())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(font)
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tone(0x101010))
                                            .child(if display_name.is_empty() {
                                                tr::account().to_owned()
                                            } else {
                                                display_name.to_owned()
                                            }),
                                    )
                                    .when(!user.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .truncate()
                                                .text_size(font - px(2.))
                                                .text_color(tone(0x718196))
                                                .child(user.to_owned()),
                                        )
                                    }),
                            )
                            .child(
                                svg()
                                    .data(include_bytes!("icons/chevron-up.svg"))
                                    .size(px(14.))
                                    .text_color(tone(0x718196)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .flex_none()
                            .child(
                                toolbar_button(
                                    "spaces",
                                    include_bytes!("icons/layers.svg"),
                                    tr::spaces(),
                                )
                                .on_click(cx.listener(
                                    |v, _, w, cx| {
                                        v.manage(
                                            element_native::Manage::Spaces,
                                            String::new(),
                                            w,
                                            cx,
                                        )
                                    },
                                )),
                            )
                            .child(
                                toolbar_button(
                                    "account",
                                    include_bytes!("icons/settings.svg"),
                                    tr::settings_title(),
                                )
                                .on_click(cx.listener(|v, _, w, cx| v.open_settings(w, cx))),
                            ),
                    )
            })
    }

    pub(super) fn show_actions(
        &mut self,
        id: &str,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.editing.is_some() {
            return;
        }
        self.clear_popups();
        self.action_menu = Some((id.to_owned(), position));
        cx.notify();
    }

    pub(super) fn timeline_list(&self, viewport: Size<Pixels>, cx: &Context<Self>) -> Div {
        let list = list(
            self.scroll.clone(),
            cx.processor(|view, index, w, cx| view.timeline_row(index, w, cx)),
        )
        .size_full()
        .pb(px(12.));
        let unread_count = self
            .current
            .as_ref()
            .and_then(|c| self.rooms.iter().find(|r| r.id == c.id))
            .map_or(0, |r| r.unread);
        let root =
            div()
                .size_full()
                .relative()
                .child(list)
                .when(!self.scroll.is_following_tail(), |d| {
                    d.child(
                        div()
                            .absolute()
                            .right_3()
                            .bottom(px(12. - 4. * (1. - self.motion.latest)))
                            .opacity(self.motion.latest)
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.))
                            .occlude()
                            .when(unread_count > 0, |d| {
                                d.child(
                                    div()
                                        .rounded_full()
                                        .px(px(6.))
                                        .min_w(px(20.))
                                        .h(px(20.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .bg(tone(0x0064ce))
                                        .text_color(rgb(0xffffff))
                                        .shadow_md()
                                        .child(unread_count.to_string()),
                                )
                            })
                            .child(
                                div()
                                    .rounded_full()
                                    .bg(tone(0xffffff))
                                    .border_1()
                                    .border_color(appearance::surface_border())
                                    .shadow_lg()
                                    .p_1()
                                    .child(self.latest_button(cx)),
                            ),
                    )
                });
        let Some((id, position)) = &self.action_menu else {
            return root;
        };
        let Some((i, post)) = self.posts.iter().enumerate().find(|(_, p)| &p.id == id) else {
            return root;
        };
        root.child(deferred(
            anchored()
                .position(*position)
                .snap_to_window_with_margin(px(8.))
                .child(
                    div()
                        .id("message-actions")
                        .tab_group()
                        .track_focus(&self.menu_focus)
                        .test_support()
                        .occlude()
                        .bg(tone(0xf7f7f8))
                        .border_1()
                        .border_color(appearance::surface_border())
                        .rounded(px(14.))
                        .shadow_lg()
                        .w(px(268.).min(viewport.width - px(16.)))
                        .max_h(viewport.height - px(16.))
                        .overflow_y_scroll()
                        .p(px(6.))
                        .on_mouse_down_out(cx.listener(|v, ev: &MouseDownEvent, w, cx| {
                            v.action_menu = None;
                            v.pending_delete = None;
                            if ev.button == MouseButton::Left {
                                cx.stop_propagation();
                                w.prevent_default();
                            }
                            cx.notify();
                        }))
                        .child(self.message_actions(post, i, cx)),
                ),
        ))
    }

    pub(super) fn sender_name(&self, user: &str) -> String {
        self.people.names.get(user).cloned().unwrap_or_else(|| {
            user.trim_start_matches('@')
                .split(':')
                .next()
                .unwrap_or(user)
                .to_owned()
        })
    }

    fn quote_card(
        &self,
        blue: bool,
        target: &str,
        id: impl Into<ElementId>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let post = self.posts.iter().find(|p| p.id == target);
        let sender = post
            .map(|p| self.sender_name(&p.sender))
            .unwrap_or_else(|| tr::reply_to_message().into());
        let text = post
            .map(|p| {
                let body = if p.media.is_some() {
                    media_panel::label(p)
                } else {
                    rich_text::displayed(p).chars().take(120).collect()
                };
                p.protection.chat_preview(&body)
            })
            .unwrap_or_else(|| tr::original_message().into());
        let target = target.to_owned();
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .aria_label(tr::original_message())
            .cursor_pointer()
            .border_l(px(3.))
            .border_color(rgb(if blue { 0xe2f3ff } else { 0x2584d5 }))
            .rounded_md()
            .px(px(6.))
            .py(px(3.))
            .bg(rgba(if blue { 0x001d481f } else { 0x348eda14 }))
            .hover(|d| d.bg(rgba(if blue { 0xffffff24 } else { 0x348eda26 })))
            .focus_visible(|d| d.bg(rgba(if blue { 0xffffff33 } else { 0x348eda33 })))
            .text_size(self.appearance.message_size())
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if blue { rgb(0xe2f3ff) } else { rgb(0x11609b) })
                    .truncate()
                    .child(sender),
            )
            .child(div().truncate().child(text))
            .on_click(cx.listener(move |v, _, w, cx| v.jump_to_event(target.clone(), w, cx)))
    }

    pub(super) fn bubble(&self, mine: bool, selected: bool, found: bool, last: bool) -> Div {
        let (bg, text) = self.appearance.bubble_colors(mine);
        self.appearance
            .message_style(div())
            .rounded(px(16.))
            .when(mine, |d| d.rounded_br(px(4.)))
            .when(!mine, |d| d.rounded_bl(px(4.)))
            .px(px(11.))
            .py(px(7.))
            .min_w_0()
            .max_w(px(469.))
            .flex_shrink_1()
            .relative()
            .when(last && !selected && !found, |d| {
                let tail = svg()
                    .data(include_bytes!("icons/bubble-tail.svg").as_slice())
                    .absolute()
                    .bottom(px(0.))
                    .size(px(12.))
                    .text_color(bg);
                d.child(if mine {
                    tail.right(px(-6.))
                        .with_transformation(Transformation::scale(size(-1., 1.)))
                } else {
                    tail.left(px(-6.))
                })
            })
            .text_color(if selected || found {
                tone(0x101010)
            } else {
                text
            })
            .when(selected, |d| d.border_2().border_color(tone(0x2484e8)))
            .bg(if selected {
                tone(0xb7dcff)
            } else if found {
                tone(0xffe6a1)
            } else {
                bg
            })
    }

    pub(super) fn key_source_badge(
        post: &Post,
        id: (&'static str, usize),
    ) -> Option<impl IntoElement + use<>> {
        (post.protection == element_native::MessageProtection::InsecureSource).then(|| {
            let tip = tr::unverified_key_explanation();
            div()
                .id(id)
                .flex_none()
                .aria_label(tip)
                .tooltip(move |w, cx| component::tooltip::Tooltip::new(tip).build(w, cx))
                .child("ⓘ")
        })
    }

    pub(super) fn unsigned_badge(
        &self,
        user: &str,
        id: (&'static str, usize),
    ) -> Option<impl IntoElement + use<>> {
        self.people
            .trust
            .unsigned_users
            .iter()
            .any(|u| u == user)
            .then(|| {
                let tip = tr::this_member_has_a_device_without_its();
                div()
                    .id(id)
                    .test_support()
                    .flex_none()
                    .text_size(px(14.))
                    .text_color(tone(0xc27803))
                    .aria_label(tip)
                    .tooltip(move |w, cx| component::tooltip::Tooltip::new(tip).build(w, cx))
                    .child("⚠︎")
            })
    }

    fn author_label(&self, on_dark: bool) -> Div {
        let size = self.appearance.message_size().min(px(15.));
        div()
            .text_size(size)
            .line_height(size + px(3.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if on_dark {
                rgb(0x9edbff)
            } else {
                rgb(0x1568a5)
            })
    }
    pub(super) fn message_status(&self, outgoing: bool, inline: bool) -> Div {
        let size = self.appearance.message_caption();
        div()
            .flex()
            .items_center()
            .when(inline, |d| d.flex_none().ml_auto().pl(px(6.)))
            .justify_end()
            .gap(px(4.))
            .text_size(size)
            .line_height(size + px(3.))
            .text_color(if outgoing {
                rgba(0xffffffd9)
            } else {
                rgba(0x192132ab)
            })
    }
    fn delivery(&self, i: usize, seen: bool, outgoing: bool, progress: f32) -> impl IntoElement {
        let (icon, status) = if seen {
            (
                include_bytes!("icons/check-check.svg").as_slice(),
                tr::read(),
            )
        } else {
            (include_bytes!("icons/check.svg").as_slice(), tr::sent())
        };
        div()
            .id(("delivery", i))
            .test_support()
            .aria_label(status)
            .tooltip(move |w, cx| component::tooltip::Tooltip::new(status).build(w, cx))
            .child(
                svg()
                    .data(icon)
                    .opacity(0.45 + 0.55 * progress)
                    .size(px(16.))
                    .text_color(if outgoing {
                        rgba(0xffffffd9)
                    } else {
                        rgb(0x1461ae)
                    }),
            )
    }

    fn reader_stack(&self, count: usize, photo: impl Fn(usize, f32) -> Div) -> Div {
        let inline = self.appearance.readers == Readers::Inline;
        let shown = count.min(if inline { 1 } else { 3 });
        div()
            .flex()
            .items_center()
            .flex_none()
            .text_size(px(11.))
            .line_height(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .when(inline, |d| {
                d.pr(px(8.))
                    .mr(px(3.))
                    .border_r_1()
                    .border_color(tone(0x8496ab))
            })
            .when(!inline, |d| {
                d.rounded_full()
                    .bg(tone(0xffffff))
                    .text_color(tone(0x536980))
                    .p(px(2.))
                    .shadow_sm()
            })
            .children((0..shown).map(|j| {
                if inline {
                    photo(j, 16.)
                } else {
                    div()
                        .rounded_full()
                        .p(px(1.))
                        .bg(tone(0xffffff))
                        .when(j > 0, |d| d.ml(px(-5.)))
                        .child(photo(j, 18.))
                }
            }))
            .when(count > shown, |d| {
                d.child(
                    div()
                        .pl(px(4.))
                        .pr(px(3.))
                        .child(format!("+{}", count - shown)),
                )
            })
    }

    fn below_readers() -> Div {
        div().flex().justify_end().pr(px(10.)).pt(px(3.))
    }

    fn reader_badge(
        &self,
        i: usize,
        checks: Option<bool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let post = &self.posts[i];
        // Keep delivery checks tied to public receipts. Avatars can also
        // show who wrote later, explicitly labelled in the popover.
        let activity = checks.is_none() && post.activity_count > 0;
        let count = if activity {
            post.activity_count
        } else {
            post.reader_count
        } as usize;
        let mixed = activity && post.activity_count > post.reader_count;
        let chat = self
            .current
            .as_ref()
            .filter(|chat| !chat.direct && post.mine)?;
        let boundary = checks.is_none() && self.appearance.readers == Readers::Boundary;
        // Newest receipts come first. The next outgoing message already covers this prefix.
        let start = if boundary {
            self.posts[i + 1..]
                .iter()
                .find(|p| p.mine && p.system.is_none() && p.thread_root.is_none())
                .map_or(0, |p| if activity { p.activity_count } else { p.reader_count } as usize)
        } else {
            0
        };
        let people = if activity {
            &self.people.activity
        } else {
            &self.people.readers
        };
        let readers = people.get(start..count)?;
        let count = readers.len();
        let visible = if self.appearance.readers == Readers::Inline {
            1
        } else {
            3
        };
        let (previous, progress) = self.appearance.motion.sample(
            w,
            format!("read-motion-{}-{boundary}-{}", post.id, checks.is_some()),
            readers.iter().take(visible).cloned().collect::<Vec<_>>(),
            120,
            cx,
        );
        if count == 0 {
            return None;
        }
        let id = (post.id.clone(), boundary);
        let owner = cx.weak_entity();
        let state = w.use_keyed_state(
            SharedString::from(format!("readers-{}-{boundary}", post.id)),
            cx,
            |w, cx| {
                let focus = cx.focus_handle().tab_stop(true);
                let owner_in = owner.clone();
                let open_id = id.clone();
                cx.on_focus(&focus, w, move |_, _, cx| {
                    let _ = owner_in.update(cx, |v, cx| {
                        v.reader_list = Some(open_id.clone());
                        cx.notify();
                    });
                })
                .detach();
                let close_id = id.clone();
                cx.on_blur(&focus, w, move |_, _, cx| {
                    let _ = owner.update(cx, |v, cx| {
                        if v.reader_list.as_ref() == Some(&close_id) {
                            v.reader_list = None;
                            cx.notify();
                        }
                    });
                })
                .detach();
                (
                    focus,
                    UniformListScrollHandle::new(),
                    Rc::new(std::cell::Cell::new(Bounds::default())),
                )
            },
        );
        let (focus, scroll, bounds) = state.read(cx).clone();
        let title = format!(
            "{} · {count}",
            if mixed {
                tr::activity()
            } else if boundary {
                tr::read_up_to_here()
            } else {
                tr::read_by()
            }
        );
        let open = self.reader_list.as_ref() == Some(&id);
        let popup = open.then(|| {
            let bounds = bounds.clone();
            let focus = focus.clone();
            let id = id.clone();
            let rows = uniform_list(
                "reader-names",
                count,
                cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|index| {
                            let people = if activity {
                                &v.people.activity
                            } else {
                                &v.people.readers
                            };
                            let user = people.get(start + index)?;
                            let later = mixed
                                && !v
                                    .people
                                    .readers
                                    .iter()
                                    .take(v.posts.get(i)?.reader_count as usize)
                                    .any(|id| id == user);
                            let name = v.sender_name(user);
                            let full = (name.chars().count() > 23 || user.chars().count() > 30)
                                .then(|| format!("{name} · {user}"));
                            Some(
                                div()
                                    .id(("reader", index))
                                    .test_support()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px(px(8.))
                                    .rounded(px(7.))
                                    .h(px(44.))
                                    .hover(|d| d.bg(tone(0xe6f2ff)))
                                    .child(v.member_photo(
                                        &v.current.as_ref()?.id,
                                        user,
                                        &name,
                                        30.,
                                        cx,
                                    ))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .text_size(px(13.))
                                            .line_height(px(16.))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .child(name),
                                            )
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_size(px(11.))
                                                    .text_color(tone(0x536980))
                                                    .child(if later {
                                                        format!("{} · {user}", tr::wrote_later())
                                                    } else {
                                                        user.clone()
                                                    }),
                                            ),
                                    )
                                    .when_some(full, |d, full| {
                                        d.tooltip({
                                            move |w, cx| {
                                                component::tooltip::Tooltip::new(full.clone())
                                                    .build(w, cx)
                                            }
                                        })
                                    }),
                            )
                        })
                        .collect()
                }),
            )
            .track_scroll(&scroll)
            .h(px(44. * count.min(6) as f32));
            deferred(
                anchored()
                    .anchor(Anchor::BottomRight)
                    .offset(point(px(78.), px(0.)))
                    .snap_to_window_with_margin(px(6.))
                    .child(
                        div()
                            .on_children_prepainted(move |children, _, _| bounds.set(children[0]))
                            .child(
                                div()
                                    .id("reader-list")
                                    .test_support()
                                    .occlude()
                                    .w(px(270.))
                                    .p(px(5.))
                                    .rounded(px(13.))
                                    .border_1()
                                    .border_color(tone(0xe6f2ff))
                                    .shadow_lg()
                                    .bg(tone(0xffffff))
                                    .text_color(tone(0x172438))
                                    .text_sm()
                                    .on_hover(cx.listener(move |v, over: &bool, w, cx| {
                                        if !*over
                                            && !focus.is_focused(w)
                                            && v.reader_list.as_ref() == Some(&id)
                                        {
                                            v.reader_list = None;
                                            cx.notify();
                                        }
                                    }))
                                    .child(
                                        div()
                                            .px_2()
                                            .py(px(7.))
                                            .mb(px(3.))
                                            .border_b_1()
                                            .border_color(tone(0xe6f2ff))
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(title.clone()),
                                    )
                                    .child(rows),
                            ),
                    ),
            )
        });
        let trigger = div()
            .id((
                if boundary {
                    "reader-boundary"
                } else {
                    "readers"
                },
                i,
            ))
            .test_support()
            .track_focus(&focus)
            .role(Role::Button)
            .aria_label(title)
            .cursor_pointer()
            .rounded_full()
            .focus_visible(|d| d.bg(tone(0xe6f2ff)))
            .flex()
            .items_center()
            .when_some(checks, |d, outgoing| {
                d.child(
                    svg()
                        .opacity(if previous.is_empty() {
                            0.45 + 0.55 * progress
                        } else {
                            1.
                        })
                        .data(include_bytes!("icons/check-check.svg").as_slice())
                        .size(px(16.))
                        .text_color(if outgoing {
                            rgb(0xffffff)
                        } else {
                            tone(0x146fc8)
                        }),
                )
            })
            .when(checks.is_none(), |d| {
                d.child(self.reader_stack(count, |j, size| {
                    let user = &readers[j];
                    self.member_photo(&chat.id, user, &self.sender_name(user), size, cx)
                        .when(!previous.contains(user), |d| d.opacity(progress))
                }))
            })
            .on_hover(cx.listener({
                let id = id.clone();
                let focus = focus.clone();
                move |v, over: &bool, w, cx| {
                    if *over {
                        v.reader_list = Some(id.clone());
                    } else if v.reader_list.as_ref() == Some(&id)
                        && !focus.is_focused(w)
                        && !bounds.get().contains(&w.mouse_position())
                    {
                        v.reader_list = None;
                    }
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |v, _, w, cx| {
                w.focus(&focus, cx);
                v.reader_list = Some(id.clone());
                cx.notify();
            }))
            .on_key_down(move |event, w, cx| {
                if !open {
                    return;
                }
                let handle = &scroll.0.borrow().base_handle;
                let dy = match event.keystroke.key.as_str() {
                    "down" => -44.,
                    "up" => 44.,
                    "pagedown" => -264.,
                    "pageup" => 264.,
                    _ => return,
                };
                handle.set_offset(handle.offset() + point(px(0.), px(dy)));
                w.refresh();
                cx.stop_propagation();
            });
        Some(div().relative().children(popup).child(trigger))
    }
    pub(super) fn inline_text(text: impl IntoElement, status: Div) -> Div {
        div()
            .flex()
            .flex_wrap()
            .items_end()
            .child(div().min_w_0().child(text))
            .child(status)
    }

    pub(super) fn message_preview(&self, cx: &Context<Self>) -> Div {
        let name = tr::anna();
        let stack = || {
            let count = if self.appearance.readers == Readers::Boundary {
                2
            } else {
                4
            };
            self.reader_stack(count, |i, size| {
                self.sample_reader(["Anna", "Max", "Leo"][i], size, cx)
            })
        };
        let sample = |mine: bool, text: &'static str, stamp: &'static str| {
            let on_dark = appearance::dark_fill(self.appearance.bubble_colors(mine).0);
            let status = self
                .message_status(on_dark, true)
                .when(mine && self.appearance.readers == Readers::Inline, |d| {
                    d.child(stack())
                })
                .child(stamp)
                .when(mine, |d| d.child(self.delivery(1, true, on_dark, 1.)));
            let body =
                base::SelectableText::new(if mine { "preview-out" } else { "preview-in" }, text);
            div()
                .flex()
                .items_end()
                .gap(px(8.))
                .w_full()
                .px(px(10.))
                .pt(px(4.))
                .when(mine, |d| d.justify_end())
                .when(!mine, |d| {
                    d.child(self.search_portrait("preview", None, name, cx))
                })
                .child(
                    self.bubble(mine, false, false, true)
                        .id(("bubble", usize::from(mine)))
                        .test_support()
                        .when(!mine, |d| d.child(self.author_label(on_dark).child(name)))
                        .child(Self::inline_text(body, status)),
                )
        };
        div()
            .relative()
            .overflow_hidden()
            .rounded(px(10.))
            .py(px(6.))
            .pb(px(14.))
            .child(self.appearance.wallpaper(size(px(1500.), px(504.))))
            .child(sample(false, tr::meet_at_ten(), "09:41"))
            .child(sample(true, tr::yes_by_the_entrance(), "09:42"))
            .when(
                matches!(self.appearance.readers, Readers::Below | Readers::Boundary),
                |d| d.child(Self::below_readers().child(stack())),
            )
    }

    fn timeline_row(&self, index: usize, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.older && index == 0 {
            return div()
                .w_full()
                .py_2()
                .flex()
                .justify_center()
                .child(if self.loading_older {
                    div()
                        .py_1()
                        .text_xs()
                        .child(crate::tr::loading_history())
                        .into_any_element()
                } else {
                    div()
                        .id("older")
                        .test_support()
                        .tab_index(0)
                        .role(Role::Button)
                        .cursor_pointer()
                        .rounded_full()
                        .px_3()
                        .py_1()
                        .bg(rgb(0x546a86))
                        .text_color(rgb(0xffffff))
                        .font_weight(FontWeight::MEDIUM)
                        .text_xs()
                        .hover(|d| d.bg(rgb(0x567d9d)))
                        .focus_visible(|d| d.bg(rgb(0x567d9d)))
                        .child(if self.auto_older && self.error.is_some() {
                            crate::tr::retry_loading()
                        } else {
                            crate::tr::load_earlier_messages()
                        })
                        .on_click(cx.listener(|v, _, w, cx| v.load_older(w, cx)))
                        .into_any_element()
                })
                .into_any_element();
        }
        let i = index - usize::from(self.older);
        let post = &self.posts[i];
        let day = |ms| local_time(ms).filter(|_| ms != 0).map(|d| d.date());
        let date = day(post.timestamp)
            .filter(|date| i == 0 || day(self.posts[i - 1].timestamp) != Some(*date));
        let unread = self.first_unread.as_ref().is_some_and(|u| u.index == i);
        let header = div()
            .w_full()
            .when_some(date, |d, date| {
                d.child(
                    div().flex().justify_center().py_2().child(
                        div()
                            .rounded_full()
                            .bg(rgb(0x546a86))
                            .px_3()
                            .py_1()
                            .text_xs()
                            .text_color(rgb(0xffffff))
                            .child(if date == jiff::ZonedDateTime::now().date() {
                                tr::today().to_owned()
                            } else {
                                date.strftime(element_native::localize::date_formats().0)
                                    .to_string()
                            }),
                    ),
                )
            })
            .when(unread, |d| {
                d.child(
                    div()
                        .w_full()
                        .text_center()
                        .mt_2()
                        .py_1()
                        .bg(tone(0xffffff))
                        .text_sm()
                        .text_color(tone(0x146fc8))
                        .child(tr::unread_messages_title()),
                )
            });
        if post.system.is_some() {
            let label = format!(
                "{} · {} · {}",
                self.sender_name(&post.sender),
                post.protection.preview(&post.body),
                time(post.timestamp, false)
            );
            return header
                .child(
                    div().flex().justify_center().py_1().px_3().child(
                        div()
                            .id(("system-event", i))
                            .aria_label(label.clone())
                            .text_center()
                            .text_xs()
                            .text_color(rgb(0xffffff))
                            .bg(rgb(0x546a86))
                            .rounded_lg()
                            .px_3()
                            .py_1()
                            .child(label),
                    ),
                )
                .into_any_element();
        }
        let continued = i > 0 && date.is_none() && !unread && grouped(&self.posts[i - 1], post);
        let continues_next = i + 1 < self.posts.len()
            && day(self.posts[i + 1].timestamp) == day(post.timestamp)
            && !self.first_unread.as_ref().is_some_and(|u| u.index == i + 1)
            && grouped(post, &self.posts[i + 1]);
        let menu_id = post.id.clone();
        let group = self
            .current
            .as_ref()
            .filter(|chat| !chat.direct && !post.mine);
        let user = post.sender.clone();
        let profile = move |v: &mut Messenger,
                            _: &ClickEvent,
                            w: &mut Window,
                            cx: &mut Context<Messenger>| {
            if let Some(chat) = &v.current {
                v.manage(
                    element_native::Manage::Member {
                        id: chat.id.clone(),
                        user: user.clone(),
                    },
                    String::new(),
                    w,
                    cx,
                );
            }
        };
        let selecting = !self.selected_posts.is_empty();
        let selected = self.selected_posts.contains(&post.id);
        let found = self.found.as_ref() == Some(&post.id);
        let on_dark = if selected || found {
            appearance::dark()
        } else {
            appearance::dark_fill(self.appearance.bubble_colors(post.mine).0)
        };
        let inline = !post.undecrypted
            && !post.pinned
            && post.reactions.is_empty()
            && post.media.is_none()
            && post.poll.is_none()
            && post.coordinates.is_none()
            && post.thread_replies == 0
            && !post.body.contains('\n');
        let readers = self.appearance.readers;
        let mode = self.appearance.motion;
        let (row, hover) = motion::hover(
            mode,
            w,
            cx,
            format!("hover-message-{}", post.id),
            div().id(format!("message-{}", post.id)),
        );
        let (_, delivery) = if post.mine {
            mode.sample(w, format!("seen-{}", post.id), post.seen, 110, cx)
        } else {
            (false, 1.)
        };
        let changes = mode.sample(
            w,
            format!("react-{}", post.id),
            post.reactions.iter().take(4).cloned().collect::<Vec<_>>(),
            130,
            cx,
        );
        let dbl_reply = post.id.clone();
        let bubble = row
            .when(!selecting && !post.undecrypted && self.can_reply(), |d| {
                d.on_click(cx.listener(move |v, e: &ClickEvent, w, cx| {
                    if e.click_count() == 2
                        && v.can_reply()
                        && v.selected_posts.is_empty()
                        && !base::TextSelection::has_selection(w, cx)
                    {
                        v.reply_to(&dbl_reply, w, cx);
                    }
                }))
            })
            .flex()
            .items_end()
            .gap(px(8.))
            .w_full()
            .px(px(10.))
            .pt(px(if continued { 3. } else { 5. }))
            .when(post.mine, |d| d.flex_row_reverse())
            .relative()
            .when(
                (selecting && !post.mine) || (group.is_some() && continues_next),
                |d| d.child(div().flex_none().w(px(30.))),
            )
            .when_some(
                group.filter(|_| !selecting && !continues_next),
                |d, chat| {
                    let name = self.sender_name(&post.sender);
                    d.child(
                        div().flex_none().w(px(30.)).child(
                            self.member_photo(&chat.id, &post.sender, &name, 30., cx)
                                .id(("author-avatar", index))
                                .cursor_pointer()
                                .role(Role::Button)
                                .aria_label(name)
                                .on_click(cx.listener(profile.clone())),
                        ),
                    )
                },
            )
            .child(
                self.bubble(post.mine, selected, found, !continues_next)
                    .when_some(
                        self.motion.outgoing.as_ref().filter(|s| s.id == post.id),
                        |d, send| send.destination(d),
                    )
                    .when(continues_next && post.mine, |d| d.rounded_br(px(9.)))
                    .when(continues_next && !post.mine, |d| d.rounded_bl(px(9.)))
                    .id(("bubble", i))
                    .test_support()
                    .when(selecting && !post.undecrypted, |d| {
                        let pick_id = post.id.clone();
                        d.cursor_pointer()
                            .on_click(cx.listener(move |v, e: &ClickEvent, w, cx| {
                                v.toggle_post_with_range(&pick_id, e.modifiers().shift, w, cx);
                            }))
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                            v.open_message_menu(&menu_id, e.position, w, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .when(continued && post.mine, |d| d.rounded_tr(px(9.)))
                    .when(continued && !post.mine, |d| d.rounded_tl(px(9.)))
                    .when(group.is_some() && !continued, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    self.author_label(on_dark)
                                        .truncate()
                                        .id(("author", index))
                                        .role(Role::Button)
                                        .aria_label(self.sender_name(&post.sender))
                                        .tab_index(0)
                                        .focus_visible(|d| d.underline())
                                        .test_support()
                                        .cursor_pointer()
                                        .on_click(cx.listener(profile))
                                        .child(self.sender_name(&post.sender)),
                                )
                                .children(
                                    self.unsigned_badge(&post.sender, ("author-warning", index)),
                                ),
                        )
                    })
                    .when_some(
                        post.protection.warning().filter(|_| {
                            post.protection != element_native::MessageProtection::InsecureSource
                        }),
                        |d, warning| {
                            d.child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if on_dark {
                                        rgb(0xffe9a8)
                                    } else {
                                        appearance::light_tone(0xc27803)
                                    })
                                    .child(format!("⚠ {warning}")),
                            )
                        },
                    )
                    .when_some(post.reply_to.as_ref(), |d, id| {
                        d.child(div().py(px(3.)).child(self.quote_card(
                            on_dark,
                            id,
                            ("quote", index),
                            cx,
                        )))
                    })
                    .children(self.inline_media_on(post, on_dark, Some(w), cx))
                    .when(
                        post.filename.is_some()
                            && !matches!(
                                post.media,
                                Some(
                                    element_native::MediaKind::Document
                                        | element_native::MediaKind::Audio
                                        | element_native::MediaKind::Voice
                                        | element_native::MediaKind::Photo
                                        | element_native::MediaKind::Sticker
                                )
                            ),
                        |d| {
                            d.child(
                                div()
                                    .text_size(self.appearance.message_caption())
                                    .child(media_panel::label(post)),
                            )
                        },
                    )
                    .when(post.undecrypted, |d| {
                        let fg = if on_dark {
                            rgb(0xffffff)
                        } else {
                            appearance::light_tone(0x536980)
                        };
                        d.child(
                            div()
                                .flex()
                                .gap_1()
                                .items_center()
                                .text_sm()
                                .text_color(fg)
                                .child(
                                    svg()
                                        .data(include_bytes!("icons/lock-keyhole.svg").as_slice())
                                        .size(px(15.))
                                        .flex_none()
                                        .text_color(fg),
                                )
                                .child(div().min_w_0().flex_1().child(post.body.clone()))
                                .when(
                                    self.session.is_some()
                                        && self.panel == Panel::Chats
                                        && !self.busy,
                                    |d| {
                                        let hover_bg = if on_dark {
                                            rgba(0xffffff24)
                                        } else {
                                            appearance::light_tone(0xeff4f9)
                                        };
                                        d.child(
                                            div()
                                                .id(("decrypt-devices", i))
                                                .role(Role::Button)
                                                .tab_index(0)
                                                .cursor_pointer()
                                                .rounded(px(6.))
                                                .p(px(4.))
                                                .hover(move |d| d.bg(hover_bg))
                                                .aria_label(tr::check_my_devices())
                                                .tooltip(move |w, cx| {
                                                    component::tooltip::Tooltip::new(
                                                        tr::you_may_need_a_key_from_another(),
                                                    )
                                                    .build(w, cx)
                                                })
                                                .child(
                                                    svg()
                                                        .data(
                                                            include_bytes!(
                                                                "icons/monitor-smartphone.svg"
                                                            )
                                                            .as_slice(),
                                                        )
                                                        .size(px(16.))
                                                        .text_color(fg),
                                                )
                                                .on_click(
                                                    cx.listener(|v, _, w, cx| {
                                                        v.list_devices(w, cx)
                                                    }),
                                                ),
                                        )
                                    },
                                ),
                        )
                    })
                    .when_some(post.coordinates.clone(), |d, point| {
                        let card_bg = if on_dark {
                            rgba(0xffffff1e)
                        } else {
                            appearance::subtle_fill()
                        };
                        let card_hover = if on_dark {
                            rgba(0xffffff30)
                        } else {
                            rgba(0x2484e81a)
                        };
                        let icon_bg = if on_dark {
                            rgba(0x001b4438)
                        } else {
                            appearance::light_tone(0x0064ce)
                        };
                        let coord_label = point.clone();
                        d.child(
                            div()
                                .id(("location-card", i))
                                .role(Role::Button)
                                .tab_index(0)
                                .cursor_pointer()
                                .mt(px(2.))
                                .rounded(px(10.))
                                .border_1()
                                .border_color(if on_dark {
                                    rgba(0xffffff30)
                                } else {
                                    appearance::surface_border()
                                })
                                .bg(card_bg)
                                .hover(move |d| d.bg(card_hover))
                                .px(px(10.))
                                .py(px(7.))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .size(px(36.))
                                        .rounded_full()
                                        .bg(icon_bg)
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            svg()
                                                .data(
                                                    include_bytes!("icons/map-pin.svg").as_slice(),
                                                )
                                                .size(px(18.))
                                                .text_color(rgb(0xffffff)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_sm()
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(coord_label),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(if on_dark {
                                                    rgb(0xd8ecff)
                                                } else {
                                                    appearance::light_tone(0x146fc8)
                                                })
                                                .child(tr::map_point(&point)),
                                        ),
                                )
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.open_url(&format!(
                                        "https://www.google.com/maps/search/?api=1&query={point}"
                                    ));
                                })),
                        )
                    })
                    .when(
                        !inline
                            && !post.undecrypted
                            && post.coordinates.is_none()
                            && post.filename.as_ref() != Some(&post.body),
                        |d| {
                            d.child(rich_text::body_on(
                                post,
                                Some(cx.weak_entity()),
                                on_dark,
                                self.revealed_spoilers.contains(&post.id),
                            ))
                        },
                    )
                    .when(post.poll.is_some(), |d| {
                        d.child(self.poll_card(post, index, on_dark, cx))
                    })
                    .when(post.thread_replies > 0, |d| {
                        let root_id = post.id.clone();
                        let label = if post.thread_unread > 0 {
                            tr::thread_new(post.thread_unread)
                        } else {
                            tr::thread_reply_count(post.thread_replies)
                        };
                        let pill_bg = if on_dark {
                            rgba(0xffffff1f)
                        } else {
                            appearance::subtle_fill()
                        };
                        let pill_hover = if on_dark {
                            rgba(0xffffff32)
                        } else {
                            rgba(0x2484e81a)
                        };
                        let pill_fg = if on_dark {
                            rgb(0xffffff)
                        } else {
                            appearance::light_tone(0x146fc8)
                        };
                        d.child(
                            div()
                                .id(("thread-pill", i))
                                .role(Role::Button)
                                .tab_index(0)
                                .cursor_pointer()
                                .mt(px(4.))
                                .rounded(px(8.))
                                .px(px(8.))
                                .py(px(4.))
                                .bg(pill_bg)
                                .hover(move |d| d.bg(pill_hover))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(pill_fg)
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            svg()
                                                .data(
                                                    include_bytes!("icons/messages-square.svg")
                                                        .as_slice(),
                                                )
                                                .size(px(13.))
                                                .text_color(pill_fg),
                                        )
                                        .child(label),
                                )
                                .child(
                                    svg()
                                        .data(include_bytes!("icons/chevron-right.svg").as_slice())
                                        .size(px(13.))
                                        .text_color(pill_fg),
                                )
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.open_discussion(root_id.clone(), None, w, cx)
                                })),
                        )
                    })
                    .when(post.pinned, |d| {
                        d.child(
                            div()
                                .text_size(self.appearance.message_caption())
                                .text_color(if on_dark {
                                    rgb(0xd8ecff)
                                } else {
                                    appearance::light_tone(0x14689e)
                                })
                                .child(crate::tr::pinned()),
                        )
                    })
                    .child({
                        let status = self
                            .message_status(on_dark, inline)
                            .when(!post.reactions.is_empty(), |d| {
                                d.mt(px(6.))
                                    .child(self.reaction_button(
                                        post,
                                        i,
                                        on_dark,
                                        Some(&changes),
                                        cx,
                                    ))
                                    .child(div().flex_1())
                            })
                            .when(post.edited, |d| {
                                let edited_id = post.id.clone();
                                d.child(
                                    div()
                                        .id(("edited-badge", i))
                                        .when(!selecting, |b| {
                                            b.cursor_pointer().hover(|s| s.underline()).on_click(
                                                cx.listener(move |v, _, w, cx| {
                                                    cx.stop_propagation();
                                                    v.open_event_inspector(
                                                        edited_id.clone(),
                                                        false,
                                                        w,
                                                        cx,
                                                    );
                                                }),
                                            )
                                        })
                                        .child(tr::edited_short()),
                                )
                            })
                            .when(post.mine && readers == Readers::Inline, |d| {
                                d.children(self.reader_badge(i, None, w, cx))
                            })
                            .children(Self::key_source_badge(post, ("key-source", i)))
                            .child(time(post.timestamp, false))
                            .when(post.mine, |d| {
                                if matches!(readers, Readers::Checks | Readers::Boundary)
                                    && let Some(trigger) =
                                        self.reader_badge(i, Some(on_dark), w, cx)
                                {
                                    return d.child(trigger);
                                }
                                d.child(self.delivery(i, post.seen, on_dark, delivery))
                            });
                        if inline {
                            Self::inline_text(
                                rich_text::body_on(
                                    post,
                                    Some(cx.weak_entity()),
                                    on_dark,
                                    self.revealed_spoilers.contains(&post.id),
                                ),
                                status,
                            )
                        } else {
                            status
                        }
                    }),
            )
            .when(selecting, |d| {
                // Trade the quick-action space for a gutter in direct chats.
                let spare = if group.is_none() && !post.mine {
                    26.
                } else {
                    64.
                };
                d.child(div().flex_none().w(px(spare)))
                    .when(!post.undecrypted, |d| {
                        let id = post.id.clone();
                        let (label, icon): (_, &[u8]) = if selected {
                            (tr::deselect(), include_bytes!("icons/circle-check.svg"))
                        } else {
                            (tr::select(), include_bytes!("icons/circle.svg"))
                        };
                        d.child(
                            div()
                                .absolute()
                                .left(px(10.))
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .child(
                                    tool(("message-menu", i), icon, label)
                                        .size(px(30.))
                                        .rounded_full()
                                        .bg(tone(0xffffff))
                                        .on_click(cx.listener(move |v, e: &ClickEvent, w, cx| {
                                            v.toggle_post_with_range(
                                                &id,
                                                e.modifiers().shift,
                                                w,
                                                cx,
                                            )
                                        })),
                                ),
                        )
                    })
            })
            .when(!selecting, |d| {
                d.child({
                    let id = post.id.clone();
                    let button = |name: &'static str, label: &'static str, icon: &'static [u8]| {
                        div()
                            .id((name, i))
                            .test_support()
                            .tab_index(0)
                            .role(Role::Button)
                            .aria_label(label)
                            .cursor_pointer()
                            .rounded_full()
                            .flex_none()
                            .size(px(30.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .self_center()
                            .bg(tone(0xffffff))
                            .shadow_sm()
                            .opacity(hover)
                            .hover(|d| d.bg(tone(0xe6f2ff)).opacity(1.))
                            .focus_visible(|d| d.bg(tone(0xe6f2ff)).opacity(1.))
                            .child(svg().data(icon).size(px(18.)).text_color(tone(0x2479b3)))
                    };
                    let quick_reply = self.can_reply() && !post.undecrypted;
                    div()
                        .flex()
                        .flex_none()
                        .self_center()
                        // Keep the 30 pt hit targets from stretching small single-line messages.
                        .h(px(24.))
                        .gap_1()
                        .when(quick_reply, |d| {
                            let reply = id.clone();
                            d.child(
                                button(
                                    "quick-reply",
                                    tr::reply(),
                                    include_bytes!("icons/reply.svg"),
                                )
                                .on_click(
                                    cx.listener(move |v, _, w, cx| v.reply_to(&reply, w, cx)),
                                ),
                            )
                        })
                        .child(
                            button(
                                "message-menu",
                                tr::message_actions(),
                                include_bytes!("icons/ellipsis.svg"),
                            )
                            .on_click(cx.listener(
                                move |v, e: &ClickEvent, w, cx| {
                                    v.open_message_menu(&id, e.position(), w, cx)
                                },
                            )),
                        )
                        .when(!quick_reply, |d| d.child(div().size(px(30.))))
                })
            });
        let row = header.child(bubble).when(
            post.mine && matches!(readers, Readers::Below | Readers::Boundary),
            |d| {
                d.children(
                    self.reader_badge(i, None, w, cx)
                        .map(|badge| Self::below_readers().child(badge)),
                )
            },
        );
        if i + 1 == self.posts.len() && self.motion.tail.progress < 1. {
            self.motion.tail.wrap(row).into_any_element()
        } else {
            row.into_any_element()
        }
    }

    pub(super) fn cancel_download(&self, cx: &Context<Self>) -> Option<Button> {
        self.transfer.clone().map(|request| {
            Button::new("cancel-download")
                .label(tr::cancel_download())
                .on_click(cx.listener(move |_, _, _, _| request.cancel()))
        })
    }

    fn conversation(
        &self,
        chat: &Chat,
        viewport: Size<Pixels>,
        lights: bool,
        banner: Option<Div>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .relative()
            .on_drop(cx.listener(|v, paths: &ExternalPaths, w, cx| {
                v.prepare_upload(
                    file_picker::UploadSource::Files(paths.paths().to_vec()),
                    w,
                    cx,
                )
            }))
            .child(self.chat_header(chat, viewport.width, lights, cx))
            .children(self.cancel_download(cx))
            .children(banner)
            .children(self.voice_bar(cx))
            .child(self.pin_panel(cx))
            .child(
                div()
                    .flex_1()
                    .id("timeline")
                    .test_support()
                    .min_h_0()
                    .map(|d| {
                        if self.archive.is_some() {
                            d.child(self.archive_view(cx))
                        } else if self.loading_history
                            && self.posts.is_empty()
                            && self.history_delay.is_none()
                        {
                            d.child(
                                div()
                                    .id("history-placeholder")
                                    .test_support()
                                    .aria_label(tr::loading_history())
                                    .size_full()
                                    .flex()
                                    .flex_col()
                                    .justify_end()
                                    .gap_2()
                                    .p_3()
                                    .children([0.44, 0.32, 0.57].into_iter().enumerate().map(
                                        |(i, width)| {
                                            div()
                                                .h(px(30.))
                                                .w(relative(width))
                                                .rounded(px(15.))
                                                .when(i == 1, |d| d.self_end())
                                                .bg(self
                                                    .appearance
                                                    .bubble_colors(i == 1)
                                                    .0
                                                    .alpha(0.55))
                                        },
                                    )),
                            )
                        } else {
                            d.child(self.timeline_list(viewport, cx))
                        }
                    }),
            )
            .when_some(
                self.reaction_target
                    .as_ref()
                    .and_then(|id| self.posts.iter().find(|p| &p.id == id)),
                |d, post| d.child(self.reaction_picker(post, cx)),
            )
            .when(self.emoji_picker && self.reaction_target.is_none(), |d| {
                d.child(self.composer_emoji_picker(cx))
            })
            .when(!self.pending.is_empty(), |d| {
                // Share the timeline’s bottom inset so an acknowledgement keeps the same baseline.
                d.child(
                    self.motion
                        .outbox
                        .wrap(self.pending_messages(cx))
                        .relative()
                        .top(px(-12.)),
                )
            })
            .when_some(
                self.reply.as_ref().filter(|_| self.editing.is_none()),
                |d, id| {
                    d.child(
                        div()
                            .relative()
                            .top(px(3. * (1. - self.motion.reply)))
                            .opacity(self.motion.reply)
                            .bg(tone(0xffffff))
                            .border_t_1()
                            .border_color(tone(0xe6ecf2))
                            .px(px(12.))
                            .pt(px(6.))
                            .pb(px(2.))
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                svg()
                                    .data(include_bytes!("icons/reply.svg"))
                                    .size(px(14.))
                                    .flex_none()
                                    .text_color(tone(0x146fc8)),
                            )
                            .child(div().flex_1().min_w_0().child(self.quote_card(
                                false,
                                id,
                                "reply-quote",
                                cx,
                            )))
                            .child(
                                tool(
                                    "cancel-reply",
                                    include_bytes!("icons/x.svg"),
                                    tr::cancel_reply(),
                                )
                                .on_click(cx.listener(
                                    |v, _, w, cx| {
                                        v.reply = None;
                                        v.save_draft(cx);
                                        v.focus_composer(w, cx);
                                        cx.notify()
                                    },
                                )),
                            ),
                    )
                },
            )
            .when(self.poll_draft.is_none(), |d| {
                d.children(self.suggestions(cx))
            })
            .map(|d| {
                if self.inline_recording() {
                    d.child(self.inline_voice_recorder(cx))
                } else if !self.selected_posts.is_empty() {
                    d.child(self.selection_bar(cx))
                } else if self.poll_draft.is_some() {
                    d.child(self.poll_editor(cx))
                } else {
                    d.child(self.editor(cx))
                }
            })
            .when_some(self.motion.outgoing.as_ref(), |d, send| {
                let target = send.target.get();
                let from = send.source.size;
                let (to, lift) = if target.size.width > px(0.) {
                    (
                        target.size,
                        (send.source.bottom() - target.bottom()).max(px(0.)),
                    )
                } else {
                    (from, px(0.))
                };
                d.child(
                    self.bubble(true, false, false, false)
                        .absolute()
                        .pl(px(17. - 6. * send.narrow))
                        .right(px(52. - 42. * send.narrow))
                        .bottom(px(8.) + lift * send.rise)
                        .w(from.width + (to.width - from.width) * send.narrow)
                        .h(from.height + (to.height - from.height) * send.rise)
                        .max_w_full()
                        .overflow_hidden()
                        .child(send.text.clone()),
                )
            })
            .when(self.read_target.is_some(), |d| {
                d.child(self.read_options(cx))
            })
    }

    pub(super) fn event_inspector_modal(&self, cx: &Context<Self>) -> Option<Div> {
        let (info, show_source) = self.inspected_event.as_ref()?;
        let has_history = info.versions.len() > 1;
        let showing_source = *show_source || !has_history;
        let json_for_copy = info.source_json.clone();
        let copied = self.is_copied("inspect-json");
        let total = info.versions.len();
        let card = div()
            .id("event-inspector-modal")
            .test_support()
            .track_focus(&self.drawer_focus)
            .tab_group()
            .occlude()
            .w(px(520.))
            .max_w_full()
            .max_h(px(560.))
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded(px(14.))
            .border_1()
            .border_color(appearance::surface_border())
            .shadow_lg()
            .bg(tone(0xffffff))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(
                        if showing_source {
                            tr::view_source()
                        } else {
                            tr::edit_history()
                        },
                    ))
                    .child(
                        tool(
                            "close-inspector",
                            include_bytes!("icons/x.svg"),
                            tr::close(),
                        )
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.inspected_event = None;
                            v.focus_composer(w, cx);
                            cx.notify();
                        })),
                    ),
            )
            .when(has_history, |d| {
                d.child(
                    div()
                        .flex()
                        .gap_1()
                        .p(px(3.))
                        .rounded(px(9.))
                        .bg(tone(0xf1f5fa))
                        .child(
                            Button::new("inspector-tab-history")
                                .compact()
                                .flex_1()
                                .when(!showing_source, |b| b.primary())
                                .when(showing_source, |b| b.ghost())
                                .label(format!("{} ({total})", tr::edit_history()))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    if let Some((_, src)) = &mut v.inspected_event {
                                        *src = false;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Button::new("inspector-tab-source")
                                .compact()
                                .flex_1()
                                .when(showing_source, |b| b.primary())
                                .when(!showing_source, |b| b.ghost())
                                .label(tr::view_source())
                                .on_click(cx.listener(|v, _, _, cx| {
                                    if let Some((_, src)) = &mut v.inspected_event {
                                        *src = true;
                                        cx.notify();
                                    }
                                })),
                        ),
                )
            })
            .child(if showing_source {
                div()
                    .id("inspector-source-body")
                    .flex_1()
                    .min_h(px(160.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(tone(0x62758c))
                            .child(format!("{} · {}", info.event_id, info.room_id)),
                    )
                    .child(
                        div()
                            .p_3()
                            .rounded(px(10.))
                            .bg(tone(0xf7f7f8))
                            .border_1()
                            .border_color(tone(0xe6ecf2))
                            .text_xs()
                            .font_family("Menlo")
                            .child(base::SelectableText::new(
                                "inspector-json-text",
                                info.source_json.clone(),
                            )),
                    )
            } else {
                let mut list = div()
                    .id("inspector-history-body")
                    .flex_1()
                    .min_h(px(140.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2();
                for (rev_idx, (idx, ver)) in info.versions.iter().enumerate().rev().enumerate() {
                    let badge = if idx + 1 == total {
                        Some(tr::current_version())
                    } else if idx == 0 {
                        Some(tr::original_version())
                    } else {
                        None
                    };
                    list = list.child(
                        div()
                            .p_3()
                            .rounded(px(10.))
                            .bg(tone(0xf7f7f8))
                            .border_1()
                            .border_color(tone(0xe6ecf2))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .text_xs()
                                    .text_color(tone(0x62758c))
                                    .child(time(ver.timestamp, true))
                                    .when_some(badge, |d, label| {
                                        d.child(
                                            div()
                                                .px(px(6.))
                                                .py(px(1.))
                                                .rounded_full()
                                                .bg(if idx + 1 == total {
                                                    tone(0xeaf4ff)
                                                } else {
                                                    tone(0xe6ecf2)
                                                })
                                                .text_color(if idx + 1 == total {
                                                    tone(0x146fc8)
                                                } else {
                                                    tone(0x62758c)
                                                })
                                                .child(label),
                                        )
                                    }),
                            )
                            .child(base::SelectableText::new(
                                ("inspector-ver", rev_idx),
                                ver.body.clone(),
                            )),
                    );
                }
                list
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .when(showing_source, |d| {
                        d.child(
                            Button::new("copy-inspector-json")
                                .label(if copied {
                                    format!("✓ {}", tr::copy_json())
                                } else {
                                    tr::copy_json().to_owned()
                                })
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        json_for_copy.clone(),
                                    ));
                                    v.mark_copied("inspect-json", cx);
                                })),
                        )
                    })
                    .child(
                        Button::new("done-inspector")
                            .primary()
                            .label(tr::close())
                            .on_click(cx.listener(|v, _, w, cx| {
                                v.inspected_event = None;
                                v.focus_composer(w, cx);
                                cx.notify();
                            })),
                    ),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .p_4()
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .bg(appearance::scrim())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|v, _, w, cx| {
                        v.inspected_event = None;
                        v.focus_composer(w, cx);
                        cx.notify();
                    }),
                )
                .child(card),
        )
    }
}

impl Render for Messenger {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.current_call().is_none() {
            self.call_timer = None;
        } else if self.call_timer.is_none() && !self.in_settings && self.room_settings.is_none() {
            self.call_timer = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    if this
                        .update_in(cx, |_v, _w, cx| {
                            #[cfg(target_os = "macos")]
                            _v.follow_call_chat(_w, cx);
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
        if !self.in_settings {
            self.appearance.motion.apply(cx);
            self.appearance.display_options();
        }
        if self.privacy.locked {
            self.motion = Default::default();
            let locked = self.lock_view(cx).when(cfg!(target_os = "macos"), |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .child(drawer::title_row(px(54.))),
                )
            });
            #[cfg(target_os = "macos")]
            let locked = self.menu_actions(locked, cx);
            return locked;
        }
        if self.changing_account {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(tr::loading());
        }
        if self.room_settings.is_some() {
            if window.focused(cx).is_none() {
                self.focus.focus(window, cx);
            }
            let room = self
                .render_room_settings(window, cx)
                .track_focus(&self.focus)
                .on_action(cx.listener(Self::pick_preference))
                .on_action(cx.listener(Self::room_settings_menu_action))
                .on_action(cx.listener(Self::room_sound_menu_action))
                .capture_key_down(cx.listener(|v, e: &KeyDownEvent, w, cx| {
                    v.privacy.activity.set(Some(std::time::Instant::now()));
                    let key = &e.keystroke;
                    let m = key.modifiers;
                    let primary = if cfg!(target_os = "macos") {
                        m.platform && !m.control
                    } else {
                        m.control && !m.platform
                    };
                    if primary
                        && !m.shift
                        && !m.alt
                        && matches!(key.key.to_lowercase().as_str(), "w" | "ц")
                        && !v.busy
                    {
                        w.remove_window();
                        cx.stop_propagation();
                        w.prevent_default();
                        return;
                    }
                    if key.key == "escape"
                        && !e.is_held
                        && (v.cancel_group_edit(w, cx) || v.escape_room_settings(w, cx))
                    {
                        cx.stop_propagation();
                        w.prevent_default();
                    }
                }));
            #[cfg(target_os = "macos")]
            let room = self.menu_actions(room, cx);
            return room;
        }
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        if self.action_menu.is_some() || self.room_menu.is_some() {
            if self.menu_return.is_none() {
                self.menu_return = window.focused(cx);
                self.menu_focus.focus(window, cx);
            }
        } else if let Some(previous) = self.menu_return.take()
            && self.menu_focus.contains_focused(window, cx)
        {
            previous.focus(window, cx);
        }
        let compact = window.viewport_size().width < px(COMPACT_WIDTH);
        if !compact {
            self.rooms_only = false;
        }
        let list_only = compact && (self.current.is_none() || self.rooms_only);
        let rows = ((window.viewport_size().height / self.appearance.font()) * 0.30) as usize;
        let limit = (self.composer().entity_id(), rows.clamp(4, 24));
        if self.composer_limit != Some(limit) {
            self.composer()
                .update(cx, |input, cx| input.set_auto_grow(1, limit.1, cx));
            self.composer_limit = Some(limit);
        }
        self.schedule_read(window, cx);
        self.schedule_older(window, cx);
        let drawer = matches!(
            self.panel,
            Panel::Start
                | Panel::Manage
                | Panel::Account
                | Panel::General
                | Panel::Security
                | Panel::Shortcuts
                | Panel::Notifications
                | Panel::Appearance
                | Panel::Devices
                | Panel::Backup
        ) || (self.in_settings && matches!(self.panel, Panel::Logout | Panel::Forget));
        self.update_motion(drawer, window, cx);
        let gallery = self
            .media
            .as_ref()
            .is_some_and(|p| p.gallery && p.image.is_none());
        let depth = self.info_depth()
            + usize::from(compact && !list_only)
            + usize::from(self.media.as_ref().is_some_and(|p| p.gallery));
        self.navigation
            .update(depth, self.appearance.motion, window, cx);
        let root = self
            .format_actions(div(), window, cx)
            .on_scroll(cx.listener(Self::back_gesture))
            .on_action(cx.listener(Self::toolbar_action))
            .on_action(cx.listener(Self::pick_preference))
            .on_action(cx.listener(Self::room_menu_action))
            .on_action(cx.listener(Self::message_action))
            .on_action(cx.listener(Self::search_scope_action))
            .on_action(cx.listener(Self::privacy_menu_action))
            .on_action(cx.listener(Self::room_settings_menu_action))
            .on_action(cx.listener(Self::room_sound_menu_action));
        #[cfg(target_os = "macos")]
        let root = self.menu_actions(root, cx);
        let restoring = !self.restored && self.panel == Panel::Chats && self.session.is_none();
        let pending = self
            .session
            .as_ref()
            .and_then(|s| s.sync_feed().pending_device());
        let notice = self.notice_banner(cx);
        let show_errors =
            !drawer && !restoring && self.session.is_some() && self.panel == Panel::Chats;
        let error = self.error_banner().filter(|_| show_errors);
        let draft_warning = self.draft_warning(cx).filter(|_| show_errors);
        let windowed = cfg!(target_os = "macos") && !window.is_fullscreen() && !self.in_settings;
        // Reserve a separate drag area only when a banner precedes the header.
        let separate = windowed
            && (notice.is_some()
                || error.is_some()
                || draft_warning.is_some()
                || matches!(
                    self.connection,
                    Some(Connection::Expired | Connection::Offline)
                )
                || self.recovery_pending
                || pending.is_some());
        let lights = windowed && !separate;
        let root = root
            .capture_action(cx.listener(|v, e: &component::input::Enter, w, cx| {
                if !e.shift && !e.secondary && v.mention_action("enter", w, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|v, _: &component::input::MoveUp, w, cx| {
                if v.mention_action("up", w, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|v, _: &component::input::MoveDown, w, cx| {
                if v.mention_action("down", w, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|v, _: &component::input::Paste, w, cx| {
                if v.paste_format(false, w, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|v, _: &component::input::Undo, w, cx| {
                if v.format_history(false, w, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|v, _: &component::input::Redo, w, cx| {
                if v.format_history(true, w, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|v, _: &component::input::Copy, w, cx| {
                if let Some(input) = v.format_input(w, cx) {
                    let range = input.read(cx).selected_range();
                    if !range.is_empty() {
                        let doc = element_native::compose::Document::from_runs(
                            v.document(&input, cx).slice(range),
                        );
                        if let Some(html) = doc.draft_html() {
                            cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
                                doc.text(),
                                format!("federra-html:{html}"),
                            ));
                            cx.stop_propagation();
                        }
                    }
                    return;
                }
                if !v.selected_posts.is_empty() && v.focus.is_focused(w) {
                    v.copy_posts(w, cx);
                    cx.stop_propagation();
                    return;
                }
                let text = base::TextSelection::selected_text(w, cx);
                if !text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    cx.stop_propagation();
                }
            }))
            .track_focus(&self.focus)
            .on_mouse_move(
                cx.listener(|v, _, _, _| v.privacy.activity.set(Some(std::time::Instant::now()))),
            )
            .on_scroll(
                cx.listener(|v, _, _, _| v.privacy.activity.set(Some(std::time::Instant::now()))),
            )
            .capture_key_down(cx.listener(Self::shortcuts))
            .size_full()
            .flex()
            .flex_col()
            .bg(tone(0xdeecf6))
            .when(restoring, |d| {
                d.bg(tone(0xf1f5fa)).child(
                    self.appearance
                        .wallpaper(window.viewport_size())
                        .opacity(0.38),
                )
            })
            .text_size(self.appearance.font())
            .text_color(tone(0x101010))
            .when(separate, |d| {
                let dark_photo = self.media.as_ref().is_some_and(|p| p.image.is_some());
                d.child(drawer::title_row(px(40.)).when(dark_photo, |d| d.bg(rgb(0x1b2838))))
            })
            .children(notice)
            .when_some(
                self.connection.and_then(|state| match state {
                    Connection::Online | Connection::Expired => None,
                    Connection::Offline => {
                        Some(crate::tr::offline_showing_saved_messages_and_reconnecting())
                    }
                }),
                |d, text| d.child(div().p_2().bg(tone(0xffefd4)).child(text)),
            )
            .children(error)
            .children(draft_warning)
            .when(
                self.busy && !restoring && (self.current.is_none() || self.panel != Panel::Chats),
                |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .w_full()
                            .h(px(3.))
                            .bg(rgb(0x348eda)),
                    )
                },
            );
        if self.in_settings && drawer {
            return root.child(self.drawer(true, false, window, cx));
        }
        if self.connection == Some(Connection::Expired) && self.panel != Panel::Forget {
            return root
                .items_center()
                .justify_center()
                .child(self.expired_panel(cx));
        }
        if let Some(panel) = &self.media
            && !self.inline_recording()
        {
            let media = self.media_view(
                panel,
                window.is_fullscreen(),
                lights && (compact || !gallery),
                cx,
            );
            if gallery {
                let width = f32::from(window.viewport_size().width);
                let sidebar = if compact {
                    0.
                } else {
                    self.appearance.sidebar_width(width)
                };
                return root.child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .when(!compact, |d| d.child(self.sidebar(px(sidebar), lights, cx)))
                        .child(
                            div().flex().flex_1().min_w_0().overflow_hidden().child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .relative()
                                    .left(px(self.navigation.offset * (width - sidebar)))
                                    .child(media),
                            ),
                        ),
                );
            }
            return root
                .child(media)
                .children(self.format_toolbar(window, cx))
                .children(self.link_dialog(cx));
        }
        let width = f32::from(window.viewport_size().width);
        let sidebar = self.appearance.sidebar_width(width);
        let docked = self.panel == Panel::Manage
            && self.chat_info_open()
            && width >= sidebar + drawer::WIDTH + 434.;
        let navigation = if drawer || !compact {
            0.
        } else {
            self.navigation.offset
        };
        let forwarding = self.forward.as_ref().filter(|_| self.panel == Panel::Chats);
        let signed_out = self.session.is_none();
        #[cfg(feature = "desktop-tests")]
        let signed_out = signed_out && !self.preview;
        if !drawer && forwarding.is_none() && (signed_out || self.panel != Panel::Chats) {
            return root
                .items_center()
                .justify_center()
                .when(lights, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .w_full()
                            .child(drawer::title_row(px(54.))),
                    )
                })
                .map(|d| {
                    let panel = self.account_panel(cx);
                    if signed_out && self.restored && self.panel == Panel::Chats {
                        d.bg(tone(0xf5f5f7))
                            .child(account::login::layout(panel, width))
                    } else {
                        d.child(panel)
                    }
                });
        }
        let inline = cfg!(target_os = "macos")
            && !list_only
            && self.current.is_some()
            && self.thread.is_none();
        let mut banner = self.current_call().map(|call| {
            let mut available = width;
            if inline && !compact {
                available -= sidebar;
            }
            if inline && docked {
                available -= drawer::WIDTH;
            }
            self.call_banner(call, available, cx)
        });
        root.when(self.recovery_pending, |d| {
            d.child(
                Button::new("restore-history")
                    .ghost()
                    .label(crate::tr::restore_encrypted_history())
                    .on_click(cx.listener(|v, _, w, cx| {
                        if !v.busy {
                            v.error = None;
                            v.offer_recovery(w, cx);
                        }
                    })),
            )
        })
        .when(!inline, |d| d.children(banner.take()))
        .when_some(pending, |d, id| {
            d.child(div().p_2().child(crate::tr::verification_notification(&id)))
        })
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .relative()
                .when(docked, |d| d.mr(px(drawer::WIDTH)))
                .when(drawer || forwarding.is_some(), |d| {
                    d.capture_key_down(cx.listener(|v, _, w, cx| {
                        v.drawer_focus.focus(w, cx);
                        w.prevent_default();
                        cx.stop_propagation();
                    }))
                })
                .child(self.appearance.wallpaper(window.viewport_size()))
                .overflow_hidden()
                .when(!compact || list_only || navigation > 0., |d| {
                    let list = self.sidebar(px(if compact { width } else { sidebar }), lights, cx);
                    if compact && !list_only {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .left(px(-0.16 * width * (1. - navigation)))
                                .child(list),
                        )
                    } else if compact && navigation < 0. {
                        d.child(
                            div()
                                .flex()
                                .relative()
                                .left(px(width * navigation))
                                .child(list),
                        )
                    } else {
                        d.child(list)
                    }
                })
                .when(!list_only, |d| match &self.current {
                    Some(_) if self.thread.is_some() => {
                        d.child(self.discussion(lights && compact, cx))
                    }
                    Some(chat) => d.child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .relative()
                            .left(px(navigation * width))
                            .when(compact && navigation > 0., |d| {
                                d.bg(tone(0xf5f5f7)).occlude()
                            })
                            .child(self.conversation(
                                chat,
                                window.viewport_size(),
                                lights && compact,
                                banner,
                                cx,
                            )),
                    ),
                    None => d.child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(crate::tr::select_a_chat()),
                    ),
                }),
        )
        .when(
            self.manager.invite_sent.is_some() && self.panel == Panel::Chats,
            |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(68.))
                        .left_0()
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .id("invite-sent")
                                .test_support()
                                .rounded_full()
                                .border_1()
                                .border_color(appearance::surface_border())
                                .shadow_md()
                                .px_4()
                                .py_2()
                                .bg(tone(0xffffff))
                                .text_color(tone(0x1d8a4e))
                                .child(tr::invitation_sent()),
                        ),
                )
            },
        )
        .when(
            (self.is_copied("toast-copy")
                || self.is_copied("toast-export")
                || self.is_copied("toast-recovery"))
                && self.manager.invite_sent.is_none()
                && self.panel == Panel::Chats,
            |d| {
                let label = if self.is_copied("toast-export") {
                    tr::chat_exported()
                } else if self.is_copied("toast-recovery") {
                    tr::key_accepted_decrypting_history_may_take_time()
                } else {
                    tr::copy()
                };
                d.child(
                    div()
                        .absolute()
                        .bottom(px(68.))
                        .left_0()
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .id("copied-toast")
                                .rounded_full()
                                .border_1()
                                .border_color(appearance::surface_border())
                                .shadow_md()
                                .px_4()
                                .py_2()
                                .bg(tone(0xffffff))
                                .text_color(tone(0x1d8a4e))
                                .child(format!("✓ {label}")),
                        ),
                )
            },
        )
        .children(self.room_actions(cx))
        .children(self.profile_picker(cx))
        .when(drawer, |d| {
            d.child(self.drawer(docked, windowed, window, cx))
        })
        .when_some(forwarding, |d, f| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .occlude()
                    .track_focus(&self.drawer_focus)
                    .tab_group()
                    .bg(appearance::scrim())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, w, cx| {
                            if !v.busy {
                                v.cancel_forward(w, cx);
                            }
                        }),
                    )
                    .child(self.forward_panel(f, cx)),
            )
        })
        .children(self.event_inspector_modal(cx))
        .children(self.group_editor(cx))
        .children(self.format_toolbar(window, cx))
        .children(self.link_dialog(cx))
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
pub(crate) mod tests {
    use super::{Messenger, grouped};
    use gpui_kit::{TestAppContext, test::TestWindowExt};
    #[test]
    fn draft_preview_keeps_one_line_and_handles_an_empty_reply() {
        let mut draft = crate::Draft {
            text: "  \n  Привет 👋  \nещё текст".into(),
            ..Default::default()
        };
        assert_eq!(super::draft_preview(&draft), Some("Привет 👋"));
        draft.text = "  ".into();
        assert_eq!(super::draft_preview(&draft), None);
        draft.reply = Some("$reply".into());
        assert_eq!(
            super::draft_preview(&draft),
            Some(crate::tr::reply_preview())
        );
    }

    pub(crate) fn room() -> element_native::Chat {
        element_native::Chat {
            id: "!one:example.org".into(),
            title: "Room".into(),
            unread: 0,
            marked_unread: false,
            mentioned: false,
            invited: false,
            encrypted: true,
            direct: false,
            favourite: false,
            archived: false,
            folders: vec![],
            space: false,
            alerts: element_native::Alerts::Default,
            topic: None,
            preview: None,
            latest_event: None,
            latest: 0,
        }
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn incoming_video_keeps_all_actions_visible_in_narrow_chat() {
        use element_native::{CallInfo, CallPhase};
        use gpui_kit::{AppContext, Context, Entity, IntoElement, Render, Window, px, size};
        struct Banner(Entity<Messenger>);
        impl Render for Banner {
            fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.0.update(cx, |v, cx| {
                    let call = CallInfo {
                        id: "call".into(),
                        room: v.rooms[0].id.clone(),
                        phase: CallPhase::Incoming,
                        video: true,
                        seconds: 0,
                    };
                    v.call_banner(call, w.viewport_size().width.into(), cx)
                })
            }
        }
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            Banner(cx.new(|cx| {
                let mut view = Messenger::new(w, cx);
                view.rooms.push(element_native::Chat {
                    title: "Очень длинное название группы ".repeat(6),
                    ..room()
                });
                view
            }))
        });
        for width in [660., 434., 375.] {
            cx.simulate_resize(size(px(width), px(360.)));
            cx.update(|w, cx| {
                w.render_frame(cx);
                for name in ["accept-audio", "accept-call", "end-call"] {
                    let bounds = w.find(name).bounds();
                    assert!(
                        bounds.left() >= px(0.) && bounds.right() <= px(width),
                        "{name} {bounds:?}"
                    );
                    assert!(bounds.size.width >= px(35.) && bounds.size.height >= px(35.));
                }
            });
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn media_keeps_the_chat_header_and_window_controls_in_place() {
        use gpui_kit::{px, size};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (v, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.appearance.motion = crate::motion::Mode::Off;
            v.current = Some(room());
            v
        });
        for width in [1232., 760., 420.] {
            cx.simulate_resize(size(px(width), px(480.)));
            cx.update(|w, cx| {
                w.render_frame(cx);
                let header = w.find("chat-header").bounds();
                let folders = w.try_find("folders").map(|f| f.bounds());
                v.update(cx, |v, cx| {
                    v.show_media(w, cx);
                    cx.notify();
                });
                w.render_frame(cx);
                assert_eq!(folders, w.try_find("folders").map(|f| f.bounds()));
                assert_eq!(w.find("media-header").bounds(), header);
                if width < 760. {
                    assert!(w.find("close-media").bounds().left() >= px(84.));
                }
                v.update(cx, |v, cx| {
                    v.transfer = Some(element_native::Transfer::new());
                    cx.notify();
                });
                w.render_frame(cx);
                assert_eq!(w.find("media-header").bounds(), header);
                assert!(w.find("cancel-download").bounds().top() >= header.bottom());
                v.update(cx, |v, _| v.transfer = None);
                w.press("escape", cx);
                v.update(cx, |v, cx| {
                    v.show_location(w, cx);
                    cx.notify();
                });
                w.render_frame(cx);
                assert_eq!(w.find("media-header").bounds().top(), header.top());
                assert!(w.find("close-media").bounds().left() >= px(84.));
                w.press("escape", cx);
            });
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn unified_header_keeps_controls_clear_of_traffic_lights() {
        use gpui_kit::{px, size};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(element_native::Chat {
                title: "Очень длинное название группы ".repeat(5),
                ..room()
            });
            v
        });
        for width in [1100., 760., 540., 375.] {
            cx.simulate_resize(size(px(width), px(600.)));
            cx.update(|w, cx| {
                w.render_frame(cx);
                let wide = width >= 760.;
                let first = w.find(if wide { "folders" } else { "back-rooms" }).bounds();
                assert!(first.left() >= px(80.), "{first:?}");
                let header = w.find("chat-header").bounds();
                assert_eq!(w.try_find("chat-photo").is_some(), width >= 460.);
                assert_eq!(header.size.height, px(54.));
                if wide {
                    assert_eq!(w.find("sidebar-header").bounds().bottom(), header.bottom());
                }
                assert!(
                    w.find("room-settings").bounds().right() <= header.right(),
                    "{header:?} {:?}",
                    w.find("room-settings").bounds()
                );
                assert!(w.find("find").bounds().left() > first.right());
            });
        }
        cx.update(|w, cx| {
            w.click("room-settings", cx);
            w.render_frame(cx);
            assert!(w.try_find("popup-menu").is_some());
        });
    }

    #[test]
    fn reader_modes_respect_direct_chats_and_latest_outgoing_boundary() {
        use super::Readers;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(room());
            let mut history = crate::scroll::page(0..4, false);
            history.people.readers = (0..3).map(|i| format!("@reader{i}:test")).collect();
            history.people.activity = history.people.readers.clone();
            history.people.activity.push("@later:test".into());
            for (post, count) in history.posts.iter_mut().zip([3, 0, 3, 1]) {
                post.activity_count = if count == 3 { 4 } else { count };
                post.mine = count > 0;
                post.seen = post.mine;
                post.reader_count = count;
            }
            v.show(history);
            v
        });
        cx.update(|w, cx| {
            for direct in [true, false] {
                for mode in [
                    Readers::Inline,
                    Readers::Below,
                    Readers::Checks,
                    Readers::Boundary,
                ] {
                    view.update(cx, |v, cx| {
                        v.current.as_mut().unwrap().direct = direct;
                        v.appearance.readers = mode;
                        v.scroll.remeasure();
                        cx.notify();
                    });
                    w.render_frame(cx);
                    assert_eq!(w.try_find(("readers", 0usize)).is_some(), !direct);
                    assert!(w.try_find(("readers", 1usize)).is_none());
                    assert!(w.try_find(("reader-boundary", 0usize)).is_none());
                    assert_eq!(
                        w.try_find(("reader-boundary", 2usize)).is_some(),
                        !direct && mode == Readers::Boundary
                    );
                }
            }
            w.hover(("reader-boundary", 2usize), cx);
            w.render_frame(cx);
            assert!(w.try_find(("reader", 2usize)).is_some());
            assert!(w.try_find(("reader", 3usize)).is_none());
            w.press("escape", cx);
            w.render_frame(cx);
            w.hover(("readers", 2usize), cx);
            w.render_frame(cx);
            assert!(w.try_find(("reader", 2usize)).is_some());
            assert!(w.try_find(("reader", 3usize)).is_none());
        });
    }

    #[test]
    fn reader_badge_shows_all_readers_on_hover_and_focus() {
        use gpui_kit::{ScrollDelta, point, px};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(room());
            let mut history = crate::scroll::page(0..3, false);
            history.people.readers = (0..20).map(|i| format!("@reader{i}:test")).collect();
            for (post, count) in history.posts.iter_mut().zip([20, 1, 0]) {
                post.mine = true;
                post.seen = count > 0;
                post.reader_count = count;
            }
            v.show(history);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find(("readers", 2usize)).is_none());
            w.hover(("readers", 0usize), cx);
            w.render_frame(cx);
            w.hover("reader-list", cx);
            w.render_frame(cx);
            w.scroll(
                "reader-list",
                ScrollDelta::Pixels(point(px(0.), px(-600.))),
                cx,
            );
            w.render_frame(cx);
            assert!(w.try_find(("reader", 19usize)).is_some());
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(w.try_find("reader-list").is_none());
        });
        cx.update(|w, _| w.activate_window());
        cx.run_until_parked();
        for _ in 0..40 {
            if cx.update(|w, cx| {
                w.focus_next(cx);
                w.render_frame(cx);
                view.read(cx).reader_list.as_ref().map(|r| r.0.as_str()) == Some("$1")
            }) {
                break;
            }
        }
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).reader_list.as_ref().map(|r| r.0.as_str()),
                Some("$1")
            );
            assert!(w.try_find(("reader", 0usize)).is_some());
            assert!(w.try_find(("reader", 1usize)).is_none());
        });
    }

    #[test]
    fn sidebar_menu_tracks_clicked_room_without_switching_chats() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.rooms = vec![room()];
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.right_click("room-!one:example.org", cx);
            w.render_frame(cx);
            assert!(w.try_find("room-actions").is_some());
            assert!(view.read(cx).current.is_none());
            w.press("escape", cx);
            assert!(view.read(cx).room_menu.is_none());
            w.right_click("room-!one:example.org", cx);
            view.update(cx, |v, _| v.replace_rooms(vec![]));
            assert!(view.read(cx).room_menu.is_none());
        });
    }

    #[test]
    fn search_input_captures_arrows_and_resets_selection_on_change() {
        use gpui_kit::{AppContext, Context, Entity, IntoElement, Render, Window};
        struct Sidebar(Entity<Messenger>);
        impl Render for Sidebar {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.0.update(cx, |v, cx| {
                    v.sidebar(gpui_kit::px(350.), false, cx).into_any_element()
                })
            }
        }
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (scene, cx) = app.add_window_view(|w, cx| {
            Sidebar(cx.new(|cx| {
                let mut view = Messenger::new(w, cx);
                view.rooms = vec![
                    room(),
                    element_native::Chat {
                        id: "!second:test".into(),
                        ..room()
                    },
                ];
                view.search.update(cx, |f, cx| {
                    f.set_value("room", w, cx);
                    f.focus(w, cx);
                });
                view
            }))
        });
        cx.update(|w, cx| {
            let view = scene.read(cx).0.clone();
            w.render_frame(cx);
            w.press("down", cx);
            w.press("down", cx);
            assert_eq!(
                view.read(cx).sidebar.search_choice.as_deref(),
                Some("!second:test")
            );
            w.press("up", cx);
            assert_eq!(
                view.read(cx).sidebar.search_choice.as_deref(),
                Some("!one:example.org")
            );
            w.press("end", cx);
            w.press("backspace", cx);
            w.render_frame(cx);
        });
        cx.update(|_, cx| {
            let view = scene.read(cx).0.clone();
            assert_eq!(view.read(cx).search.read(cx).value().as_ref(), "roo");
            assert!(view.read(cx).sidebar.search_choice.is_none());
            assert!(view.read(cx).current.is_none());
        });
    }

    #[test]
    fn search_arrows_follow_room_identity_and_never_redirect_after_removal() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.rooms = (0..3)
                .map(|i| element_native::Chat {
                    id: format!("!{i}:test"),
                    ..room()
                })
                .collect();
            v
        });
        cx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.move_result(true, cx);
                v.move_result(true, cx);
                assert_eq!(v.search_result(cx).unwrap().id, "!1:test");
                v.rooms.swap(0, 1);
                v.move_result(false, cx);
                assert_eq!(v.search_result(cx).unwrap().id, "!1:test");
                v.rooms.remove(0);
                assert!(v.search_result(cx).is_none());
                v.move_result(false, cx);
                assert_eq!(v.search_result(cx).unwrap().id, "!2:test");
                v.rooms.clear();
                v.move_result(true, cx);
                assert!(v.search_result(cx).is_none());
            })
        });
    }

    #[test]
    fn empty_filter_waits_for_sync_but_search_always_reports_no_matches() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.panel = crate::Panel::Account;
            v.rooms = vec![room()];
            v.sidebar.filter = 3;
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("empty-chats").is_none());
            view.update(cx, |v, cx| {
                v.connection = Some(crate::Connection::Online);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("empty-chats").is_some());
            view.update(cx, |v, cx| {
                v.connection = Some(crate::Connection::Offline);
                v.sidebar.filter = 0;
                v.search.update(cx, |f, cx| f.set_value("missing", w, cx));
            });
            w.render_frame(cx);
            assert!(w.try_find("empty-chats").is_some());
        });
    }

    #[test]
    fn ordered_room_ids() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.replace_rooms(
                    ["A", "B", "C", "D", "E"]
                        .into_iter()
                        .map(|id| element_native::Chat {
                            id: id.into(),
                            direct: id == "A",
                            unread: u64::from(id == "B"),
                            favourite: matches!(id, "B" | "C"),
                            archived: id == "C",
                            space: matches!(id, "D" | "E"),
                            invited: id == "E",
                            ..room()
                        })
                        .collect(),
                );
                for (i, expected) in ["ABE", "A", "BE", "B", "B"].iter().enumerate() {
                    v.sidebar.filter = i;
                    assert_eq!(
                        v.filtered_chats(cx)
                            .map(|r| r.id.as_str())
                            .collect::<String>(),
                        *expected
                    );
                }
                v.rooms[0].marked_unread = true;
                v.sidebar.filter = 3;
                assert_eq!(
                    v.filtered_chats(cx)
                        .map(|c| c.id.as_str())
                        .collect::<Vec<_>>(),
                    ["A", "B"]
                );
                for chat in &mut v.rooms {
                    chat.folders = vec!["Работа".into()];
                }
                v.sidebar.filter = 5;
                assert_eq!(
                    v.filtered_chats(cx)
                        .map(|c| c.id.as_str())
                        .collect::<Vec<_>>(),
                    ["A", "B"]
                );
                v.sidebar.select(5, Some("Работа".into()));
                v.rooms[0].folders.push("Дом".into());
                v.validate_folder();
                assert_eq!(v.sidebar.filter, 6);
                v.clear_account(w, cx);
                assert_eq!(v.sidebar.filter, 0);
                assert!(v.sidebar.selected_folder.is_none());
                assert!(v.sidebar.cache.borrow().is_none());
            })
        });
    }

    #[test]
    fn sidebar_reuses_indices_until_rooms_filter_or_search_change() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                let mut direct = room();
                direct.direct = true;
                direct.id = "!two:test".into();
                direct.title = "Москва".into();
                v.replace_rooms(vec![room(), direct.clone()]);
                assert_eq!(&*v.sidebar_indices(cx), &[0, 1]);
                v.sidebar.filter = 1;
                assert_eq!(&*v.sidebar_indices(cx), &[1]);
                v.search.update(cx, |f, cx| f.set_value(" ROOM ", w, cx));
                assert!(v.sidebar_indices(cx).is_empty());
                v.search.update(cx, |f, cx| f.set_value(" МОС ", w, cx));
                let matches = v.sidebar_indices(cx);
                assert_eq!(&*matches, &[1]);
                assert!(std::rc::Rc::ptr_eq(&matches, &v.sidebar_indices(cx)));
                v.replace_rooms(vec![direct, room()]);
                assert_eq!(&*v.sidebar_indices(cx), &[0]);
                v.replace_rooms(vec![]);
                assert!(v.sidebar_indices(cx).is_empty());
            });
        });
    }

    #[test]
    fn multiline_unread_previews_stay_inside_the_room_row() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.panel = crate::Panel::Account;
            v.rooms = vec![
                element_native::Chat {
                    unread: 1,
                    preview: Some("Первая строка\nВторая строка ".repeat(10)),
                    ..room()
                },
                element_native::Chat {
                    id: "!two:test".into(),
                    unread: 123,
                    mentioned: true,
                    alerts: element_native::Alerts::Silent,
                    title: "Тема\nчата".into(),
                    topic: Some("Один\r\nДва\nТри".into()),
                    ..room()
                },
                element_native::Chat {
                    id: "!three:test".into(),
                    preview: Some("Коротко".into()),
                    ..room()
                },
            ];
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(
                w.within("room-!two:test")
                    .try_find("unread-mention")
                    .is_some()
            );
            assert!(
                w.within("room-!three:test")
                    .try_find("unread-mention")
                    .is_none()
            );
            assert!(w.within("room-!two:test").try_find("room-muted").is_some());
            assert!(
                w.within("room-!three:test")
                    .try_find("room-muted")
                    .is_none()
            );
            let normal = w
                .within("room-!three:test")
                .find("room-text")
                .bounds()
                .size
                .height;
            for id in ["room-!one:example.org", "room-!two:test"] {
                let row = w.find(id).bounds();
                let text = w.within(id).find("room-text").bounds();
                assert_eq!(row.size.height, super::px(72.));
                assert_eq!(text.size.height, normal);
                assert!(text.top() >= row.top() && text.bottom() <= row.bottom());
            }
        });
    }

    #[test]
    fn ten_thousand_rooms_only_mount_visible_rows_and_scroll_to_selection() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.panel = crate::Panel::Account;
            v.rooms = (0..10000)
                .map(|i| element_native::Chat {
                    id: format!("!{i}:test"),
                    ..room()
                })
                .collect();
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("room-!0:test").is_some());
            assert!(w.try_find("room-!9000:test").is_none());
            view.update(cx, |v, cx| {
                v.room_list_scroll(cx)
                    .scroll_to_item(9000, gpui_kit::ScrollStrategy::Center);
                cx.notify()
            });
            w.render_frame(cx);
            assert!(w.try_find("room-!9000:test").is_some());
            view.update(cx, |v, cx| {
                v.sidebar.filter = 2;
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("room-!0:test").is_some());
            view.update(cx, |v, cx| {
                v.sidebar.filter = 0;
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("room-!9000:test").is_some());
            view.update(cx, |v, cx| {
                v.search.update(cx, |f, cx| f.set_value("missing", w, cx));
            });
            w.render_frame(cx);
            assert!(w.try_find("room-!9000:test").is_none());
            view.update(cx, |v, cx| {
                v.search.update(cx, |f, cx| f.set_value("", w, cx));
            });
            w.render_frame(cx);
            assert!(w.try_find("room-!9000:test").is_some());
        });
    }
    #[test]
    fn author_hit_area_ends_before_the_device_warning_and_message_edge() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(room());
            let mut history = crate::scroll::page(0..2, false);
            history.posts[0].body = "A much wider message than its author's name".into();
            history.posts[1].sender = "@b:example.org".into();
            history
                .people
                .trust
                .unsigned_users
                .push(history.posts[0].sender.clone());
            v.show(history);
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            let name = w.find(("author", 0usize)).bounds();
            let badge = w.find(("author-warning", 0usize)).bounds();
            assert!(name.right() <= badge.left());
            assert!(badge.right() < w.find(("bubble", 0usize)).bounds().right());
            assert!(w.try_find(("author-warning", 1usize)).is_none());
        });
    }

    #[test]
    fn grouping_breaks_at_five_minutes_reactions_threads_replies_and_sender_changes() {
        let posts = crate::scroll::tests::page(1..3, false).posts;
        let mut previous = posts[0].clone();
        let mut next = posts[1].clone();
        next.timestamp += 299_999;
        assert!(grouped(&previous, &next));
        next.system = Some(element_native::SystemEvent::Call);
        assert!(!grouped(&previous, &next));
        assert!(!grouped(&next, &previous));
        next.system = None;
        next.timestamp += 1;
        assert!(!grouped(&previous, &next));
        next.timestamp = previous.timestamp;
        next.reply_to = Some("$other".into());
        assert!(!grouped(&previous, &next));
        next.reply_to = None;
        previous.thread_replies = 1;
        assert!(!grouped(&previous, &next));
        previous.thread_replies = 0;
        previous.reactions.push(element_native::Reaction {
            key: "👍".into(),
            count: 1,
            mine: false,
        });
        assert!(!grouped(&previous, &next));
        previous.reactions.clear();
        next.sender = "@other:test".into();
        assert!(!grouped(&previous, &next));
    }
    #[cfg(all(test, feature = "desktop-tests"))]
    #[test]
    fn privacy_screen_replaces_the_chat_tree() {
        use gpui_kit::{TestAppContext, test::TestWindowExt};
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.preview = true;
                v.privacy.enabled = true;
                v.privacy.checking = true;
                v.privacy.activity.set(Some(
                    std::time::Instant::now() - std::time::Duration::from_secs(301),
                ));
                v.check_timeout(w, cx);
                assert!(!v.privacy.checking);
                assert!(v.privacy.locked);
            })
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("unlock-app").is_some());
            assert!(w.try_find("empty-chats").is_none());
        });
    }
}
