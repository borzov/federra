//! Local fixtures matching prototype/spaces.js. No Matrix session or network.
use super::*;

pub(super) fn room(id: &str, name: &str, space: bool, preview: Option<&str>) -> Chat {
    Chat {
        id: id.into(),
        title: name.into(),
        space,
        invited: id == "camp",
        preview: preview.map(str::to_owned),
        unread: 0,
        marked_unread: false,
        mentioned: false,
        encrypted: false,
        direct: false,
        favourite: false,
        archived: false,
        folders: vec![],
        alerts: element_native::Alerts::Default,
        topic: None,
        latest_event: None,
        latest: 0,
    }
}

pub(super) fn photo(name: &str) -> Arc<Image> {
    let data = std::fs::read(format!("prototype/img/{name}.jpg")).unwrap();
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        element_native::display_photo(&data).unwrap(),
    ))
}

impl Messenger {
    pub(crate) fn space_sample(&mut self, scene: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.preview = true;
        self.connection = Some(Connection::Online);
        self.manager = Manager::default();
        self.space_return = None;
        self.current = None;
        self.rooms.clear();
        self.space_root(w, cx);
        let member = matches!(scene, "member" | "hidden");
        let trip = matches!(scene, "empty" | "chat");
        self.settings_name = Some(
            if member {
                "Лев Зорин"
            } else {
                "Анна Белова"
            }
            .into(),
        );
        let samples = &mut self.manager.workspace.sample;
        for (id, name, n, access, pic) in [
            ("travel", "Клуб путешествий", 1, "public", ""),
            (
                "club",
                "Горный клуб",
                if member { 129 } else { 128 },
                "public",
                "peak",
            ),
            ("hikes", "Походы выходного дня", 35, "public", "pine"),
            (
                "studio",
                "Дизайн-студия",
                if member { 10 } else { 9 },
                "invite",
                "",
            ),
            ("reading", "Книжный клуб", 54, "public", ""),
            ("camp", "Летний лагерь", 17, "invite", "camp"),
            ("profile", "", 1, "invite", if member { "32" } else { "44" }),
        ] {
            if id == "travel" && !trip {
                continue;
            }
            if id != "profile"
                && (!member || id == if scene == "hidden" { "studio" } else { "club" })
            {
                self.rooms.push(room(id, name, true, None))
            }
            samples.insert(
                id.into(),
                (
                    SpaceInfo {
                        member_count: n,
                        access: access.into(),
                        has_avatar: !pic.is_empty(),
                    },
                    (!pic.is_empty()).then(|| photo(pic)),
                ),
            );
        }
        if scene == "list" {
            return;
        }
        let hidden = scene == "hidden";
        let id = if trip {
            "travel"
        } else if hidden {
            "studio"
        } else {
            "club"
        };
        let title = self
            .rooms
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .title
            .clone();
        let empty = scene == "empty";
        let mut rows = vec![];
        let mut child =
            |key: &str, title: &str, access: &str, joined: bool, n: u64, preview: Option<&str>| {
                if joined && n == 0 {
                    self.rooms.push(room(key, title, false, preview));
                }
                rows.push(choice(
                    title,
                    SpaceItem {
                        id: key.into(),
                        title: title.into(),
                        via: vec!["example.org".into()],
                        is_space: n > 0,
                        access: access.into(),
                        membership: if joined { "join" } else { "leave" }.into(),
                        member_count: n,
                    },
                ));
            };
        if hidden {
            rows.push(choice(tr::no_accessible_chats(), Info))
        } else if empty {
            rows.push(choice(tr::nothing_here_yet(), Info))
        } else if trip {
            child("meetings", "Встречи", "restricted", true, 0, None)
        } else {
            child(
                "news",
                "Объявления",
                "restricted",
                !member,
                0,
                Some("Встреча в субботу у вокзала в 08:30"),
            );
            child(
                "lobby",
                "Общий чат",
                "public",
                !member,
                0,
                Some("Кто идёт на перевал в выходные?"),
            );
            child("gear", "Снаряжение", "restricted", false, 0, None);
            child("hikes", "Походы выходного дня", "public", !member, 35, None);
        }
        if !member {
            rows.push(choice(
                tr::space_create_chat(),
                NewChat {
                    parent: id.into(),
                    access: "restricted".into(),
                },
            ));
            rows.push(choice(tr::space_existing(), Candidates { id: id.into() }));
            rows.push(choice(tr::space_sub(), Subspaces { id: id.into() }));
            let mut invite = choice(tr::invite(), Invite { id: id.into() });
            invite.prompt = Some(tr::user_server().into());
            invite.confirmation = Some(tr::send_invitation().into());
            rows.push(invite);
            rows.push(choice(
                tr::publication(),
                PublishSpace {
                    id: id.into(),
                    listed: trip,
                },
            ));
        }
        rows.push(choice(tr::members_title(), Members { id: id.into() }));
        let mut p = page(&title, rows);
        let (info, pic) = &self.manager.workspace.sample[id];
        self.manager.workspace.cover = pic.clone().map(|pic| (id.into(), pic));
        p.space = Some(SpaceCard {
            id: id.into(),
            is_space: true,
            membership: "join".into(),
            access: info.access.clone(),
            topic: if trip {
                "Ищем компанию для новых поездок."
            } else if hidden {
                "Референсы и обсуждение макетов."
            } else {
                "Планируем походы, делимся маршрутами и собираем группы на выходные."
            }
            .into(),
            can_edit: !member,
            can_invite: !member,
            can_publish: !member,
            listed: (!member).then_some(!trip),
            via: vec!["example.org".into()],
            link: format!("https://matrix.to/#/!{id}:example.org?via=example.org"),
            is_empty: empty,
            ..Default::default()
        });
        self.manager.selected_row = Some(3);
        self.manager.push();
        self.manager
            .pages
            .push((Manage::SpaceCard { id: id.into() }, p));
        if scene == "chat" {
            self.current = self.rooms.iter().find(|c| c.id == "meetings").cloned();
            self.manager.refresh_parent = Some(id.into());
            self.open_managed_chat("meetings", w, cx);
            self.focus_composer(w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Manage, Messenger, Panel};
    use gpui_kit::{TestAppContext, px, size, test::TestWindowExt};

    #[test]
    fn first_chat_returns_to_card_and_list_without_overlay() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.simulate_resize(size(px(1110.), px(795.)));
        cx.update(|w,cx|{
            for scene in ["hidden","member","empty"] {
                view.update(cx,|v,cx|v.space_sample(scene,w,cx));
                w.render_frame(cx);
                assert!(w.try_find("space-list").is_some());
                assert_eq!(w.try_find("empty-space").is_some(),scene=="empty");
                assert!(w.try_find("timeline").is_none());
            }
            w.click(("manage",1usize),cx);
            w.render_frame(cx);
            assert!(matches!(&view.read(cx).manager.pending.as_ref().unwrap().0.action,Manage::NewChat{parent,access} if parent=="travel" && access=="restricted"));
            w.press("escape",cx);
            w.render_frame(cx);
            assert!(w.try_find("empty-space").is_some());
            view.update(cx,|v,cx|v.space_sample("chat",w,cx));
            w.render_frame(cx);
            assert!(w.try_find("space-list").is_some()&&w.try_find("timeline").is_some());
            w.press("escape",cx);
            w.render_frame(cx);
            assert!(view.read(cx).panel==Panel::Manage);
            assert_eq!(view.read(cx).manager.pages.last().unwrap().1.space.as_ref().unwrap().id,"travel");
            w.click("space-back",cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).manager.pages.last().unwrap().0,Manage::Spaces);
        });
    }

    #[test]
    fn narrow_space_backs_up_one_level_and_preserves_form_values() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.simulate_resize(size(px(600.), px(795.)));
        cx.update(|w,cx|{
            view.update(cx,|v,cx|v.space_sample("home",w,cx));
            w.render_frame(cx);
            assert!(w.try_find("space-list").is_none());
            w.click("space-back",cx); w.render_frame(cx);
            assert!(w.try_find("space-list").is_some());
            w.click("space-create",cx); w.render_frame(cx);
            assert!(w.try_find("space-list").is_none());
            view.update(cx,|v,cx|{
               v.manager.extra_fields[0].1.update(cx,|f,cx|f.set_value("Weekend",w,cx));
               v.manager.extra_fields[1].1.update(cx,|f,cx|f.set_value("club",w,cx));
            });
            for public in [true,false,true]{
                w.click(("space-rule",usize::from(public)),cx);
                w.render_frame(cx);
                let m=&view.read(cx).manager;
                let edit=m.space_input(m.pending.as_ref().unwrap().0.action.clone(),"Club",cx);
                assert!(matches!(edit,Manage::NewSpace{public:flag,topic,alias,..} if flag==public&&topic=="Weekend"&&alias==if public{"club"}else{""}));
            }
        });
    }

    #[test]
    fn public_space_form_scrolls_to_submit_and_focuses_missing_name() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.simulate_resize(size(px(1110.), px(795.)));
        cx.update(|w, cx| {
            view.update(cx, |v, cx| v.space_sample("list", w, cx));
            w.render_frame(cx);
            w.click("space-create", cx);
            w.render_frame(cx);
            w.click(("space-rule", 1usize), cx);
            w.render_frame(cx);
            w.hover("space-detail", cx);
            w.scroll(
                "space-detail",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-900.))),
                cx,
            );
            w.render_frame(cx);
            let offset = view.read(cx).manager.scroll.offset().y;
            assert!(offset < px(0.));
            w.click("my-chats", cx);
            w.render_frame(cx);
            w.press("escape", cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).manager.scroll.offset().y, offset);
            w.click("apply", cx);
            w.render_frame(cx);
            let m = &view.read(cx).manager;
            assert!(m.workspace.name_required);
            assert!(m.pending.is_some());
            assert_eq!(m.scroll.offset().y, px(0.));
        });
    }

    #[test]
    fn row_name_announces_subtitle_and_available_action() {
        assert_eq!(
            super::row_label("Gear", "Public", Some("Join")),
            "Gear, Public, Join"
        );
        assert_eq!(super::row_label("Gear", "", Some("Access")), "Gear, Access");
        assert_eq!(super::row_label("Gear", "", None), "Gear");
    }

    #[test]
    fn my_chats_keeps_card_and_form_until_account_reset() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.simulate_resize(size(px(1110.), px(795.)));
        cx.update(|w, cx| {
            for scene in ["chat", "empty"] {
                view.update(cx, |v, cx| v.space_sample(scene, w, cx));
                w.render_frame(cx);
                if scene == "empty" {
                    w.click(("manage", 1usize), cx);
                    w.render_frame(cx);
                }
                w.click("my-chats", cx);
                w.render_frame(cx);
                assert!(w.try_find("space-list").is_none());
                assert!(view.read(cx).space_return.as_ref().unwrap().chats_only);
                w.press("escape", cx);
                w.render_frame(cx);
                assert!(w.try_find("space-list").is_some());
                let m = &view.read(cx).manager;
                assert!(
                    m.pages
                        .last()
                        .unwrap()
                        .1
                        .space
                        .as_ref()
                        .is_some_and(|s| s.id == "travel")
                );
                assert_eq!(m.pending.is_some(), scene == "empty");
                if scene == "empty" {
                    w.press("escape", cx);
                    w.render_frame(cx);
                    assert!(w.try_find("empty-space").is_some());
                }
            }
            w.click("my-chats", cx);
            view.update(cx, |v, cx| {
                assert!(v.space_return.is_some());
                v.clear_account(w, cx);
                assert!(v.space_return.is_none() && v.manager.pages.is_empty());
            });
        });
    }
}
