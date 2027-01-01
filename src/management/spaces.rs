use super::*;

pub(super) fn read_after_uncertain(action: &Manage) -> Manage {
    match action {
        Manage::SpaceJoin { id, via, .. } => Manage::PreviewSpace {
            address: id.clone(),
            via: via.clone(),
        },
        Manage::NewSpace {
            parent: Some(id), ..
        }
        | Manage::NewChat { parent: id, .. }
        | Manage::RetryLink { id, .. }
        | Manage::Link { id, .. }
        | Manage::EditSpace { id, .. }
        | Manage::SpaceTopic { id }
        | Manage::TransferSpace { id, .. }
        | Manage::PublishSpace { id, .. } => Manage::SpaceCard { id: id.clone() },
        _ => Manage::Spaces,
    }
}

impl Manager {
    pub(super) fn in_spaces(&self) -> bool {
        self.pages.iter().any(|(action, page)| {
            page.space.is_some()
                || matches!(
                    action,
                    Manage::Spaces | Manage::SearchSpaces { .. } | Manage::PreviewSpace { .. }
                )
        })
    }

    pub(super) fn space_choice(
        &mut self,
        item: &mut Choice,
        w: &mut Window,
        cx: &mut Context<Messenger>,
    ) {
        use Manage::*;
        self.extra_fields.clear();
        let mut extra = |label: &'static str, value: &str| {
            let field = cx.new(|cx| InputState::new(w, cx).placeholder(label));
            field.update(cx, |f, cx| f.set_value(value.to_owned(), w, cx));
            self.extra_fields.push((label, field));
        };
        item.prompt = match &item.action {
            EditSpace { topic, .. } => {
                extra(tr::description(), topic);
                Some(tr::name().into())
            }
            NewSpace {
                public,
                topic,
                alias,
                ..
            } => {
                extra(tr::spaces_about(), topic);
                extra("club", alias);
                if *public {
                    item.confirmation = Some(tr::create_a_space_anyone_can_join().into());
                }
                Some(tr::spaces_example().into())
            }
            NewChat { access, .. } => {
                self.workspace.restricted = access == "restricted";
                Some(tr::spaces_chat_example().into())
            }
            SearchSpaces {
                server, next: None, ..
            } => {
                extra(tr::matrix_server(), server);
                Some(tr::name_or_topic().into())
            }
            PreviewSpace { address, .. } if address.is_empty() => Some(tr::link_address().into()),
            _ => return,
        };
    }

    pub(super) fn space_input(&self, mut action: Manage, text: &str, cx: &App) -> Manage {
        let extra = |index: usize| {
            self.extra_fields
                .get(index)
                .map(|(_, input)| input.read(cx).value().trim().to_string())
                .unwrap_or_default()
        };
        match &mut action {
            Manage::EditSpace { name, topic, .. } => {
                *name = text.trim().to_owned();
                *topic = extra(0);
            }
            Manage::NewSpace {
                topic,
                alias,
                public,
                ..
            } => {
                *topic = extra(0);
                *alias = if *public { extra(1) } else { String::new() };
            }
            Manage::SearchSpaces { next: None, .. } => {
                return super::workspace::directory::lookup(extra(0), text.trim().to_string());
            }
            Manage::PreviewSpace { address, .. } => *address = text.trim().to_string(),
            _ => {}
        }
        action
    }

    pub(super) fn merge_page(&mut self, action: &Manage, next: &Management) -> bool {
        use Manage::*;
        if !matches!(
            action,
            Children { next: Some(_), .. } | SearchSpaces { next: Some(_), .. }
        ) {
            return false;
        }
        let Some((_, page)) = self.pages.last_mut() else {
            return false;
        };
        let Some(index) = page.rows.iter().position(|row| &row.action == action) else {
            return false;
        };
        page.rows.remove(index);
        let mut ids = std::collections::BTreeSet::new();
        page.rows.splice(index..index, next.rows.iter().cloned());
        page.rows.retain(|row| match &row.action {
            SpaceItem { id, .. } => ids.insert((id.clone(), false)),
            Link {
                child, add: false, ..
            } => ids.insert((child.clone(), true)),
            _ => true,
        });
        self.selected_row = None;
        true
    }
}

impl Messenger {
    pub(super) fn space_fields(&self, action: &Manage, cx: &Context<Self>) -> Div {
        let mut form = div().flex().flex_col().gap_2();
        for (label, input) in &self.manager.extra_fields {
            form = form
                .child(div().text_xs().text_color(tone(0x536980)).child(*label))
                .child(Input::new(input).disabled(self.busy).aria_label(*label));
        }
        if let Manage::NewChat { access, .. } = action {
            form = form.child(div().text_sm().child(tr::access()));
            for rule in ["invite", "restricted", "public"] {
                let label = element_native::rule_label(rule);
                form = form.child(
                    Button::new(rule)
                        .label(if access == rule {
                            format!("✓ {label}")
                        } else {
                            label.into()
                        })
                        .disabled(self.busy)
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some((
                                Choice {
                                    action: Manage::NewChat { access, .. },
                                    ..
                                },
                                _,
                            )) = &mut v.manager.pending
                            {
                                *access = rule.into();
                                cx.notify();
                            }
                        })),
                );
            }
        }
        if matches!(action, Manage::NewSpace { public: true, .. }) {
            form = form.child(
                div()
                    .text_xs()
                    .text_color(tone(0x536980))
                    .child(tr::space_address_hint()),
            );
        }
        form
    }

    pub(super) fn space_summary(
        &self,
        card: &element_native::SpaceCard,
        cx: &Context<Self>,
    ) -> Div {
        let link = card.link.clone();
        let mut summary = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_lg()
            .bg(tone(0xeff4f9))
            .text_sm();
        if card.syncing {
            return summary.child(card.id.clone());
        }
        let subtitle = format!(
            "{} · {}",
            tr::who_can_join(),
            element_native::rule_label(&card.access)
        );
        summary = summary
            .child(div().font_weight(FontWeight::MEDIUM).child(subtitle))
            .when(!card.topic.is_empty(), |d| d.child(card.topic.clone()))
            .child(
                div()
                    .text_xs()
                    .text_color(tone(0x536980))
                    .child(card.address.clone()),
            )
            .when_some(card.listed, |d, listed| {
                d.child(format!(
                    "{} · {} · {}",
                    tr::publication(),
                    card.via.first().cloned().unwrap_or_default(),
                    if listed { tr::on() } else { tr::off_status() }
                ))
            });
        if !link.is_empty() {
            summary = summary.child(
                Button::new("copy-space-link")
                    .compact()
                    .label(if self.is_copied(&link) {
                        format!("✓ {}", tr::copy_link())
                    } else {
                        tr::copy_link().to_string()
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                        v.mark_copied(link.clone(), cx);
                    })),
            );
        }
        let action = if card.membership == "join" {
            Manage::SpaceCard {
                id: card.id.clone(),
            }
        } else {
            Manage::PreviewSpace {
                address: card.id.clone(),
                via: card.via.clone(),
            }
        };
        summary.child(
            Button::new("refresh-space")
                .compact()
                .label(tr::refresh())
                .disabled(self.busy)
                .on_click(
                    cx.listener(move |v, _, w, cx| v.manage(action.clone(), String::new(), w, cx)),
                ),
        )
    }

    pub(crate) fn return_to_space(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.privacy.locked {
            return;
        }
        if let Some(manager) = self.space_return.take() {
            self.manager = manager;
            self.manager.chats_only = false;
            self.panel = Panel::Manage;
            if let Some((_, Some(field))) = &self.manager.pending {
                field.read(cx).focus_handle(cx).focus(w, cx);
            } else if let Some((_, focus)) = &self.manager.restored_row {
                focus.focus(w, cx);
            } else {
                self.drawer_focus.focus(w, cx);
            }
            self.error = None;
            if let Some(id) = self.manager.refresh_parent.take() {
                self.manage(Manage::SpaceCard { id }, String::new(), w, cx);
            }
            cx.notify();
        }
    }
}

impl Messenger {
    pub(crate) fn sync_space_page(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel != Panel::Manage
            || self.privacy.locked
            || self.busy
            || self.error.is_some()
            || self.manager.pending.is_some()
        {
            return;
        }
        let Some((route, page)) = self.manager.pages.last() else {
            return;
        };
        if let Some(card) = &page.space
            && card.syncing
            && self.rooms.iter().any(|c| c.id == card.id && !c.invited)
        {
            self.manage(
                Manage::SpaceCard {
                    id: card.id.clone(),
                },
                String::new(),
                w,
                cx,
            );
        } else if matches!(
            route,
            Manage::NewChat { .. }
                | Manage::SpaceJoin { .. }
                | Manage::SpaceItem { .. }
                | Manage::SpaceCard { .. }
        ) && let [
            Choice {
                action: Manage::Open { id },
                ..
            },
        ] = page.rows.as_slice()
            && self
                .rooms
                .iter()
                .any(|c| &c.id == id && !c.invited && !c.space)
        {
            let id = id.clone();
            if let Manage::NewChat { parent, .. } = route {
                self.manager.refresh_parent = Some(parent.clone());
            }
            self.management_back(w, cx);
            self.open_managed_chat(&id, w, cx);
        }
    }

    pub(super) fn commit_space_page(
        &mut self,
        action: &Manage,
        page: &mut Management,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use Manage::*;
        self.manager.extra_fields.clear();
        if let [
            Choice {
                action: retry @ RetryLink { retry_at, .. },
                ..
            },
        ] = page.rows.as_slice()
        {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if *retry_at > now {
                self.space_cooldown(retry, *retry_at - now, cx);
            }
        }
        if let [replacement] = page.rows.as_slice()
            && let Link {
                id,
                child,
                add: true,
            }
            | RetryLink { id, child, .. } = &replacement.action
            && let Some((_, current)) = self.manager.pages.last_mut()
            && let Some(row) = current.rows.iter_mut().find(|row| &row.action == action)
            && matches!(action, Link { id: parent, child: target, add:true } | RetryLink { id: parent, child: target, .. } if id == parent && child == target)
        {
            if row.confirmation.is_some() {
                row.action = replacement.action.clone();
            } else {
                *row = replacement.clone();
            }
            if self.manager.pending.is_some() {
                self.management_back(w, cx);
            }
            self.manager.selected_row = None;
            cx.notify();
            return true;
        }
        if let SearchSpaces {
            next: None, query, ..
        } = action
        {
            page.rows.insert(
                0,
                Choice {
                    action: action.clone(),
                    label: if query.is_empty() {
                        tr::search().into()
                    } else {
                        format!("{} · {query}", tr::search())
                    },
                    confirmation: None,
                    prompt: None,
                    member: None,
                },
            );
        }
        if let SearchSpaces { next: None, .. } = action
            && let Some((old @ SearchSpaces { .. }, current)) = self.manager.pages.last_mut()
        {
            *old = action.clone();
            *current = page.clone();
            self.manager.pending = None;
            self.manager.history.pop();
            self.manager.scroll = Default::default();
            self.drawer_focus.focus(w, cx);
            cx.notify();
            return true;
        }
        if self.manager.in_spaces() {
            match action {
                DismissSpace { id, knock } => {
                    self.management_back(w, cx);
                    if !knock && let Some((Info, p)) = self.manager.pages.last_mut() {
                        p.rows.retain(
                            |r| !matches!(&r.action,PreviewSpace{address,..} if address==id),
                        );
                    }
                    self.refresh(w, cx);
                    return true;
                }
                SpaceJoin {
                    id, knock: true, ..
                } if page.space.is_none() => {
                    if let Some((_, parent)) = self.manager.pages.last_mut()
                        && let Some(c) = &mut parent.space
                        && &c.id == id
                    {
                        c.membership = "knock".into();
                        parent
                            .rows
                            .retain(|r| !matches!(r.action, SpaceJoin { .. }));
                        self.manager.selected_row = None;
                        cx.notify();
                        return true;
                    }
                }
                Leave { id } => {
                    self.manager.workspace.reload_on_back.remove(id);
                    while !self.busy
                        && self.manager.in_spaces()
                        && self
                            .manager
                            .pages
                            .iter()
                            .any(|(_, p)| p.space.as_ref().is_some_and(|c| &c.id == id))
                    {
                        self.management_back(w, cx);
                    }
                    self.space_return = None;
                    self.refresh(w, cx);
                    return true;
                }
                Moderate { id, .. } | RevokeInvite { id, .. } => {
                    if self.manager.pending.is_some() {
                        self.management_back(w, cx);
                    }
                    if matches!(self.manager.pages.last(), Some((Member { .. }, _))) {
                        self.management_back(w, cx);
                    }
                    if matches!(self.manager.pages.last(), Some((Members { .. }, _))) {
                        self.management_back(w, cx);
                    }
                    self.manager.selected_row = Some(usize::MAX);
                    self.manage(Members { id: id.clone() }, String::new(), w, cx);
                    return true;
                }
                Report { .. } | ReportUser { .. } | Block { .. } if page.rows.is_empty() => {
                    if self.manager.pending.is_some() {
                        self.management_back(w, cx);
                    }
                    cx.notify();
                    return true;
                }
                _ => {}
            }
            if let NewSpace {
                parent: Some(id), ..
            }
            | NewChat { parent: id, .. } = action
                && (page.space.is_some()
                    || matches!(
                        page.rows.as_slice(),
                        [Choice {
                            action: Open { .. },
                            ..
                        }]
                    ))
            {
                self.unwind_to_parent(id, w, cx);
                self.manager.selected_row = Some(usize::MAX);
                if matches!(action, NewSpace { .. }) {
                    self.manager.workspace.reload_on_back.insert(id.clone());
                }
            }
        }
        if let [
            Choice {
                action: Open { id },
                ..
            },
        ] = page.rows.as_slice()
        {
            if self
                .rooms
                .iter()
                .any(|chat| chat.id == *id && !chat.invited && !chat.space)
            {
                if self.manager.pending.is_some() {
                    self.management_back(w, cx);
                }
                if self
                    .manager
                    .pages
                    .last()
                    .and_then(|(_, p)| p.space.as_ref())
                    .is_some_and(|s| s.id == *id && (!s.is_space || s.syncing))
                {
                    self.management_back(w, cx);
                }
                if let NewChat { parent, .. } = action {
                    self.manager.refresh_parent = Some(parent.clone());
                }
                self.open_managed_chat(id, w, cx);
                return true;
            }
            self.refresh(w, cx);
        }
        if let Some(card) = &page.space {
            if card.syncing && !matches!(action, SpaceCard { .. }) {
                self.refresh(w, cx);
            }
            if let Some(index) = self
                .manager
                .pages
                .iter()
                .position(|(_, p)| p.space.as_ref().is_some_and(|s| s.id == card.id))
            {
                if self.manager.pending.take().is_some()
                    && let Some((scroll, i)) = self.manager.history.pop()
                {
                    self.manager.scroll = scroll;
                    self.manager.restored_row = Some((i, cx.focus_handle()));
                }
                self.manager.selected_row = None;
                while self.manager.pages.len() > index + 1 {
                    self.manager.pages.pop();
                    if let Some((scroll, _)) = self.manager.history.pop() {
                        self.manager.scroll = scroll;
                    }
                }
                self.manager.pages[index] = (
                    SpaceCard {
                        id: card.id.clone(),
                    },
                    page.clone(),
                );
                if let Some((i, focus)) = &self.manager.restored_row
                    && *i < page.rows.len()
                {
                    focus.focus(w, cx);
                } else {
                    self.drawer_focus.focus(w, cx);
                }
                self.trim_sheets();
                if let Link {
                    child, add: true, ..
                }
                | RetryLink { child, .. } = action
                {
                    self.manager.selected_row = page
                        .rows
                        .iter()
                        .position(|r| matches!(&r.action,SpaceItem{id,..} if id==child))
                        .or(Some(usize::MAX));
                    self.manage(
                        PreviewSpace {
                            address: child.clone(),
                            via: vec![],
                        },
                        String::new(),
                        w,
                        cx,
                    );
                } else if matches!(action, PublishSpace { .. }) && !card.syncing {
                    self.reopen_publication(w, cx);
                }
                cx.notify();
                return true;
            }
        }
        false
    }

    fn unwind_to_parent(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self
            .manager
            .pages
            .iter()
            .rposition(|(_, p)| p.space.as_ref().is_some_and(|c| c.id == id))
        {
            if self.manager.pending.is_some() {
                self.management_back(w, cx);
            }
            while !self.busy && self.manager.pages.len() > index + 1 {
                self.management_back(w, cx);
            }
        }
    }
}

pub(super) fn section(action: &Manage) -> (u8, &'static str) {
    match action {
        Manage::Info | Manage::SpaceJoin { .. } => (0, tr::space()),
        Manage::SpaceItem {
            is_space: false, ..
        } => (1, tr::chats()),
        Manage::SpaceItem { is_space: true, .. } | Manage::Children { .. } => (2, tr::spaces()),
        Manage::NewChat { .. }
        | Manage::Candidates { .. }
        | Manage::Subspaces { .. }
        | Manage::Invite { .. } => (3, tr::add()),
        Manage::Link { add: false, .. } => (5, tr::remove_from_space()),
        _ => (4, tr::manage()),
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{ChatError, Choice, Manage, Management, Manager, Messenger, Panel};
    use gpui_kit::{TestAppContext, test::TestWindowExt};

    fn row(action: Manage) -> Choice {
        Choice {
            member: None,
            label: "Example".into(),
            action,
            prompt: None,
            confirmation: None,
        }
    }
    fn page(actions: Vec<Manage>) -> Management {
        Management {
            title: "Club".into(),
            space: None,
            rows: actions.into_iter().map(row).collect(),
        }
    }

    #[test]
    fn delayed_result_exposes_only_a_read_and_partial_link_keeps_ids() {
        use Manage::*;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        let id = "!club:test".to_owned();
        let via = vec!["test".to_owned()];
        let card = SpaceCard { id: id.clone() };
        let link = Link {
            id: id.clone(),
            child: "!lobby:test".into(),
            add: true,
        };
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.manager.pages.push((Spaces, page(vec![Info])));
                for (write, read) in [
                    (
                        SpaceJoin {
                            id: id.clone(),
                            via: via.clone(),
                            knock: true,
                        },
                        PreviewSpace {
                            address: id.clone(),
                            via,
                        },
                    ),
                    (
                        PublishSpace {
                            id: id.clone(),
                            listed: true,
                        },
                        card.clone(),
                    ),
                    (
                        NewChat {
                            parent: id.clone(),
                            access: "public".into(),
                        },
                        card.clone(),
                    ),
                    (
                        NewSpace {
                            parent: None,
                            public: false,
                            topic: String::new(),
                            alias: String::new(),
                        },
                        Spaces,
                    ),
                    (
                        NewSpace {
                            parent: Some(id.clone()),
                            public: false,
                            topic: String::new(),
                            alias: String::new(),
                        },
                        card.clone(),
                    ),
                    (
                        EditSpace {
                            id: id.clone(),
                            name: "New title".into(),
                            topic: String::new(),
                        },
                        card.clone(),
                    ),
                    (link.clone(), card.clone()),
                    (SpaceTopic { id: id.clone() }, card.clone()),
                    (
                        TransferSpace {
                            id: id.clone(),
                            user: "@other:test".into(),
                        },
                        card.clone(),
                    ),
                ] {
                    v.manager.pending = Some((row(write.clone()), None));
                    v.management_failed(&write, ChatError::SpaceUncertain, w, cx);
                    assert!(v.manager.pending.is_none());
                    let recovery = &v.manager.pages.last().unwrap().1;
                    let actions = recovery
                        .rows
                        .iter()
                        .map(|r| r.action.clone())
                        .filter(|a| *a != Info)
                        .collect::<Vec<_>>();
                    assert_eq!(actions, [read]);
                    v.management_back(w, cx);
                    assert_eq!(v.manager.pages.len(), 1);
                }
                let mut retry = row(link.clone());
                v.manager.space_choice(&mut retry, w, cx);
                assert!(retry.prompt.is_none());
                assert_eq!(v.manager.space_input(retry.action, "", cx), link);
                v.manager.pages.push((card, page(vec![link.clone()])));
                let mut previous = link.clone();
                for retry_at in [0, 111, 222] {
                    let next = RetryLink {
                        id: id.clone(),
                        child: "!lobby:test".into(),
                        retry_at,
                    };
                    assert!(v.commit_space_page(&previous, &mut page(vec![next.clone()]), w, cx));
                    assert_eq!(v.manager.pages.len(), 2);
                    assert_eq!(v.manager.pages.last().unwrap().1.rows[0].action, next);
                    v.management_failed(&next, ChatError::Network, w, cx);
                    assert_eq!(v.manager.pages.last().unwrap().1.rows[0].action, next);
                    previous = next;
                }
                v.management_back(w, cx);
                assert_eq!(v.manager.pages.len(), 1);
                assert_eq!(v.manager.pages[0].0, Spaces);
                let mut candidates = page(vec![Info, link.clone(), Info]);
                candidates.rows[1].label = "Hiking · Restricted".into();
                candidates.rows[1].confirmation = Some("Add?".into());
                v.manager.selected_row = Some(1);
                v.manager.push();
                v.manager.pending = Some((candidates.rows[1].clone(), None));
                v.manager.pages.push((Candidates { id }, candidates));
                assert!(v.commit_space_page(&link, &mut page(vec![previous.clone()]), w, cx));
                assert!(v.manager.pending.is_none());
                assert_eq!(v.manager.pages.len(), 2);
                let rows = &v.manager.pages[1].1.rows;
                assert_eq!(rows.len(), 3);
                assert_eq!(rows[1].action, previous);
                assert_eq!(rows[1].label, "Hiking · Restricted");
                assert_eq!(rows[1].confirmation.as_deref(), Some("Add?"));
                assert_eq!(v.manager.restored_row.as_ref().unwrap().0, 1);
                assert!(rows.iter().all(|row| row.action != link));
            })
        });
    }

    #[test]
    fn space_search_merges_cursor_by_id_and_keeps_query() {
        use Manage::*;
        let find = |next| SearchSpaces {
            query: "mountain".into(),
            server: "example.org".into(),
            next,
        };
        let result = |id: &str| SpaceItem {
            title: id.into(),
            member_count: 0,
            id: id.into(),
            via: vec!["example.org".into()],
            is_space: true,
            access: "public".into(),
            membership: "leave".into(),
        };
        let cursor = find(Some("cursor".into()));
        let mut manager = Manager::default();
        manager
            .pages
            .push((find(None), page(vec![result("!a:test"), cursor.clone()])));
        assert!(manager.merge_page(&cursor, &page(vec![result("!a:test"), result("!b:test")])));
        assert_eq!(manager.pages[0].0, find(None));
        assert_eq!(manager.pages[0].1.rows.len(), 2);
        assert_eq!(manager.pages[0].1.rows[1].action, result("!b:test"));
        assert!(!manager.merge_page(&cursor, &page(vec![])));
    }

    #[test]
    fn repeat_search_replaces_results_and_chat_return_restores_query() {
        use Manage::*;
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.preview = true;
                v.panel = Panel::Manage;
                let search = |query: &str| SearchSpaces {
                    server: "example.org".into(),
                    query: query.into(),
                    next: None,
                };
                v.manager.pages.push((search("old"), page(vec![Info])));
                let new = search("hiking");
                v.manager.pending = Some((row(new.clone()), None));
                let mut results = page(vec![Info]);
                assert!(v.commit_space_page(&new, &mut results, w, cx));
                assert!(v.manager.pending.is_none());
                assert_eq!(v.manager.pages.len(), 1);
                assert_eq!(v.manager.pages[0].1.rows[0].action, new);
                let room = crate::view::tests::room();
                v.rooms.push(room.clone());
                v.manager.selected_row = Some(1);
                v.open_managed_chat(&room.id, w, cx);
                assert!(v.panel == Panel::Chats && v.space_return.is_some());
                v.return_to_space(w, cx);
                assert!(v.panel == Panel::Manage && v.space_return.is_none());
                assert_eq!(v.manager.pages[0].0, new);
                assert_eq!(v.manager.restored_row.as_ref().unwrap().0, 1);
            });
        });
    }

    #[test]
    fn public_space_form_requires_confirmation_and_escape_restores_selected_row() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.panel = Panel::Manage;
            v.manager.pages.push((
                Manage::Spaces,
                page(vec![Manage::NewSpace {
                    parent: None,
                    public: true,
                    topic: "hello".into(),
                    alias: "club".into(),
                }]),
            ));
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click("space-create", cx);
            w.render_frame(cx);
            assert!(matches!(
                view.read(cx).manager.pending.as_ref().unwrap().0.action,
                Manage::NewSpace { public: false, .. }
            ));
            w.click(("space-rule", 1usize), cx);
            w.render_frame(cx);
            let manager = &view.read(cx).manager;
            assert_eq!(manager.extra_fields.len(), 2);
            assert!(manager.pending.as_ref().unwrap().0.confirmation.is_some());
            w.press("enter", cx);
            assert!(view.read(cx).manager.pending.is_some());
            w.press("escape", cx);
            w.render_frame(cx);
            let manager = &view.read(cx).manager;
            assert!(manager.pending.is_none() && manager.extra_fields.is_empty());
            assert_eq!(manager.restored_row.as_ref().unwrap().0, 0);
            assert!(manager.restored_row.as_ref().unwrap().1.is_focused(w));
        });
    }
}
