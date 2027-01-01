use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Sheet {
    Manage,
    Add,
    Links,
    Share,
    Publish,
    Sub,
    LastAdmin,
    Invites,
}

fn form() -> Div {
    column().gap(px(16.)).w_full().max_w(px(530.)).py(px(24.))
}
fn group() -> Div {
    column()
        .rounded(px(14.))
        .overflow_hidden()
        .bg(tone(0xffffff))
}
fn tile(id: impl Into<ElementId>, data: &'static [u8], label: &'static str) -> Stateful<Div> {
    button(id, label)
        .gap_3()
        .h(px(58.))
        .text_color(tone(0x172438))
        .child(badge(data, 42., BLUE))
        .child(div().flex_1().child(label))
        .child(glyph(icon!("chevron-right"), 17.).text_color(tone(GRAY)))
}

impl Messenger {
    pub(in crate::management) fn space_person(
        &self,
        id: &str,
        user: &str,
        name: &str,
        size: f32,
        cx: &Context<Self>,
    ) -> Div {
        #[cfg(feature = "desktop-tests")]
        if self.manager.workspace.sample.contains_key(user) {
            return self.space_picture(&self.manager, user, size, cx);
        }
        self.member_photo(id, user, name, size, cx)
    }
    pub(super) fn space_server(&self) -> String {
        self.space_user()
            .split_once(':')
            .map(|(_, s)| s.to_owned())
            .unwrap_or_default()
    }
    fn source_card(&self) -> Option<(&Management, &SpaceCard)> {
        self.manager
            .pages
            .iter()
            .rev()
            .find_map(|(_, p)| p.space.as_ref().map(|c| (p, c)))
    }

    pub(super) fn sheet(&mut self, kind: Sheet, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.privacy.locked {
            return;
        }
        let Some((p, c)) = self.source_card() else {
            return;
        };
        let mut rows = Vec::new();
        let title = match kind {
            Sheet::Manage => {
                let name = p.rows.iter().any(|r| matches!(r.action, Rename { .. }));
                let topic = p.rows.iter().any(|r| matches!(r.action, SpaceTopic { .. }));
                if name || topic {
                    let mut edit = choice(
                        tr::spaces_name_topic(),
                        EditSpace {
                            id: c.id.clone(),
                            name: p.title.clone(),
                            topic: c.topic.clone(),
                        },
                    );
                    edit.prompt = Some(tr::name().into());
                    rows.push(edit);
                }
                rows.extend(
                    p.rows
                        .iter()
                        .filter(|r| {
                            matches!(
                                r.action,
                                PublishSpace { .. }
                                    | Invite { .. }
                                    | Members { .. }
                                    | Report { .. }
                                    | Leave { .. }
                            )
                        })
                        .cloned(),
                );
                tr::manage()
            }
            Sheet::Add => {
                rows.extend(
                    p.rows
                        .iter()
                        .filter(|r| {
                            matches!(
                                r.action,
                                NewChat { .. } | Candidates { .. } | Subspaces { .. }
                            )
                        })
                        .cloned(),
                );
                tr::spaces_add()
            }
            Sheet::Links => {
                rows.extend(
                    p.rows
                        .iter()
                        .filter(|r| matches!(r.action, Link { add: false, .. }))
                        .cloned(),
                );
                tr::spaces_links()
            }
            Sheet::Share => tr::spaces_share(),
            Sheet::Publish => {
                rows.extend(
                    p.rows
                        .iter()
                        .filter(|r| matches!(r.action, PublishSpace { .. }))
                        .cloned(),
                );
                tr::publication()
            }
            Sheet::LastAdmin => {
                rows.push(choice(tr::spaces_rights(), Members { id: c.id.clone() }));
                tr::spaces_leave()
            }
            Sheet::Sub | Sheet::Invites => return,
        };
        self.push_sheet(kind, page(title, rows), w, cx);
    }
    pub(super) fn push_sheet(
        &mut self,
        kind: Sheet,
        p: Management,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.manager.workspace.retry = None;
        self.manager.selected_row.get_or_insert(usize::MAX);
        self.manager.push();
        self.manager.pages.push((Info, p));
        self.manager
            .workspace
            .sheets
            .insert(self.manager.pages.len(), kind);
        self.drawer_focus.focus(w, cx);
        self.error = None;
        cx.notify();
    }
    fn current_sheet(&self) -> Option<Sheet> {
        let m = &self.manager;
        if matches!(m.pages.last(), Some((Info, _))) {
            m.workspace.sheets.get(&m.pages.len()).copied()
        } else {
            None
        }
    }
    pub(in crate::management) fn prepare_space_action(
        &mut self,
        item: &mut Choice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.show_space_workspace() {
            return false;
        }
        match &item.action {
            PublishSpace { .. } if self.current_sheet() != Some(Sheet::Publish) => {
                self.sheet(Sheet::Publish, w, cx);
                return true;
            }
            Subspaces { id } if self.current_sheet() != Some(Sheet::Sub) => {
                let new = choice(
                    tr::spaces_create_sub(),
                    NewSpace {
                        parent: Some(id.clone()),
                        public: false,
                        topic: String::new(),
                        alias: String::new(),
                    },
                );
                self.push_sheet(
                    Sheet::Sub,
                    page(
                        tr::space_sub(),
                        vec![new, choice(tr::spaces_attach(), item.action.clone())],
                    ),
                    w,
                    cx,
                );
                return true;
            }
            SpaceJoin { .. } | PublishSpace { .. } => item.confirmation = None,
            _ => {}
        }
        false
    }

    fn sheet_button(
        &self,
        id: &'static str,
        icon: &'static [u8],
        label: &'static str,
        kind: Sheet,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        tile(id, icon, label)
            .on_click(cx.listener(move |v, _, w, cx| v.sheet(kind, w, cx)))
            .test_support()
    }

    fn share_page(&self, p: &Management, c: &SpaceCard, cx: &Context<Self>) -> Div {
        let link = c.link.clone();
        let copied = self.is_copied(&link);
        let preview = choice(
            tr::spaces_check_link(),
            PreviewSpace {
                address: c.id.clone(),
                via: c.via.clone(),
            },
        );
        column()
            .items_center()
            .gap_4()
            .child(self.space_picture(&self.manager, &c.id, 72., cx))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_xl()
                    .child(p.title.clone()),
            )
            .child(caption(if c.access == "invite" {
                tr::spaces_private_hint()
            } else {
                tr::spaces_share_hint()
            }))
            .child(group().w_full().p_3().child(link.clone()))
            .child(
                action(
                    "copy-space",
                    if copied {
                        tr::spaces_copied()
                    } else {
                        tr::copy_link()
                    },
                    icon!("copy"),
                    true,
                )
                .w_full()
                .test_support()
                .on_click(cx.listener(move |v, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                    v.mark_copied(link.clone(), cx)
                })),
            )
            .child(
                self.space_row(
                    action(
                        ("manage", 0usize),
                        tr::spaces_check_link(),
                        icon!("search"),
                        false,
                    )
                    .w_full(),
                    0,
                    &preview,
                    cx,
                ),
            )
    }

    fn publish_page(&self, p: &Management, c: &SpaceCard, cx: &Context<Self>) -> Div {
        let mut content = column().gap_3().child(caption(format!(
            "{} · {}",
            tr::spaces_directory(),
            self.space_server()
        )));
        let listed = c.listed == Some(true);
        let toggle = button(("manage", 0usize), tr::list_in_directory())
            .h(px(58.))
            .text_color(tone(0x172438))
            .aria_selected(listed)
            .child(div().flex_1().child(tr::list_in_directory()))
            .child(
                line()
                    .w(px(42.))
                    .h(px(25.))
                    .rounded_full()
                    .px(px(3.))
                    .bg(tone(if listed { BLUE } else { 0xb7c1ca }))
                    .when(listed, |d| d.justify_end())
                    .child(div().size(px(19.)).rounded_full().bg(rgb(0xffffff))),
            );
        if let Some(row) = p.rows.first().filter(|_| c.access == "public" || listed) {
            content = content.child(group().child(self.space_row(toggle, 0, row, cx)));
        } else {
            content = content.child(group().child(toggle.opacity(0.5)))
        }
        content = content.child(caption(if c.access == "public" {
            tr::spaces_publication_hint()
        } else {
            tr::spaces_private_hint()
        }));
        content = content.children(self.retry_banner(cx));
        if listed && let Some((parent, _)) = self.source_card() {
            let name = parent.title.clone();
            content = content.child(
                action("lookup", tr::spaces_lookup(), icon!("search"), false).on_click(
                    cx.listener(move |v, _, w, cx| v.begin_directory(name.clone(), w, cx)),
                ),
            );
        }
        content.child(
            button("publish-share", tr::spaces_share_link())
                .justify_center()
                .child(glyph(icon!("link"), 18.))
                .child(tr::spaces_share_link())
                .test_support()
                .on_click(cx.listener(|v, _, w, cx| v.sheet(Sheet::Share, w, cx))),
        )
    }

    pub(super) fn space_choices(&self, p: &Management, cx: &Context<Self>) -> Div {
        let mut rows = group();
        let mut count = 0;
        let sheet = self.current_sheet();
        let route = self.manager.pages.last().map(|(r, _)| r);
        let roster = matches!(route, Some(Members { .. }));
        let search = matches!(
            route,
            Some(SearchSpaces { .. } | Candidates { .. } | Subspaces { .. })
        );
        for (i, r) in p.rows.iter().enumerate() {
            let mut label = r.label.clone();
            let mut sub = String::new();
            let mut image = None;
            let mut icon = icon!("layers");
            let mut danger = false;
            match &r.action {
                Info if search => continue,
                Invite { .. } | Members { .. } if roster => continue,
                Info if matches!(route,Some(Member{user,..}) if user==&label) => continue,
                Info if matches!(route, Some(Member { .. })) && i == 1 => {
                    rows = rows.child(
                        line()
                            .h(px(65.))
                            .gap_3()
                            .px_3()
                            .child(badge(icon!("pencil"), 42., 0x348add))
                            .child(div().flex_1().child(label))
                            .child(glyph(icon!("check"), 18.)),
                    );
                    count += 1;
                    continue;
                }
                Moderate { operation, .. } => {
                    use element_native::Moderation::*;
                    icon = match operation {
                        Participant => icon!("user"),
                        Moderator => icon!("pencil"),
                        _ => icon!("shield"),
                    };
                    danger = matches!(operation, Kick | Ban);
                }
                SpaceFiltered if !p.rows.iter().any(|r| matches!(r.action, SpaceItem { .. })) => {
                    continue;
                }
                Info | SpaceFiltered => {
                    rows = rows.child(caption(label).p_3());
                    continue;
                }
                SpaceItem {
                    id,
                    title,
                    access,
                    membership,
                    member_count,
                    ..
                } => {
                    label = title.clone();
                    sub = if membership == "join" {
                        tr::spaces_joined()
                    } else {
                        mode(access)
                    }
                    .to_owned();
                    if *member_count > 0 {
                        sub = format!("{} · {sub}", members(*member_count));
                    }
                    image = Some(self.space_picture(&self.manager, id, 42., cx));
                }
                PreviewSpace { address, .. } => {
                    if sheet == Some(Sheet::Invites) {
                        sub = self
                            .manager
                            .workspace
                            .senders
                            .get(address)
                            .cloned()
                            .unwrap_or_default();
                    }
                    image = Some(self.space_picture(&self.manager, address, 42., cx));
                }
                Member { id, user } => {
                    if let Some(person) = &r.member {
                        label = person.name.clone();
                        sub = format!(
                            "{} · {}",
                            person.state.as_ref().unwrap_or(&person.role),
                            user
                        );
                        image = Some(self.space_person(id, user, &label, 42., cx));
                    }
                }
                Link { child, .. } => {
                    image = Some(self.space_picture(&self.manager, child, 42., cx));
                    if let Some(room) = self.rooms.iter().find(|c| &c.id == child) {
                        label = room.title.clone();
                        let rule = self.session.as_ref().and_then(|s| s.room_access(child));
                        #[cfg(feature = "desktop-tests")]
                        let rule = rule.or_else(|| {
                            self.manager
                                .workspace
                                .sample
                                .get(child)
                                .map(|(info, _)| info.access.clone())
                        });
                        if let Some(rule) = rule {
                            sub = if !room.space && rule == "public" {
                                tr::spaces_open()
                            } else {
                                mode(&rule)
                            }
                            .into();
                        }
                    }
                    if matches!(r.action, Link { add: false, .. })
                        && let Some((parent, _)) = self.source_card()
                        && let Some((name, rule)) =
                            parent.rows.iter().find_map(|row| match &row.action {
                                SpaceItem {
                                    id, title, access, ..
                                } if id == child => Some((title, access)),
                                _ => None,
                            })
                    {
                        label = name.clone();
                        sub = mode(rule).into();
                    }
                }
                RetryLink { .. } => {
                    sub = label;
                    label = tr::spaces_relink().into();
                }
                NewSpace { .. } if sheet != Some(Sheet::Sub) => continue,
                NewSpace { .. } => {
                    label = tr::spaces_create_sub().into();
                    icon = icon!("plus");
                }
                NewChat { .. } => {
                    sub = tr::spaces_opt_in().into();
                    icon = icon!("messages-square");
                }
                Candidates { .. } => {
                    sub = tr::space_keep_access().into();
                    icon = icon!("link");
                }
                Subspaces { .. } => {
                    sub = tr::spaces_add_hint().into();
                }
                PublishSpace { listed, .. } => {
                    label = tr::spaces_directory().into();
                    sub = format!(
                        "{} {}",
                        if *listed {
                            tr::spaces_unlisted()
                        } else {
                            tr::spaces_listed()
                        },
                        self.space_server()
                    );
                    icon = icon!("globe");
                }
                Invite { .. } => {
                    label = tr::invite().into();
                    icon = icon!("user-plus");
                }
                Members { .. } => {
                    label = tr::spaces_rights().into();
                    icon = icon!("users");
                }
                EditSpace { .. } => icon = icon!("pencil"),
                TransferSpace { .. } => icon = icon!("shield"),
                Leave { .. } => {
                    label = tr::spaces_leave().into();
                    icon = icon!("log-out");
                    danger = true;
                }
                RevokeInvite { .. } => {
                    label = tr::spaces_revoke().into();
                    danger = true;
                }
                _ => {}
            }
            let mut b = button(("manage", i), row_label(&label, &sub, None))
                .h(px(65.))
                .gap_3()
                .when(count > 0, |d| d.border_t_1().border_color(tone(LINE)))
                .text_color(tone(if danger { 0xc43749 } else { 0x172438 }));
            b = if let Some(photo) = image {
                b.child(photo)
            } else {
                b.child(badge(
                    icon,
                    42.,
                    if danger {
                        0xcf3744
                    } else if matches!(r.action, Subspaces { .. }) {
                        0x5466e8
                    } else {
                        BLUE
                    },
                ))
            };
            b = b.child(copy(label, sub, false)).child(
                glyph(
                    if danger || matches!(r.action, Link { add: false, .. }) {
                        icon!("x")
                    } else {
                        icon!("chevron-right")
                    },
                    17.,
                )
                .text_color(tone(GRAY)),
            );
            rows = rows.child(self.space_row(b, i, r, cx));
            count += 1;
        }
        rows
    }
}

impl Messenger {
    pub(super) fn invited_by(&self, id: &str) -> Option<String> {
        #[cfg(feature = "desktop-tests")]
        if self.manager.workspace.stage_two && id == "camp" {
            return Some(format!("{} Ирина Ланская", tr::spaces_invited_by()));
        }
        self.session
            .as_ref()?
            .space_inviter(id)
            .map(|s| format!("{} {s}", tr::spaces_invited_by()))
    }

    fn space_prompt(
        &self,
        r: &Choice,
        input: Option<&Entity<InputState>>,
        cx: &Context<Self>,
    ) -> Div {
        let m = &self.manager;
        let mut out = column().gap_4();
        if let (Invite { id }, Some(input)) = (&r.action, input) {
            out = out.child(self.invite_panel(id, input, cx));
            if self.source_card().is_some_and(|(_, c)| !c.link.is_empty()) {
                out = out.child(
                    line().child(
                        action(
                            "invite-share",
                            tr::spaces_share_link(),
                            icon!("link"),
                            false,
                        )
                        .on_click(cx.listener(|v, _, w, cx| {
                            v.management_back(w, cx);
                            v.sheet(Sheet::Share, w, cx)
                        })),
                    ),
                );
            }
            return out;
        }
        let field = |title: String, f: &Entity<InputState>, enabled: bool| {
            column().gap_2().child(caption(title.clone())).child(
                group().p_1().child(
                    Input::new(f)
                        .large()
                        .appearance(false)
                        .bordered(false)
                        .disabled(!enabled || self.busy)
                        .aria_label(title),
                ),
            )
        };
        if let Some(f) = input {
            if matches!(r.action, EditSpace { .. })
                && let Some((p, _)) = self.source_card()
            {
                out = out
                    .child(field(
                        tr::name().into(),
                        f,
                        p.rows.iter().any(|r| matches!(r.action, Rename { .. })),
                    ))
                    .child(field(
                        tr::description().into(),
                        &m.extra_fields[0].1,
                        p.rows.iter().any(|r| matches!(r.action, SpaceTopic { .. })),
                    ));
            } else {
                out = out.child(field(r.prompt.clone().unwrap_or_default(), f, true));
            }
        }
        if let Some(warning) = &r.confirmation
            && matches!(
                r.action,
                Leave { .. } | Link { add: false, .. } | TransferSpace { .. }
            )
        {
            let (icon, label) = match r.action {
                Leave { .. } => (icon!("log-out"), tr::spaces_leave()),
                TransferSpace { .. } => (icon!("shield"), tr::space_transfer()),
                _ => (icon!("link"), tr::remove_from_space()),
            };
            return group().p_4().child(
                line().items_start().gap_3().child(glyph(icon, 20.)).child(
                    column()
                        .flex_1()
                        .gap_2()
                        .items_start()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(r.label.clone()),
                        )
                        .child(caption(warning.clone()))
                        .child(
                            button("apply", label)
                                .text_color(tone(0xc43749))
                                .child(label)
                                .test_support()
                                .on_click(cx.listener(|v, _, w, cx| v.apply_choice(w, cx))),
                        )
                        .child(
                            button("cancel-space", tr::cancel())
                                .child(tr::cancel())
                                .test_support()
                                .on_click(cx.listener(|v, _, w, cx| v.management_back(w, cx))),
                        ),
                ),
            );
        }
        if let Some(warning) = &r.confirmation {
            out = out.child(
                group()
                    .gap_2()
                    .p_4()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(r.label.clone()),
                    )
                    .child(caption(warning.clone())),
            );
        }
        let label = match r.action {
            EditSpace { .. } => tr::save(),
            Leave { .. } => tr::spaces_leave(),
            Link { add: false, .. } => tr::remove_from_space(),
            TransferSpace { .. } => tr::space_transfer(),
            Members { .. } => tr::search(),
            _ => tr::confirm(),
        };
        out.child(
            button("apply", label)
                .bg(rgb(
                    if matches!(
                        r.action,
                        Leave { .. } | Link { add: false, .. } | RevokeInvite { .. }
                    ) {
                        0xcc3547
                    } else {
                        BLUE
                    },
                ))
                .justify_center()
                .text_color(rgb(0xffffff))
                .child(label)
                .test_support()
                .on_click(cx.listener(|v, _, w, cx| v.apply_choice(w, cx))),
        )
        .child(
            button("cancel-space", tr::cancel())
                .justify_center()
                .child(tr::cancel())
                .test_support()
                .on_click(cx.listener(|v, _, w, cx| v.management_back(w, cx))),
        )
    }

    fn admin_page(
        &self,
        p: &Management,
        parent: &Management,
        c: &SpaceCard,
        cx: &Context<Self>,
    ) -> Div {
        let mut body = column().gap_3().child(caption(parent.title.clone()));
        let mut menu = group();
        let row = |i: usize, r: &Choice, icon: &'static [u8], label: &'static str| {
            self.space_row(
                tile(("manage", i), icon, label)
                    .border_b_1()
                    .border_color(tone(LINE)),
                i,
                r,
                cx,
            )
        };
        if let Some((i, r)) = p
            .rows
            .iter()
            .enumerate()
            .find(|(_, r)| matches!(r.action, EditSpace { .. }))
        {
            menu = menu.child(row(i, r, icon!("pencil"), tr::spaces_name_topic()));
        }
        if c.can_publish {
            let sub = format!(
                "{} {}",
                if c.listed == Some(true) {
                    tr::spaces_listed()
                } else if c.listed == Some(false) {
                    tr::spaces_unlisted()
                } else {
                    tr::directory_unavailable()
                },
                self.space_server()
            );
            let key = p
                .rows
                .iter()
                .position(|r| matches!(r.action, PublishSpace { .. }))
                .unwrap_or(p.rows.len());
            menu = menu.child(
                button(
                    ("manage", key),
                    row_label(tr::spaces_directory(), &sub, None),
                )
                .h(px(65.))
                .gap_3()
                .text_color(tone(0x172438))
                .child(badge(icon!("globe"), 42., BLUE))
                .child(copy(tr::spaces_directory().into(), sub, false))
                .child(glyph(icon!("chevron-right"), 16.))
                .test_support()
                .on_click(cx.listener(|v, _, w, cx| v.sheet(Sheet::Publish, w, cx))),
            );
        }
        if c.can_edit {
            menu = menu
                .child(self.sheet_button(
                    "admin-add",
                    icon!("plus"),
                    tr::spaces_add_item(),
                    Sheet::Add,
                    cx,
                ))
                .child(self.sheet_button(
                    "admin-links",
                    icon!("layers"),
                    tr::spaces_links(),
                    Sheet::Links,
                    cx,
                ));
        }
        for (i, r) in p.rows.iter().enumerate() {
            match r.action {
                Invite { .. } => menu = menu.child(row(i, r, icon!("user-plus"), tr::invite())),
                Members { .. } => menu = menu.child(row(i, r, icon!("users"), tr::spaces_rights())),
                Report { .. } => menu = menu.child(row(i, r, icon!("shield"), tr::report_room())),
                _ => {}
            }
        }
        if !c.link.is_empty() {
            menu = menu.child(self.sheet_button(
                "admin-share",
                icon!("link"),
                tr::spaces_link(),
                Sheet::Share,
                cx,
            ));
        }
        body = body.child(menu);
        let leave = |id: ElementId| {
            button(id, tr::spaces_leave())
                .justify_center()
                .text_color(tone(0xc43749))
                .child(glyph(icon!("log-out"), 18.).text_color(tone(0xc43749)))
                .child(tr::spaces_leave())
        };
        if c.last_admin {
            body = body.child(caption(tr::space_last_admin())).child(
                leave("admin-leave".into())
                    .test_support()
                    .on_click(cx.listener(|v, _, w, cx| v.sheet(Sheet::LastAdmin, w, cx))),
            );
        } else if let Some((i, r)) = p
            .rows
            .iter()
            .enumerate()
            .find(|(_, r)| matches!(r.action, Leave { .. }))
        {
            body = body.child(self.space_row(leave(("manage", i).into()), i, r, cx));
        }
        body
    }

    pub(super) fn space_route(
        &self,
        route: &Manage,
        p: &Management,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let mut body = form();
        let sheet = self.current_sheet();
        if let Some((r, input)) = &self.manager.pending {
            body = body.child(self.space_prompt(r, input.as_ref(), cx));
        } else if matches!(route, SearchSpaces { .. }) {
            body = body.child(self.render_directory(p, w, cx));
        } else if let (Some(Sheet::Manage), Some((parent, c))) = (sheet, self.source_card()) {
            body = body.child(self.admin_page(p, parent, c, cx));
        } else if matches!(route, NewChat { .. } | NewSpace { .. } | RetryLink { .. })
            && let [r] = p.rows.as_slice()
            && matches!(r.action, RetryLink { .. } | Link { add: true, .. })
        {
            body = body.child(
                group()
                    .items_start()
                    .gap_3()
                    .p_4()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(
                        if matches!(route, NewChat { .. }) {
                            tr::spaces_chat_not_linked().to_string()
                        } else {
                            p.title.clone()
                        },
                    ))
                    .child(caption(if matches!(route, NewChat { .. }) {
                        format!("{} · {}", p.title, tr::space_link_failed())
                    } else {
                        r.label.clone()
                    }))
                    .map(|d| {
                        let wait = self
                            .manager
                            .wait_until
                            .as_ref()
                            .filter(|(op, _)| op == &r.action)
                            .map_or(0, |(_, at)| {
                                at.saturating_duration_since(std::time::Instant::now())
                                    .as_millis()
                                    .div_ceil(1000) as u64
                            });
                        if wait > 0 {
                            d.child(caption(
                                ChatError::SpaceRateLimited { seconds: wait }.to_string(),
                            ))
                        } else {
                            d.child(self.space_row(
                                action(
                                    ("manage", 0usize),
                                    tr::spaces_relink(),
                                    icon!("link"),
                                    true,
                                ),
                                0,
                                r,
                                cx,
                            ))
                        }
                    }),
            );
        } else if let (Some(Sheet::Share), Some((parent, c))) = (sheet, self.source_card()) {
            body = body.child(self.share_page(parent, c, cx));
        } else if let (Some(Sheet::Publish), Some((_, c))) = (sheet, self.source_card()) {
            body = body.child(self.publish_page(p, c, cx));
        } else {
            if let Some((parent, _)) = self.source_card() {
                match sheet {
                    Some(Sheet::Add) => body = body.child(caption(parent.title.clone())),
                    Some(Sheet::Links) if p.rows.is_empty() => {
                        body = body.child(caption(tr::nothing_here_yet()))
                    }
                    Some(Sheet::LastAdmin) => {
                        return line().justify_center().items_start().px_4().child(
                            body.child(
                                group().p_4().child(
                                    line()
                                        .gap_3()
                                        .items_start()
                                        .child(glyph(icon!("shield"), 20.))
                                        .child(
                                            column()
                                                .flex_1()
                                                .gap_2()
                                                .items_start()
                                                .child(
                                                    div()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child(tr::administrator()),
                                                )
                                                .child(caption(tr::space_last_admin()))
                                                .child(
                                                    self.space_row(
                                                        button(
                                                            ("manage", 0usize),
                                                            tr::spaces_rights(),
                                                        )
                                                        .child(tr::spaces_rights()),
                                                        0,
                                                        &p.rows[0],
                                                        cx,
                                                    ),
                                                ),
                                        ),
                                ),
                            ),
                        );
                    }
                    _ => {}
                }
            }
            if sheet == Some(Sheet::Invites) {
                body = body.child(caption(if p.rows.is_empty() {
                    tr::spaces_no_invites()
                } else {
                    tr::spaces_for_you()
                }));
            }
            if matches!(route, Candidates { .. } | Subspaces { .. }) {
                let sub = matches!(route, Subspaces { .. });
                body = body
                    .child(caption(if sub {
                        tr::spaces_add_hint()
                    } else {
                        tr::space_keep_access()
                    }))
                    .child(
                        caption(if sub {
                            tr::spaces_subs()
                        } else {
                            tr::spaces_chats()
                        })
                        .font_weight(FontWeight::SEMIBOLD),
                    );
            }
            if matches!(route, Candidates { .. } | Subspaces { .. })
                && !p
                    .rows
                    .iter()
                    .any(|r| matches!(r.action, Link { .. } | RetryLink { .. }))
            {
                body = body.child(caption(tr::spaces_no_choices()));
            }
            if matches!(route, Members { .. }) {
                let mut controls = line().flex_wrap().gap_2();
                for (i, r) in p.rows.iter().enumerate() {
                    let (label, icon) = match r.action {
                        Invite { .. } => (tr::invite(), icon!("user-plus")),
                        Members { .. } => (tr::find_a_member(), icon!("search")),
                        _ => continue,
                    };
                    controls = controls.child(self.space_row(
                        action(("manage", i), label, icon, false),
                        i,
                        r,
                        cx,
                    ));
                }
                body = body
                    .child(controls)
                    .child(caption(tr::members_title()).font_weight(FontWeight::SEMIBOLD));
            }
            if let Member { id, user } = route {
                body = body
                    .child(
                        column()
                            .items_center()
                            .gap_2()
                            .child(self.space_person(id, user, &p.title, 66., cx))
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .child(p.title.clone()),
                            )
                            .when_some(p.rows.get(1).filter(|r| r.action == Info), |d, r| {
                                d.child(caption(r.label.clone()))
                            }),
                    )
                    .child(caption(tr::permissions()));
            }
            body = body.child(self.space_choices(p, cx));
            if matches!(route, Members { .. }) {
                body = body.child(caption(format!(
                    "{} · {} · {} · {}",
                    tr::matrix_rights(),
                    tr::member(),
                    tr::moderator_50(),
                    tr::administrator_100()
                )));
            }
            if sheet == Some(Sheet::Links) {
                body = body.child(
                    line().child(
                        action("links-add", tr::spaces_add(), icon!("plus"), false)
                            .on_click(cx.listener(|v, _, w, cx| v.sheet(Sheet::Add, w, cx))),
                    ),
                );
            }
            if matches!(route, Subspaces { .. })
                && let Some((i, r)) = p
                    .rows
                    .iter()
                    .enumerate()
                    .find(|(_, r)| matches!(r.action, NewSpace { public: false, .. }))
            {
                body = body.child(line().child(self.space_row(
                    action(
                        "candidate-space",
                        tr::spaces_new_sub(),
                        icon!("plus"),
                        false,
                    ),
                    i,
                    r,
                    cx,
                )));
            }
            if matches!(route, Candidates { .. })
                && let Some((p, _)) = self.source_card()
                && let Some(row) = p.rows.iter().find(|r| matches!(r.action, NewChat { .. }))
            {
                body = body.child(line().child(self.space_row(
                    action(
                        "candidate-new",
                        tr::space_create_chat(),
                        icon!("plus"),
                        false,
                    ),
                    p.rows.len(),
                    row,
                    cx,
                )));
            }
        }
        line().justify_center().items_start().px_4().child(body)
    }
    pub(super) fn preview_actions(&self, p: &Management, c: &SpaceCard, cx: &Context<Self>) -> Div {
        let mut block = column().gap_3();
        if c.syncing {
            if let Some((i, r)) = p
                .rows
                .iter()
                .enumerate()
                .find(|(_, r)| matches!(r.action, Manage::SpaceCard { .. }))
            {
                return block.bg(tone(0xf1f5fa)).rounded(px(14.)).p_4().child(
                    line()
                        .items_start()
                        .gap_3()
                        .child(glyph(icon!("clock"), 20.))
                        .child(
                            column()
                                .flex_1()
                                .items_start()
                                .gap_2()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(tr::space_sync()),
                                )
                                .child(caption(tr::wait_for_chat_sync_to_finish()))
                                .child(
                                    self.space_row(
                                        button(("manage", i), tr::refresh())
                                            .child(glyph(icon!("refresh-cw"), 16.))
                                            .child(tr::refresh()),
                                        i,
                                        r,
                                        cx,
                                    ),
                                ),
                        ),
                );
            }
            return block.child(self.space_choices(p, cx));
        }
        let invite = c.membership == "invite";
        let knock = c.membership == "knock";
        if let Some(name) = &c.inviter {
            block = block.child(
                line()
                    .gap_3()
                    .bg(tone(0xf1f5fa))
                    .p_4()
                    .rounded(px(12.))
                    .child(glyph(icon!("mail"), 20.))
                    .child(copy(
                        format!("{} {name}", tr::spaces_invited_by()),
                        self.space_server(),
                        false,
                    )),
            )
        }
        if knock {
            block = block.child(
                line()
                    .gap_3()
                    .bg(tone(0xf1f5fa))
                    .p_4()
                    .rounded(px(12.))
                    .child(glyph(icon!("clock"), 20.))
                    .child(copy(
                        tr::spaces_requested().into(),
                        tr::spaces_waiting().into(),
                        false,
                    )),
            );
        }
        let mut actions = line().w_full().flex_wrap().gap_2();
        let mut enter = false;
        for (i, r) in p.rows.iter().enumerate() {
            if let SpaceJoin { knock: request, .. } = r.action {
                let label = if invite {
                    tr::accept()
                } else if request {
                    tr::space_knock()
                } else if c.is_space {
                    tr::space_enter()
                } else {
                    tr::spaces_join_chat()
                };
                actions = actions.child(
                    self.space_row(
                        button(("manage", i), label)
                            .bg(rgb(BLUE))
                            .text_color(rgb(0xffffff))
                            .justify_center()
                            .when(!c.is_space, |d| d.w_full())
                            .child(label),
                        i,
                        r,
                        cx,
                    ),
                );
                enter = true;
            }
        }
        if invite || knock {
            let label = if invite {
                tr::decline()
            } else {
                tr::spaces_cancel_request()
            };
            let r = choice(
                label,
                DismissSpace {
                    id: c.id.clone(),
                    knock,
                },
            );
            actions = actions.child(
                self.space_row(
                    button("space-decline", label)
                        .text_color(tone(0xc43749))
                        .child(label),
                    p.rows.len(),
                    &r,
                    cx,
                ),
            );
        } else if !enter {
            block = block
                .child(tr::spaces_need_invite())
                .child(caption(tr::spaces_private_hint()));
        }
        block = block.child(actions);
        block
    }

    pub(super) fn retry_banner(&self, cx: &Context<Self>) -> Option<Div> {
        let route = self.manager.workspace.retry.clone()?;
        let wait = self.manager.wait_until.as_ref().map_or(0, |(_, t)| {
            t.saturating_duration_since(std::time::Instant::now())
                .as_millis()
                .div_ceil(1000) as u64
        });
        let publication = matches!(self.error, Some(ChatError::SpaceDirectoryDenied));
        let (title, hint, icon) = if wait > 0 {
            (
                tr::spaces_limited(),
                tr::spaces_wait_hint().to_owned(),
                icon!("clock"),
            )
        } else if matches!(self.error, Some(ChatError::SpaceRateLimited { .. })) {
            (tr::spaces_limited(), String::new(), icon!("clock"))
        } else if publication {
            (
                tr::spaces_rejected(),
                tr::space_directory_denied().to_owned(),
                icon!("shield"),
            )
        } else if matches!(self.error, Some(ChatError::Network)) {
            let hint = if matches!(route, Manage::SpaceCard { .. } | Children { .. }) {
                tr::spaces_load_failed().to_owned()
            } else {
                ChatError::Network.to_string()
            };
            (tr::spaces_offline(), hint, icon!("wifi-off"))
        } else {
            (
                tr::retry_loading(),
                self.error
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_default(),
                icon!("wifi-off"),
            )
        };
        let label = if wait > 0 {
            ChatError::SpaceRateLimited { seconds: wait }.to_string()
        } else if publication {
            tr::spaces_retry_publish().to_owned()
        } else {
            tr::retry().to_string()
        };
        Some(
            line()
                .p_4()
                .gap_3()
                .items_start()
                .rounded(px(14.))
                .bg(tone(
                    if matches!(route, Manage::SpaceCard { .. } | Children { .. }) {
                        0xf1f5fa
                    } else {
                        0xffffff
                    },
                ))
                .child(glyph(icon, 20.))
                .child(
                    column()
                        .flex_1()
                        .gap_1()
                        .items_start()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .when(!hint.is_empty(), |d| d.child(caption(hint)))
                        .child(
                            button("space-retry", label.clone())
                                .child(label)
                                .when(wait > 0, |d| d.opacity(0.65))
                                .test_support()
                                .when(wait == 0, |d| {
                                    d.on_click(cx.listener(move |v, _, w, cx| {
                                        if matches!(route, SearchSpaces { next: None, .. })
                                            && v.manager.workspace.directory.is_some()
                                        {
                                            v.update_directory(w, cx)
                                        } else if v.manager.pending.is_some() {
                                            v.apply_choice(w, cx)
                                        } else {
                                            v.manage(route.clone(), String::new(), w, cx)
                                        }
                                    }))
                                }),
                        ),
                ),
        )
    }
}
