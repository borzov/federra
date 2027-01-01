//! Native Spaces navigation. The same management stack owns forms and Matrix commands.
use super::*;
use routes::Sheet;
#[cfg(feature = "desktop-tests")]
mod sample;
#[cfg(feature = "desktop-tests")]
pub(crate) mod stage_two;
use Manage::*;
use element_native::{SpaceCard, SpaceInfo, localize::members};
use gpui_kit::component::Sizable;

#[derive(Default)]
pub(super) struct SpaceView {
    #[cfg(feature = "desktop-tests")]
    pub(in crate::management) stage_two: bool,
    list: ScrollHandle,
    directory: Option<directory::DirectoryForm>,
    sheets: HashMap<usize, Sheet>,
    pub(super) retry: Option<Manage>,
    pub(super) reload_on_back: std::collections::HashSet<String>,
    senders: HashMap<String, String>,
    pub(super) ticker: Option<Task<()>>,
    pub(super) restricted: bool,
    pub(super) name_required: bool,
    cover: Option<(String, Arc<Image>)>,
    loading: Option<Task<()>>,
    #[cfg(feature = "desktop-tests")]
    sample: HashMap<String, (SpaceInfo, Option<Arc<Image>>)>,
}

macro_rules! icon {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/icons/",
            $name,
            ".svg"
        )) as &'static [u8]
    };
}
pub(super) mod directory;
mod routes;
const BLUE: u32 = 0x0878dc;
const SOFT: u32 = 0xe6f2ff;
const GRAY: u32 = 0x62758c;
const LINE: u32 = 0xe6ecf2;
fn column() -> Div {
    div().flex().flex_col().min_w_0()
}
fn line() -> Div {
    div().flex().items_center().min_w_0()
}
fn glyph(data: &'static [u8], size: f32) -> impl IntoElement + Styled {
    svg()
        .data(data)
        .size(px(size))
        .flex_none()
        .text_color(tone(0x146fc8))
}
fn badge(data: &'static [u8], size: f32, color: u32) -> Div {
    line()
        .size(px(size))
        .flex_none()
        .justify_center()
        .rounded_full()
        .text_color(rgb(0xffffff))
        .bg(linear_gradient(
            145.,
            linear_color_stop(rgb(color).blend(rgba(0xffffff55)), 0.),
            linear_color_stop(rgb(color), 1.),
        ))
        .child(glyph(data, size * 0.5).text_color(rgb(0xffffff)))
}
fn caption(s: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(tone(GRAY))
        .child(s.into())
}
fn row_label(title: &str, subtitle: &str, action: Option<&str>) -> String {
    let mut result = title.to_owned();
    for detail in [Some(subtitle), action]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
    {
        result.push_str(", ");
        result.push_str(detail);
    }
    result
}

fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    line()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .cursor_pointer()
        .flex_none()
        .gap(px(10.))
        .h(px(42.))
        .px(px(13.))
        .rounded(px(10.))
        .text_color(tone(0x146fc8))
        .font_weight(FontWeight::MEDIUM)
        .hover(|s| s.opacity(0.78))
        .focus_visible(|s| s.border_1().border_color(tone(0x146fc8)))
}
fn tool(id: &'static str, label: &'static str, data: &'static [u8]) -> Stateful<Div> {
    button(id, label)
        .justify_center()
        .px_0()
        .w(px(40.))
        .child(glyph(data, 20.))
}
fn action(
    id: impl Into<ElementId>,
    label: &'static str,
    data: &'static [u8],
    primary: bool,
) -> Stateful<Div> {
    button(id, label)
        .justify_center()
        .bg(tone(SOFT))
        .when(primary, |d| d.bg(rgb(BLUE)).text_color(rgb(0xffffff)))
        .child(glyph(data, 18.).when(primary, |d| d.text_color(rgb(0xffffff))))
        .child(label)
}
fn copy(title: String, sub: String, selected: bool) -> Div {
    column()
        .flex_1()
        .gap(px(3.))
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .when(!sub.is_empty(), |d| {
            d.child(
                div()
                    .truncate()
                    .text_size(px(13.))
                    .font_weight(FontWeight::NORMAL)
                    .when(!selected, |s| s.text_color(tone(GRAY)))
                    .child(sub),
            )
        })
}
fn choice(label: &str, action: Manage) -> Choice {
    Choice {
        member: None,
        label: label.into(),
        action,
        prompt: None,
        confirmation: None,
    }
}
fn page(title: &str, rows: Vec<Choice>) -> Management {
    Management {
        space: None,
        title: title.into(),
        rows,
    }
}
fn mode(rule: &str) -> &str {
    match rule {
        "invite" => tr::spaces_closed(),
        "public" => tr::spaces_public(),
        "restricted" => tr::spaces_members(),
        _ => element_native::rule_label(rule),
    }
}

fn art(id: &str) -> (&'static [u8], u32) {
    #[cfg(feature = "desktop-tests")]
    match id {
        "walk" => return (icon!("camera"), 0x497cfe),
        "lab" => return (icon!("image"), 0x9255e8),
        "bike" => return (icon!("bike"), 0x16ab98),
        "team" => return (icon!("lock"), 0x7386a1),
        "kitchen" | "meetup" => return (icon!("coffee"), 0xe98937),
        "books" => return (icon!("book-open"), 0xfa7730),
        "ideas" => return (icon!("feather"), 0x9255e8),
        "spare" => return (icon!("trees"), 0x16ab98),
        _ => {}
    }
    let hash = id.bytes().map(u64::from).sum::<u64>();
    match hash % 12 {
        0 | 4 => (icon!("palette"), 0x9055e8),
        2 | 10 => (icon!("book-open"), 0xfa7730),
        1 | 3 => (icon!("radio"), 0xf98135),
        8 | 11 => (icon!("messages-square"), 0x1083eb),
        5 | 7 => (icon!("backpack"), 0x0ca995),
        _ => (icon!("compass"), 0x4563ec),
    }
}

impl Messenger {
    pub(super) fn reopen_publication(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.sheet(Sheet::Publish, w, cx);
    }
    pub(super) fn trim_sheets(&mut self) {
        let depth = self.manager.pages.len();
        self.manager
            .workspace
            .sheets
            .retain(|index, _| *index <= depth);
        if !self
            .manager
            .pages
            .iter()
            .any(|(route, _)| matches!(route, SearchSpaces { .. }))
        {
            self.manager.workspace.directory = None;
        }
        self.manager.workspace.retry = None;
    }
    pub(crate) fn show_space_workspace(&self) -> bool {
        self.panel == Panel::Manage && !self.in_settings && self.manager.in_spaces()
    }
    pub(super) fn load_space_cover(&mut self, id: String, cx: &mut Context<Self>) {
        self.manager.workspace.loading = None;
        let Some(s) = self.session.clone() else {
            return;
        };
        if !s.space_info(&id).is_some_and(|i| i.has_avatar) {
            return;
        }

        if self
            .manager
            .workspace
            .cover
            .as_ref()
            .is_some_and(|(key, _)| key == &id)
        {
            return;
        }
        let key = id.clone();
        let epoch = self.account_epoch;
        self.manager.workspace.loading = Some(cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { s.space_cover(&id) }).await;
            if let Ok(bytes) = result {
                let _ = this.update(cx, |v, cx| {
                    if epoch == v.account_epoch
                        && !v.privacy.locked
                        && v.manager
                            .pages
                            .iter()
                            .any(|(_, p)| p.space.as_ref().is_some_and(|c| c.id == key))
                    {
                        v.manager.workspace.cover =
                            Some((key, Arc::new(Image::from_bytes(ImageFormat::Png, bytes))));
                        cx.notify();
                    }
                });
            }
        }));
    }
    fn info_for(&self, m: &Manager, id: &str) -> Option<SpaceInfo> {
        #[cfg(feature = "desktop-tests")]
        if let Some((info, _)) = m.workspace.sample.get(id) {
            return Some(info.clone());
        }
        let _ = m;
        self.session.as_ref()?.space_info(id)
    }
    fn space_picture(&self, m: &Manager, id: &str, size: f32, cx: &Context<Self>) -> Div {
        #[cfg(feature = "desktop-tests")]
        if let Some((_, Some(pic))) = m.workspace.sample.get(id) {
            return div().size(px(size)).flex_none().child(
                img(pic.clone())
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded_full(),
            );
        }
        let (data, color) = art(id);
        let fallback = badge(data, size, color);
        if self.rooms.iter().any(|c| c.id == id && !c.invited)
            || self.info_for(m, id).is_some_and(|i| i.has_avatar)
        {
            self.space_avatar(id, size, fallback, cx)
        } else {
            fallback
        }
    }
    fn space_root(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.space_return.take() {
            self.manager = m;
        }
        self.panel = Panel::Manage;
        self.manager.pending = None;
        self.manager.extra_fields.clear();
        self.manager.history.clear();
        self.manager.workspace.directory = None;
        self.manager.refresh_parent = None;
        self.manager.workspace.reload_on_back.clear();
        self.manager.workspace.sheets.clear();
        self.manager.workspace.retry = None;
        self.manager.selected_row = None;
        self.manager.restored_row = None;
        self.manager.scroll = Default::default();
        self.manager.pages.retain(|(a, _)| *a == Spaces);
        self.manager.pages.truncate(1);
        if self.manager.pages.is_empty() {
            self.manager
                .pages
                .push((Spaces, page(tr::spaces(), vec![])));
        }
        self.drawer_focus.focus(w, cx);
        self.error = None;
        cx.notify();
    }
    fn pick_space_side(&mut self, item: Choice, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.privacy.locked {
            return;
        }
        self.space_root(w, cx);
        self.choose_management(i, item, w, cx);
    }
    fn space_user(&self) -> String {
        #[cfg(feature = "desktop-tests")]
        if self.preview {
            return if self.settings_name.as_deref() == Some("Лев Зорин") {
                "@lev:example.org"
            } else {
                "@anna:example.org"
            }
            .into();
        }
        self.session
            .as_ref()
            .map(|s| {
                s.device_label()
                    .split(" · ")
                    .next()
                    .unwrap_or_default()
                    .to_string()
            })
            .unwrap_or_default()
    }
    fn space_create(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.pick_space_side(
            choice(
                tr::spaces_create(),
                NewSpace {
                    parent: None,
                    public: false,
                    topic: String::new(),
                    alias: String::new(),
                },
            ),
            0,
            w,
            cx,
        )
    }
    fn space_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.begin_directory(String::new(), w, cx)
    }
    fn side_action(
        &self,
        key: &'static str,
        label: &'static str,
        data: &'static [u8],
        i: usize,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let m = self.space_return.as_ref().unwrap_or(&self.manager);
        button(key, label)
            .w_full()
            .gap(px(15.))
            .child(glyph(data, 20.))
            .child(label)
            .when_some(
                m.restored_row
                    .as_ref()
                    .filter(|(j, _)| *j == i && m.pages.len() == 1),
                |d, (_, f)| d.track_focus(f),
            )
            .on_click(cx.listener(move |v, _, w, cx| {
                if v.busy || v.privacy.locked {
                    return;
                }
                match key {
                    "find-space" => v.space_search(w, cx),
                    "space-create" => v.space_create(w, cx),
                    "space-invites" => {
                        v.space_root(w, cx);
                        v.manager.workspace.senders = v
                            .rooms
                            .iter()
                            .filter(|r| r.space && r.invited)
                            .filter_map(|r| v.invited_by(&r.id).map(|s| (r.id.clone(), s)))
                            .collect();
                        let rows = v
                            .rooms
                            .iter()
                            .filter(|c| c.space && c.invited)
                            .map(|c| {
                                choice(
                                    &c.title,
                                    PreviewSpace {
                                        address: c.id.clone(),
                                        via: vec![],
                                    },
                                )
                            })
                            .collect();
                        v.manager.selected_row = Some(i);
                        v.push_sheet(Sheet::Invites, page(tr::spaces_invites(), rows), w, cx);
                    }
                    _ => {
                        let saved = v
                            .space_return
                            .get_or_insert_with(|| std::mem::take(&mut v.manager));
                        saved.chats_only = true;
                        v.close_drawer(w, cx);
                        v.show_rooms(w, cx);
                    }
                }
            }))
    }
    pub(crate) fn space_sidebar(&self, chat: bool, narrow: bool, cx: &Context<Self>) -> Div {
        let m = if chat {
            self.space_return.as_ref().unwrap_or(&self.manager)
        } else {
            &self.manager
        };
        let selected = m
            .pages
            .iter()
            .rev()
            .find_map(|(_, p)| p.space.as_ref().map(|c| (&c.id, &p.title)));
        let invites = self.rooms.iter().filter(|r| r.space && r.invited).count();
        let user = self.space_user();
        let name = self.settings_name.clone().unwrap_or_else(|| {
            user.trim_start_matches('@')
                .split(':')
                .next()
                .unwrap_or_default()
                .to_string()
        });
        let mut items: Vec<_> = self
            .rooms
            .iter()
            .filter(|r| r.space && !r.invited)
            .map(|r| (&r.id, &r.title))
            .collect();
        if let Some(entry) = selected
            && !items.iter().any(|r| r.0 == entry.0)
            && m.pages.iter().any(|(_, p)| {
                p.space
                    .as_ref()
                    .is_some_and(|c| &c.id == entry.0 && c.membership == "join")
            })
        {
            items.insert(0, entry)
        }
        let mut list = column()
            .id("space-list")
            .track_scroll(&m.workspace.list)
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .px(px(10.))
            .pt(px(6.))
            .child(
                self.side_action("find-space", tr::spaces_search(), icon!("search"), 1, cx)
                    .test_support(),
            )
            .child(
                self.side_action("space-create", tr::spaces_create(), icon!("plus"), 0, cx)
                    .test_support(),
            );
        if invites > 0 {
            list = list.child(
                self.side_action("space-invites", tr::spaces_invites(), icon!("mail"), 2, cx)
                    .test_support()
                    .child(div().flex_1())
                    .child(
                        line()
                            .min_w(px(21.))
                            .h(px(21.))
                            .justify_center()
                            .bg(rgb(BLUE))
                            .text_color(rgb(0xffffff))
                            .rounded_full()
                            .px_1()
                            .text_size(px(13.))
                            .child(invites.to_string()),
                    ),
            )
        }
        list = list.child(
            caption(tr::spaces_mine())
                .font_weight(FontWeight::SEMIBOLD)
                .px(px(13.))
                .pt(px(20.))
                .pb(px(10.)),
        );
        if items.is_empty() {
            list = list.child(caption(tr::spaces_welcome()).px_3());
        }
        for (i, (id, title)) in items.into_iter().enumerate() {
            let active = !chat && selected.is_some_and(|r| r.0 == id);
            let info = self.info_for(m, id);
            let sub = info
                .as_ref()
                .map(|i| {
                    if i.member_count > 0 {
                        members(i.member_count)
                    } else {
                        mode(&i.access).into()
                    }
                })
                .unwrap_or_default();
            let key = id.clone();
            list = list.child(
                button(
                    ("space-side", i),
                    row_label(
                        title,
                        &sub,
                        info.as_ref()
                            .filter(|i| i.member_count > 0 && i.access == "invite")
                            .map(|i| mode(&i.access)),
                    ),
                )
                .h(px(70.))
                .gap(px(13.))
                .text_color(tone(0x172438))
                .when(active, |d| d.bg(rgb(0x2088dd)).text_color(rgb(0xffffff)))
                .aria_selected(active)
                .child(self.space_picture(m, id, 48., cx))
                .child(copy(title.clone(), sub, active))
                .when(info.is_some_and(|i| i.access == "invite"), |d| {
                    d.child(glyph(icon!("lock"), 16.).text_color(if active {
                        rgb(0xffffff)
                    } else {
                        tone(GRAY)
                    }))
                })
                .when_some(
                    m.restored_row
                        .as_ref()
                        .filter(|(j, _)| *j == i + 3 && m.pages.len() == 1),
                    |d, (_, f)| d.track_focus(f),
                )
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.pick_space_side(
                        choice("", Manage::SpaceCard { id: key.clone() }),
                        i + 3,
                        w,
                        cx,
                    )
                })),
            );
        }
        let photo = self
            .profile_photo(name.chars().take(1).collect(), cx)
            .size(px(40.))
            .flex_none();
        #[cfg(feature = "desktop-tests")]
        let photo = if m.workspace.sample.contains_key("profile") {
            self.space_picture(m, "profile", 40., cx)
        } else {
            photo
        };
        column()
            .h_full()
            .flex_none()
            .bg(tone(0xffffff))
            .border_r_1()
            .border_color(tone(LINE))
            .when(narrow, |d| d.w_full())
            .when(!narrow, |d| d.w(px(340.)))
            .child(
                drawer::title_row(px(57.))
                    .pl(px(if cfg!(target_os = "macos") { 81. } else { 20. }))
                    .pr(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .child(tr::spaces()),
                    )
                    .child(
                        tool("compose-space", tr::spaces_create(), icon!("square-pen"))
                            .on_click(cx.listener(|v, _, w, cx| v.space_create(w, cx))),
                    ),
            )
            .when(narrow && !chat, |d| {
                d.children(self.retry_banner(cx))
                    .when(m.workspace.retry.is_none(), |d| {
                        d.children(self.error_banner())
                    })
            })
            .child(list.test_support())
            .child(
                column()
                    .p(px(10.))
                    .border_t_1()
                    .border_color(tone(LINE))
                    .child(
                        self.side_action(
                            "my-chats",
                            tr::spaces_chats(),
                            icon!("messages-square"),
                            3,
                            cx,
                        )
                        .test_support(),
                    )
                    .child(
                        button("space-profile", tr::switch_or_add_account())
                            .h(px(54.))
                            .text_color(tone(0x172438))
                            .child(photo)
                            .child(copy(name, user, false))
                            .child(glyph(icon!("refresh-cw"), 16.).text_color(tone(GRAY)))
                            .on_click(cx.listener(|v, _, w, cx| v.show_profiles(w, cx))),
                    ),
            )
    }

    fn space_row(
        &self,
        control: Stateful<Div>,
        i: usize,
        item: &Choice,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let item = item.clone();
        control
            .when_some(
                self.manager.restored_row.as_ref().filter(|(j, _)| *j == i),
                |d, (_, f)| d.track_focus(f),
            )
            .on_click(cx.listener(move |v, _, w, cx| v.choose_management(i, item.clone(), w, cx)))
            .test_support()
    }
    fn space_home(&self, p: &Management, c: &SpaceCard, cx: &Context<Self>) -> Div {
        let m = &self.manager;
        if !c.is_space && !c.syncing {
            return line().justify_center().px_4().child(
                column()
                    .w_full()
                    .max_w(px(530.))
                    .pt_8()
                    .gap_4()
                    .child(
                        column()
                            .items_center()
                            .gap_2()
                            .child(self.space_picture(m, &c.id, 66., cx))
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .child(p.title.clone()),
                            )
                            .child(caption(mode(&c.access))),
                    )
                    .child(self.preview_actions(p, c, cx)),
            );
        }
        let info = self.info_for(m, &c.id);
        let count = info
            .filter(|i| i.member_count > 0)
            .map(|i| i.member_count)
            .or_else(|| (c.member_count > 0).then_some(c.member_count))
            .map(|n| format!(" · {}", members(n)))
            .unwrap_or_default();
        let photo = m.workspace.cover.as_ref().filter(|(key, _)| key == &c.id);
        let (symbol, color) = art(&c.id);
        let mut hero = line()
            .relative()
            .overflow_hidden()
            .w_full()
            .flex_none()
            .px(px(38.))
            .gap(px(18.))
            .text_color(rgb(0xffffff))
            .bg(linear_gradient(
                130.,
                linear_color_stop(rgb(color).blend(rgba(0xffffff55)), 0.),
                linear_color_stop(rgb(color), 1.),
            ));
        if let Some((_, pic)) = photo {
            hero = hero
                .h(px(185.))
                .items_end()
                .pb(px(20.))
                .child(
                    img(pic.clone())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
                .child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(0x0717250a), 0.15),
                    linear_color_stop(rgba(0x071725bd), 1.),
                )));
        } else {
            hero = hero
                .min_h(px(118.))
                .py(px(18.))
                .child(glyph(symbol, 54.).text_color(rgb(0xffffff)))
        }
        hero = hero.child(
            column()
                .relative()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(29.))
                        .line_height(px(34.))
                        .font_weight(FontWeight::BOLD)
                        .child(p.title.clone()),
                )
                .child(
                    line()
                        .gap_1()
                        .text_size(px(14.))
                        .child(
                            glyph(
                                if c.access == "invite" {
                                    icon!("lock")
                                } else {
                                    icon!("globe")
                                },
                                15.,
                            )
                            .text_color(rgb(0xffffff)),
                        )
                        .child(format!("{}{count}", mode(&c.access))),
                ),
        );
        let mut details = column()
            .bg(tone(0xffffff))
            .px(px(38.))
            .py(px(18.))
            .gap(px(14.))
            .when(!c.topic.is_empty(), |d| d.child(c.topic.clone()));
        if let Some(retry) = self.retry_banner(cx) {
            return column().child(hero).child(details.child(retry));
        }
        let preview = c.membership != "join" || c.syncing;
        if preview {
            details = details.child(self.preview_actions(p, c, cx));
            if c.syncing
                || c.membership == "knock"
                || (c.access == "invite" && c.membership != "invite")
            {
                return column().child(hero).child(details);
            }
        }
        let empty = !preview && c.can_edit && c.is_empty;
        let mut actions = line().flex_wrap().gap(px(10.));
        if c.can_edit && !empty {
            actions = actions.child(
                action("space-add", tr::spaces_add(), icon!("plus"), true)
                    .test_support()
                    .on_click(cx.listener(|v, _, w, cx| v.sheet(Sheet::Add, w, cx))),
            )
        }
        for (i, row) in p.rows.iter().enumerate() {
            let (label, data) = match row.action {
                Invite { .. } => (tr::invite(), icon!("user-plus")),
                Members { .. } => (tr::members_title(), icon!("users")),
                _ => continue,
            };
            actions = actions.child(self.space_row(
                action(("manage", i), label, data, false),
                i,
                row,
                cx,
            ));
        }
        details = details.child(actions);
        if m.invite_sent.is_some() {
            details = details.child(caption(tr::sent()))
        }
        if let Some((i, row)) = p
            .rows
            .iter()
            .enumerate()
            .find(|(_, r)| matches!(r.action, PublishSpace { .. }))
        {
            let label = format!(
                "{} {}",
                if c.listed == Some(true) {
                    tr::spaces_listed()
                } else {
                    tr::spaces_unlisted()
                },
                self.space_server()
            );
            details = details.child(
                self.space_row(
                    button(("manage", i), label.clone())
                        .px_0()
                        .h(px(18.))
                        .text_size(px(13.))
                        .text_color(tone(GRAY))
                        .child(glyph(icon!("globe"), 15.).text_color(tone(GRAY)))
                        .child(label)
                        .child(glyph(icon!("chevron-right"), 13.).text_color(tone(GRAY))),
                    i,
                    row,
                    cx,
                ),
            );
        }
        let out = column().child(hero).child(details);
        if empty {
            let mut buttons = line().flex_wrap().justify_center().gap(px(10.));
            let mut start = column()
                .items_center()
                .gap(px(14.))
                .p(px(26.))
                .text_center()
                .child(badge(icon!("messages-square"), 66., BLUE))
                .child(
                    div()
                        .text_size(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .child(tr::spaces_start()),
                )
                .child(
                    caption(tr::spaces_purpose())
                        .max_w(px(345.))
                        .text_size(px(15.)),
                );
            for (i, r) in p.rows.iter().enumerate() {
                let (label, data) = match r.action {
                    NewChat { .. } => (tr::space_create_chat(), icon!("plus")),
                    Candidates { .. } => (tr::space_existing(), icon!("link")),
                    _ => continue,
                };
                buttons = buttons.child(self.space_row(
                    action(
                        ("manage", i),
                        label,
                        data,
                        matches!(r.action, NewChat { .. }),
                    ),
                    i,
                    r,
                    cx,
                ));
            }
            start = start.child(buttons);
            if let Some((i, r)) = p
                .rows
                .iter()
                .enumerate()
                .find(|(_, r)| matches!(r.action, Subspaces { .. }))
            {
                start = start.child(self.space_row(
                    action(("manage", i), tr::space_sub(), icon!("layers"), false),
                    i,
                    r,
                    cx,
                ));
            }
            return out.child(start.id("empty-space").test_support());
        }
        let mut content = column().px(px(38.)).pb_5();
        if preview
            && p.rows
                .iter()
                .any(|r| matches!(r.action, SpaceJoin { knock: false, .. }))
        {
            content = content.child(caption(tr::spaces_join_hint()).pt_4());
        }
        for sub in [false, true] {
            let mut group = column()
                .rounded(px(14.))
                .overflow_hidden()
                .bg(tone(0xffffff));
            let mut n = 0;
            for (i, row) in p.rows.iter().enumerate() {
                let SpaceItem {
                    id,
                    title,
                    is_space,
                    access,
                    membership,
                    member_count,
                    ..
                } = &row.action
                else {
                    continue;
                };
                if *is_space != sub {
                    continue;
                }
                let joined = membership == "join";
                let subtitle = if sub {
                    if *member_count == 0 {
                        mode(access).into()
                    } else {
                        format!("{} · {}", members(*member_count), mode(access))
                    }
                } else if joined {
                    self.rooms
                        .iter()
                        .find(|r| &r.id == id && !r.invited)
                        .and_then(|r| r.preview.clone())
                        .unwrap_or_default()
                } else if access == "public" {
                    tr::spaces_open().into()
                } else {
                    mode(access).into()
                };
                let action = (!joined && !sub).then(|| {
                    if access == "invite" {
                        tr::access()
                    } else {
                        tr::spaces_join()
                    }
                });
                let mut control = button(("manage", i), row_label(title, &subtitle, action))
                    .h(px(66.))
                    .gap(px(13.))
                    .px(px(15.))
                    .text_color(tone(0x172438))
                    .when(n > 0, |d| d.border_t_1().border_color(tone(LINE)))
                    .child(self.space_picture(m, id, 44., cx))
                    .child(copy(title.clone(), subtitle, false));
                if let Some(label) = action {
                    control = control.child(
                        div()
                            .rounded_full()
                            .px_2()
                            .py_1()
                            .text_size(px(13.))
                            .text_color(tone(0x146fc8))
                            .bg(tone(SOFT))
                            .child(label),
                    )
                } else {
                    control = control.child(
                        div()
                            .text_color(tone(GRAY))
                            .child(glyph(icon!("chevron-right"), 16.).text_color(tone(GRAY))),
                    )
                }
                group = group.child(self.space_row(control, i, row, cx));
                n += 1;
            }
            if n == 0 {
                continue;
            }
            let mut head = line()
                .px(px(13.))
                .h(px(55.))
                .pt_2()
                .justify_between()
                .child(
                    caption(if sub { tr::spaces_subs() } else { tr::chats() })
                        .font_weight(FontWeight::SEMIBOLD),
                );
            if !sub
                && let Some((i, r)) = p
                    .rows
                    .iter()
                    .enumerate()
                    .find(|(_, r)| matches!(r.action, NewChat { .. }))
            {
                head = head.child(
                    self.space_row(
                        button(("manage", i), tr::space_create_chat())
                            .px_0()
                            .gap_1()
                            .text_size(px(14.))
                            .child(glyph(icon!("plus"), 16.))
                            .child(tr::space_create_chat()),
                        i,
                        r,
                        cx,
                    ),
                )
            }
            content = content.child(head).child(group);
        }
        for (i, r) in p.rows.iter().enumerate() {
            if matches!(r.action, Info) {
                if !p
                    .rows
                    .iter()
                    .any(|row| matches!(row.action, SpaceItem { .. } | Children { .. }))
                {
                    content = content.child(
                        line()
                            .mt_4()
                            .p_4()
                            .gap_3()
                            .rounded(px(14.))
                            .bg(tone(0xffffff))
                            .child(glyph(icon!("circle"), 18.))
                            .child(
                                column()
                                    .gap_1()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(r.label.clone()),
                                    )
                                    .child(caption(tr::spaces_hidden_hint())),
                            ),
                    );
                } else {
                    content = content.child(caption(r.label.clone()).py_3());
                }
            }
            if matches!(r.action, Children { .. } | Manage::SpaceCard { .. }) {
                content = content.child(self.space_row(
                    button(("manage", i), r.label.clone()).child(r.label.clone()),
                    i,
                    r,
                    cx,
                ));
            }
        }
        out.child(content)
    }
    fn space_form(
        &self,
        item: &Choice,
        input: &Entity<InputState>,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let chat = matches!(item.action, NewChat { .. });
        let public = matches!(item.action, NewSpace { public: true, .. });
        let mut form = column()
            .w_full()
            .max_w(px(533.))
            .gap(px(18.))
            .py(px(if chat { 24. } else { 48. }));
        let field = |label: String, input: &Entity<InputState>| {
            column().gap_2().child(label.clone()).child(
                line()
                    .px_2()
                    .rounded(px(11.))
                    .bg(tone(0xffffff))
                    .h(px(48.))
                    .when(input.read(cx).focus_handle(cx).is_focused(w), |d| {
                        d.border_2().border_color(tone(0x146fc8))
                    })
                    .child(
                        Input::new(input)
                            .large()
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .disabled(self.busy)
                            .aria_label(label),
                    ),
            )
        };
        if !chat {
            form = form.child(
                column()
                    .items_center()
                    .gap(px(15.))
                    .text_center()
                    .pb_4()
                    .child(badge(icon!("layers"), 66., 0x4961ed))
                    .child(
                        caption(tr::spaces_intro())
                            .text_size(px(15.))
                            .max_w(px(350.)),
                    ),
            )
        }
        form = form.child(field(
            if chat {
                tr::spaces_chat_name()
            } else {
                tr::name()
            }
            .into(),
            input,
        ));
        if self.manager.workspace.name_required && input.read(cx).value().trim().is_empty() {
            form = form.child(caption(tr::spaces_name_required()).text_color(tone(0xc43749)));
        }
        if !chat {
            form = form.child(field(
                tr::description().into(),
                &self.manager.extra_fields[0].1,
            ))
        }
        let options = if chat {
            vec![
                ("public", tr::spaces_open(), ""),
                ("restricted", tr::spaces_members(), ""),
                ("invite", tr::spaces_closed(), ""),
            ]
        } else {
            vec![
                ("invite", tr::spaces_private(), tr::invite_only()),
                ("public", tr::spaces_public(), tr::spaces_anyone()),
            ]
        };
        let mut group = column()
            .rounded(px(14.))
            .overflow_hidden()
            .bg(tone(0xffffff));
        for (i, (rule, label, sub)) in options.into_iter().enumerate() {
            let disabled = rule == "restricted" && !self.manager.workspace.restricted;
            let selected = match &item.action {
                NewChat { access, .. } => access == rule,
                _ => public == (rule == "public"),
            };
            let data = match rule {
                "public" => icon!("globe"),
                "restricted" => icon!("users"),
                _ => icon!("lock"),
            };
            let mut b = button(("space-rule", i), label)
                .aria_selected(selected)
                .h(px(if chat { 48. } else { 66. }))
                .gap(px(13.))
                .px(px(15.))
                .text_color(tone(0x172438))
                .when(i > 0, |d| d.border_t_1().border_color(tone(LINE)))
                .when(selected && !chat, |d| d.bg(tone(0xeff6ff)))
                .when(!chat, |d| {
                    d.child(badge(
                        data,
                        44.,
                        if rule == "invite" { 0x7386a1 } else { BLUE },
                    ))
                })
                .when(chat, |d| {
                    d.child(
                        line()
                            .justify_center()
                            .size(px(18.))
                            .rounded_full()
                            .border_1()
                            .border_color(tone(if selected { 0x146fc8 } else { 0xb7c1ca }))
                            .when(selected, |d| {
                                d.child(div().size(px(12.)).rounded_full().bg(rgb(BLUE)))
                            }),
                    )
                })
                .child(copy(
                    label.into(),
                    if disabled {
                        tr::spaces_unsupported()
                    } else {
                        sub
                    }
                    .into(),
                    false,
                ))
                .when(selected && !chat, |d| {
                    d.child(
                        div()
                            .text_color(tone(0x146fc8))
                            .child(glyph(icon!("circle-check"), 20.)),
                    )
                });
            if disabled {
                b = b.opacity(0.6)
            } else {
                b = b.on_click(cx.listener(move |v, _, _, cx| {
                    if v.busy {
                        return;
                    }
                    if let Some((item, _)) = &mut v.manager.pending {
                        match &mut item.action {
                            NewChat { access, .. } => *access = rule.into(),
                            NewSpace { public, .. } => {
                                *public = rule == "public";
                                item.confirmation =
                                    (*public).then(|| tr::create_a_space_anyone_can_join().into());
                            }
                            _ => {}
                        }
                    }
                    v.error = None;
                    cx.notify();
                }))
            }
            group = group.child(b.test_support());
        }
        form = form.child(
            column()
                .gap_2()
                .pt_1()
                .child(
                    caption(tr::who_can_join())
                        .pl_3()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(group),
        );
        if public {
            let user = self.space_user();
            let server = user.split_once(':').map(|(_, s)| s).unwrap_or_default();
            form = form.child(field(
                format!("{} {server}", tr::spaces_alias()),
                &self.manager.extra_fields[1].1,
            ))
        }
        form = form.child(
            caption(if chat {
                tr::spaces_opt_in()
            } else if public {
                tr::spaces_alias_hint()
            } else {
                tr::spaces_private_hint()
            })
            .px_1(),
        );
        let label = if chat {
            tr::space_create_chat()
        } else if matches!(
            item.action,
            NewSpace {
                parent: Some(_),
                ..
            }
        ) {
            tr::spaces_create_sub()
        } else {
            tr::spaces_create()
        };
        let valid = !self.busy;
        form = form.child(
            button("apply", label)
                .bg(rgb(BLUE))
                .text_color(rgb(0xffffff))
                .justify_center()
                .child(label)
                .test_support()
                .when(!valid, |d| d.opacity(0.55))
                .on_click(cx.listener(|v, _, w, cx| v.apply_choice(w, cx))),
        );
        line()
            .items_start()
            .justify_center()
            .px(px(24.))
            .child(form)
    }

    pub(crate) fn space_workspace(&self, w: &Window, cx: &Context<Self>) -> Div {
        let m = &self.manager;
        let (route, p) = m.pages.last().unwrap();
        let narrow = w.viewport_size().width < px(view::COMPACT_WIDTH);
        let root = matches!(route, Spaces) && m.pending.is_none();
        let mut layout = line()
            .size_full()
            .items_start()
            .text_size(px(15.))
            .text_color(tone(0x172438))
            .bg(tone(0xf1f5fa))
            .track_focus(&self.drawer_focus);
        if !narrow || root {
            layout = layout.child(self.space_sidebar(false, narrow, cx))
        }
        if narrow && root {
            return layout;
        }
        let card = p.space.as_ref().filter(|_| m.pending.is_none());
        let mut title = if root {
            tr::spaces()
        } else if card.is_some_and(|c| c.is_space) {
            tr::space()
        } else {
            &p.title
        };
        if let Some((r, _)) = &m.pending {
            title = match r.action {
                EditSpace { .. } => tr::spaces_edit(),
                Invite { .. } => tr::invite(),
                Leave { .. } => tr::spaces_leave(),
                Link { add: false, .. } => tr::remove_from_space(),
                _ => &r.label,
            };
        } else if matches!(route, Members { .. }) {
            title = tr::spaces_rights();
        } else if matches!(route, Member { .. }) {
            title = tr::member_profile();
        } else if matches!(route, NewChat { .. })
            && matches!(p.rows.first().map(|r| &r.action), Some(RetryLink { .. }))
        {
            title = tr::spaces_add_item();
        } else if matches!(route, Subspaces { .. }) {
            title = tr::spaces_pick();
        }
        let content = if let Some((item, Some(input))) = &m.pending
            && matches!(item.action, NewChat { .. } | NewSpace { .. })
        {
            title = if matches!(item.action, NewChat { .. }) {
                tr::new_chat_title()
            } else if matches!(
                item.action,
                NewSpace {
                    parent: Some(_),
                    ..
                }
            ) {
                tr::spaces_new_sub()
            } else {
                tr::spaces_new()
            };
            self.space_form(item, input, w, cx)
        } else if root {
            column()
                .items_center()
                .text_center()
                .gap_4()
                .p_6()
                .pt(px(
                    (f32::from(w.viewport_size().height) * 0.5 - 136.).max(20.)
                ))
                .child(badge(icon!("layers"), 66., BLUE))
                .child(
                    div()
                        .text_2xl()
                        .font_weight(FontWeight::BOLD)
                        .child(tr::spaces()),
                )
                .child(caption(tr::spaces_welcome()).max_w(px(360.)))
                .child(
                    action("welcome-search", tr::spaces_search(), icon!("search"), true)
                        .test_support()
                        .on_click(cx.listener(|v, _, w, cx| v.space_search(w, cx))),
                )
                .child(
                    button("welcome-create", tr::spaces_create())
                        .child(glyph(icon!("plus"), 18.))
                        .child(tr::spaces_create())
                        .on_click(cx.listener(|v, _, w, cx| v.space_create(w, cx))),
                )
        } else if let Some(c) = card {
            self.space_home(p, c, cx)
        } else {
            self.space_route(route, p, w, cx)
        };
        let mut bar = drawer::title_row(px(57.))
            .bg(tone(0xffffff))
            .border_b_1()
            .border_color(tone(LINE))
            .px(px(13.))
            .when(narrow && cfg!(target_os = "macos"), |d| d.pl(px(81.)))
            .gap(px(6.))
            .child(
                tool("space-back", tr::back(), icon!("arrow-left"))
                    .on_click(cx.listener(|v, _, w, cx| v.management_back(w, cx)))
                    .test_support(),
            )
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(17.))
                    .child(title.to_owned()),
            );
        if let Some(c) = card.filter(|c| !c.syncing) {
            if !c.link.is_empty() {
                bar = bar.child(
                    tool("space-share", tr::spaces_share(), icon!("share-2"))
                        .test_support()
                        .on_click(cx.listener(|v, _, w, cx| v.sheet(Sheet::Share, w, cx))),
                );
            }
            if c.membership == "join" {
                bar = bar.child(
                    tool("space-more", tr::manage(), icon!("ellipsis"))
                        .test_support()
                        .on_click(cx.listener(|v, _, w, cx| v.sheet(Sheet::Manage, w, cx))),
                );
            }
        }
        layout.child(
            column()
                .flex_1()
                .h_full()
                .when(!root, |d| d.child(bar))
                .when(
                    card.is_none_or(|c| !c.is_space)
                        && m.workspace.sheets.get(&m.pages.len()) != Some(&Sheet::Publish),
                    |d| d.children(self.retry_banner(cx)),
                )
                .when(self.manager.workspace.retry.is_none(), |d| {
                    d.children(self.error_banner())
                })
                .child(
                    div()
                        .id("space-detail")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&m.scroll)
                        .test_support()
                        .child(content),
                ),
        )
    }
}
