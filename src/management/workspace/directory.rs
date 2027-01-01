use super::*;

pub(super) struct DirectoryForm {
    pub(super) query: Entity<InputState>,
    pub(super) server: Entity<InputState>,
    editing_server: bool,
    loading: bool,
    request: Option<Task<()>>,
}

pub(in crate::management) fn lookup(server: String, query: String) -> Manage {
    Manage::preview_link(&query).unwrap_or_else(|| {
        if query.starts_with(['#', '!'])
            || ["http:", "https:", "matrix:"]
                .iter()
                .any(|prefix| query.to_ascii_lowercase().starts_with(prefix))
        {
            PreviewSpace {
                address: query,
                via: vec![],
            }
        } else {
            SearchSpaces {
                server,
                query,
                next: None,
            }
        }
    })
}

impl Messenger {
    pub(super) fn begin_directory(
        &mut self,
        query: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.privacy.locked {
            return;
        }
        self.space_root(w, cx);
        let server = self.space_server();
        let route = SearchSpaces {
            server: server.clone(),
            query: query.clone(),
            next: None,
        };
        self.manager.selected_row = Some(1);
        self.manager.push();
        self.manager
            .pages
            .push((route, page(tr::spaces_search(), vec![])));
        let mut field = |hint: &'static str, value: String, domain: bool| {
            let input = cx.new(|cx| InputState::new(w, cx).placeholder(hint));
            input.update(cx, |f, cx| f.set_value(value, w, cx));
            cx.subscribe_in(&input, w, move |v, src, e: &InputEvent, w, cx| {
                let Some(f) = &v.manager.workspace.directory else {
                    return;
                };
                if src != &f.server && src != &f.query {
                    return;
                }
                match e {
                    InputEvent::PressEnter { .. } if domain => v.commit_server(w, cx),
                    InputEvent::Change if domain => cx.notify(),
                    InputEvent::Change | InputEvent::PressEnter { .. } => v.update_directory(w, cx),
                    _ => {}
                }
            })
            .detach();
            input
        };
        let query = field(tr::spaces_query(), query, false);
        let server = field(tr::matrix_server(), server, true);
        query.update(cx, |f, cx| f.focus(w, cx));
        self.manager.workspace.directory = Some(DirectoryForm {
            query,
            server,
            editing_server: false,
            loading: false,
            request: None,
        });
        self.update_directory(w, cx);
    }

    pub(super) fn commit_server(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.privacy.locked || self.busy {
            return;
        }
        if let Some((SearchSpaces { server, .. }, _)) = self.manager.pages.last_mut()
            && let Some(f) = &mut self.manager.workspace.directory
        {
            f.editing_server = false;
            f.query.update(cx, |field, cx| field.focus(w, cx));
            *server = f.server.read(cx).value().trim().to_owned();
            self.update_directory(w, cx);
        }
    }

    pub(super) fn update_directory(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.privacy.locked || !self.show_space_workspace() {
            return;
        }
        let Some((route @ SearchSpaces { .. }, p)) = self.manager.pages.last_mut() else {
            return;
        };
        let Some(form) = &mut self.manager.workspace.directory else {
            return;
        };
        form.request = None;
        form.loading = false;
        let query = form.query.read(cx).value().trim().to_owned();
        let SearchSpaces { server, .. } = &*route else {
            return;
        };
        let server = server.clone();
        if server != form.server.read(cx).value().trim() {
            cx.notify();
            return;
        }
        let request = lookup(server.clone(), query.clone());
        *route = SearchSpaces {
            server,
            query: query.clone(),
            next: None,
        };
        p.rows.clear();
        self.manager.scroll.set_offset(Default::default());
        self.manager.restored_row = None;
        self.error = None;
        self.manager.workspace.retry = None;
        cx.notify();
        let expected = route.clone();
        #[cfg(feature = "desktop-tests")]
        if self.manager.workspace.stage_two {
            if let SearchSpaces { server, query, .. } = &request {
                p.rows = stage_two::results(server, query);
            } else {
                p.rows = stage_two::results("example.org", "Горный");
            }
            return;
        }
        if let Some((_, until)) = &self.manager.wait_until
            && *until > std::time::Instant::now()
        {
            self.manager.workspace.retry = Some(expected);
            return;
        }
        let Some(s) = self.session.clone() else {
            return;
        };
        let epoch = self.account_epoch;
        form.loading = true;
        form.request = Some(cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(300))
                .await;
            let op = request.clone();
            let result = cx
                .background_spawn(async move { s.manage(op, String::new()) })
                .await;
            let _ = this.update_in(cx, |v, w, cx| {
                if v.account_epoch != epoch || v.privacy.locked {
                    return;
                }
                let Some(form) = &mut v.manager.workspace.directory else {
                    return;
                };
                form.loading = false;
                let Some((route, p)) = v.manager.pages.last_mut() else {
                    return;
                };
                if *route != expected {
                    return;
                }
                match result {
                    Ok(result) if matches!(request, PreviewSpace { .. }) => {
                        if let Some(c) = result.space {
                            let title = result.title;
                            p.rows.push(choice(
                                &title,
                                SpaceItem {
                                    id: c.id,
                                    title: title.clone(),
                                    member_count: c.member_count,
                                    access: c.access,
                                    membership: c.membership,
                                    via: c.via,
                                    is_space: c.is_space,
                                },
                            ));
                        } else if let Some(open) = result
                            .rows
                            .into_iter()
                            .find(|r| matches!(r.action, Open { .. }))
                        {
                            p.rows.push(open);
                        }
                    }
                    Ok(result) => *p = result,
                    Err(e) => v.management_failed(&expected, e, w, cx),
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn render_directory(&self, p: &Management, w: &Window, cx: &Context<Self>) -> Div {
        let Some(form) = &self.manager.workspace.directory else {
            return self.space_choices(p, cx);
        };
        let mut content = column().gap_3().child(
            line()
                .gap_2()
                .h(px(46.))
                .px_3()
                .bg(tone(0xffffff))
                .rounded(px(12.))
                .when(form.query.read(cx).focus_handle(cx).is_focused(w), |d| {
                    d.border_2().border_color(tone(0x146fc8))
                })
                .child(glyph(icon!("search"), 20.))
                .child(
                    Input::new(&form.query)
                        .large()
                        .appearance(false)
                        .bordered(false)
                        .disabled(self.busy)
                        .aria_label(tr::spaces_query()),
                )
                .child(
                    tool("clear-directory", tr::clear_search(), icon!("x")).on_click(cx.listener(
                        |v, _, w, cx| {
                            if let Some(f) = &v.manager.workspace.directory {
                                f.query.update(cx, |i, cx| {
                                    i.set_value("", w, cx);
                                    i.focus(w, cx);
                                });
                            }
                        },
                    )),
                ),
        );
        let changed = matches!(self.manager.pages.last(),Some((SearchSpaces{server,..},_)) if server!=form.server.read(cx).value().trim());
        let server_row = line()
            .gap_2()
            .px_3()
            .h(px(44.))
            .bg(tone(0xffffff))
            .rounded(px(12.))
            .child(glyph(icon!("globe"), 18.))
            .child(tr::spaces_directory());
        if form.editing_server || changed {
            return content
                .child(
                    server_row.child(
                        Input::new(&form.server)
                            .large()
                            .appearance(false)
                            .bordered(false)
                            .disabled(self.busy)
                            .aria_label(tr::matrix_server()),
                    ),
                )
                .child(
                    action("set-server", tr::change_server(), icon!("check"), true)
                        .test_support()
                        .on_click(cx.listener(|v, _, w, cx| v.commit_server(w, cx))),
                );
        }
        let server_name = form.server.read(cx).value().to_string();
        content = content
            .child(
                server_row.child(div().flex_1()).child(
                    button(
                        "edit-server",
                        format!("{} · {server_name}", tr::change_server()),
                    )
                    .test_support()
                    .child(div().truncate().text_size(px(15.)).child(server_name))
                    .child(glyph(icon!("chevron-down"), 16.))
                    .on_click(cx.listener(|v, _, w, cx| {
                        if let Some(f) = &mut v.manager.workspace.directory {
                            f.editing_server = true;
                            f.server.update(cx, |i, cx| i.focus(w, cx));
                            cx.notify();
                        }
                    })),
                ),
            )
            .child(caption(tr::spaces_directory_hint()));
        if form.loading {
            return content.child(caption(tr::spaces_searching()));
        }
        if self.manager.workspace.retry.is_some() && p.rows.is_empty() {
            return content;
        }
        let direct = matches!(self.manager.pages.last(),Some((SearchSpaces{query,..},_)) if matches!(lookup(String::new(),query.clone()),PreviewSpace{..}));
        if !p
            .rows
            .iter()
            .any(|r| matches!(r.action, SpaceItem { .. } | Open { .. }))
        {
            let unsupported = p.rows.iter().any(|r| r.action == SpaceFiltered);
            content = content.child(
                column()
                    .p_4()
                    .gap_2()
                    .bg(tone(0xffffff))
                    .rounded(px(14.))
                    .child(if unsupported {
                        tr::spaces_no_types()
                    } else {
                        tr::no_results()
                    })
                    .child(caption(if unsupported {
                        tr::spaces_unsupported_directory()
                    } else {
                        tr::spaces_empty_hint()
                    }))
                    .child(
                        {
                            let label = if unsupported {
                                tr::change_server()
                            } else {
                                tr::clear_search()
                            };
                            button("reset-directory", label).child(label)
                        }
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if let Some(f) = &v.manager.workspace.directory {
                                let (field, value) = if unsupported {
                                    (&f.server, v.space_server())
                                } else {
                                    (&f.query, String::new())
                                };
                                field.update(cx, |i, cx| {
                                    i.set_value(value, w, cx);
                                    i.focus(w, cx);
                                });
                                if unsupported {
                                    v.commit_server(w, cx);
                                }
                            }
                        })),
                    ),
            );
        } else {
            content = content.child(caption(if direct {
                tr::spaces_by_link()
            } else {
                tr::spaces()
            }));
        }
        content.child(self.space_choices(p, cx))
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Manage, Messenger, lookup};
    use gpui_kit::{TestAppContext, px, size, test::TestWindowExt};
    #[test]
    fn partial_links_never_become_directory_queries() {
        for value in [
            "#",
            "!id",
            "https:",
            "HTTP://",
            "matrix:r/foo",
            "https://matrix.to/#/",
        ] {
            assert!(
                matches!(
                    lookup("example.org".into(), value.into()),
                    Manage::PreviewSpace { .. }
                ),
                "{value}"
            );
        }
        let link = "https://matrix.to/#/%23club:example.org?via=one.org&via=two.org";
        assert!(
            matches!(lookup("example.org".into(), link.into()), Manage::PreviewSpace{via, ..} if via == ["one.org", "two.org"])
        );
    }

    #[test]
    fn server_requires_commit_and_escape_restores_search() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(Messenger::new);
        cx.simulate_resize(size(px(390.), px(795.)));
        cx.update(|w, cx| {
            view.update(cx, |v, cx| v.space_stage_prepare("search", w, cx));
            w.render_frame(cx);
            w.click("find-space", cx);
            w.render_frame(cx);
            w.click("edit-server", cx);
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                let form = v.manager.workspace.directory.as_ref().unwrap();
                form.server.update(cx, |f, cx| {
                    f.set_value("north.example", w, cx);
                    f.focus(w, cx);
                });
            });
            w.render_frame(cx);
            assert!(w.try_find("set-server").is_some());
            assert!(matches!(
                &view.read(cx).manager.pages.last().unwrap().0,
                Manage::SearchSpaces { server, .. } if server == "example.org"));
        });
        // InputEvent subscriptions run after the window update that emitted them.
        cx.update(|w, cx| w.press("enter", cx));
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(matches!(
                &view.read(cx).manager.pages.last().unwrap().0,
                Manage::SearchSpaces { server, .. } if server == "north.example"));
            view.update(cx, |v, cx| v.space_stage_prepare("nothing", w, cx));
            w.render_frame(cx);
            w.click("set-server", cx);
            w.render_frame(cx);
            assert!(view.read(cx).manager.pages.last().unwrap().1.rows.is_empty());
            view.update(cx, |v, cx| {
                let form = v.manager.workspace.directory.as_ref().unwrap();
                form.query.update(cx, |f, cx| f.set_value("Школа", w, cx));
                v.update_directory(w, cx);
            });
            w.render_frame(cx);
            w.click(("manage", 0usize), cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).manager.pages.last().unwrap().1.space.as_ref().unwrap().id, "photo");
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(matches!(
                &view.read(cx).manager.pages.last().unwrap().0,
                Manage::SearchSpaces { server, query, .. } if server == "example.org" && query == "Школа"
            ));
            assert_eq!(view.read(cx).manager.restored_row.as_ref().unwrap().0, 0);
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(w.try_find("space-list").is_some());
        });
    }
}
