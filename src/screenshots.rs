//! README & App Store capture. No session, saved preferences, notifications or network.
use super::*;
use element_native::{Alerts, MediaKind, Poll, PollChoice, Reaction};
use gpui_kit::test::TestWindowExt;

fn populate(view: &mut Messenger, cx: &mut App) {
    view.preview = true;
    view.connection = Some(Connection::Online);
    view.settings_name = Some("Sam Taylor".into());
    let now = jiff::ZonedDateTime::now()
        .with()
        .time(jiff::civil::time(14, 32, 0, 0))
        .build()
        .unwrap()
        .timestamp()
        .as_millisecond() as u64;
    for (n, (title, last)) in [
        ("July in the Alps", "Perfect, I'll book the train! 🙌"),
        ("Anna Reed", "I'll send the photos tonight"),
        ("Design studio", "Maya: Ready for review"),
        ("Leo Brooks", "Voice message · 0:18"),
        ("Family", "Who's coming over this weekend?"),
        ("Alex Kim", "Sounds good!"),
        ("Book club", "Next month's reading list"),
        ("Theo Park", "Thanks!"),
        ("Nora", "See you tomorrow"),
    ]
    .into_iter()
    .enumerate()
    {
        let folders = match n {
            0 | 4 => vec!["Travel".into()],
            _ => vec![],
        };
        view.rooms.push(Chat {
            id: format!("!demo{n}:example.org"),
            title: title.into(),
            unread: if n == 2 || n == 1 { 3 } else { 0 },
            marked_unread: false,
            mentioned: n == 2,
            invited: false,
            encrypted: true,
            direct: n % 2 == 1,
            favourite: n == 0,
            archived: false,
            folders,
            space: false,
            alerts: if n == 6 {
                Alerts::Silent
            } else {
                Alerts::Default
            },
            topic: None,
            preview: Some(last.into()),
            latest_event: None,
            latest: now - n as u64 * 380000,
        });
    }
    view.drafts.insert(
        view.rooms[2].id.clone(),
        Draft {
            text: "Can we review the new layout tomorrow?".into(),
            ..Default::default()
        },
    );
    view.current = Some(view.rooms[0].clone());
    view.images.preview(&view.rooms, cx);
    let mut page = scroll::page(0..6, false);
    page.people.joined = 12;
    page.people.online = Some(3);
    page.people
        .names
        .insert("@anna:example.org".into(), "Anna Reed".into());
    page.first_unread = Some("$4".into());
    page.pin_count = 1;
    page.pinned_ids = vec!["$0".into()];
    for (i, text) in [
        "Meeting point: Zermatt station at 09:00 on July 9.",
        "Yes! Which dates work for you?",
        "July 9–16 works for me. We can hike up from the lake.",
        "Trail map.pdf",
        "Which route should we take on Saturday?",
        "Perfect, I'll book the train! 🙌",
    ]
    .into_iter()
    .enumerate()
    {
        let post = &mut page.posts[i];
        post.body = text.into();
        post.mine = i == 1 || i == 5;
        post.seen = post.mine;
        post.pinned = i == 0;
        post.edited = i == 5;
        post.sender = if post.mine {
            "@sam:example.org"
        } else {
            "@anna:example.org"
        }
        .into();
        post.timestamp = now - (5 - i as u64) * 120000;
    }
    for (i, kind, file) in [
        (2, MediaKind::Photo, "lake.jpg"),
        (3, MediaKind::Document, "Trail map.pdf"),
    ] {
        page.posts[i].media = Some(kind);
        page.posts[i].filename = Some(file.into());
    }
    page.posts[3].file_size = Some(2_480_000);
    page.posts[4].poll = Some(Poll {
        question: "Which route should we take on Saturday?".into(),
        choices: vec![
            PollChoice {
                id: "c1".into(),
                text: "Ridge loop via Lake Riffelsee".into(),
                votes: 4,
                selected: true,
            },
            PollChoice {
                id: "c2".into(),
                text: "Valley pine trail".into(),
                votes: 2,
                selected: false,
            },
        ],
        closed: false,
        hidden: false,
    });
    page.posts[5].reply_to = Some("$3".into());
    page.posts[5].reactions = vec![
        Reaction {
            key: "❤️".into(),
            count: 3,
            mine: true,
        },
        Reaction {
            key: "👍".into(),
            count: 2,
            mine: false,
        },
    ];
    view.show(page);
}

pub(super) fn run() {
    element_native::initialize_language(
        std::env::var("ELEMENT_LANGUAGE").unwrap_or_else(|_| "en".into()),
    );
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        component::set_locale(element_native::desktop_language());
        let performance = std::env::args().nth(1).as_deref() == Some("--performance");
        let stage = std::env::var_os("FEDERRA_SPACE_STAGE2");
        let stage_two = stage.is_some();
        let variant = std::env::var("FEDERRA_SPACE_VARIANT").unwrap_or_default();
        let narrow = stage_two && variant == "narrow";
        let wide = stage_two && variant == "wide";
        let dark = stage_two && std::env::var("FEDERRA_SPACE_DARK").as_deref() == Ok("1");
        let spaces = stage
            .or_else(|| std::env::var_os("FEDERRA_SPACE_SHOTS"))
            .map(std::path::PathBuf::from);
        let (height, mut options) = if spaces.is_some() {
            (795., window_size::Kind::Main.options(cx))
        } else if performance {
            (760., WindowOptions::default())
        } else {
            (920., window_size::Kind::Main.options(cx))
        };
        if narrow {
            options.window_min_size = None;
        }
        let bounds = Bounds::centered(
            None,
            size(
                px(if narrow {
                    390.
                } else if wide {
                    1280.
                } else if spaces.is_some() {
                    1110.
                } else {
                    1190.
                }),
                px(if wide { 820. } else { height }),
            ),
            cx,
        );
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..options
            },
            cx,
            move |window, cx| {
                cx.new(|cx| {
                    let mut view = Messenger::new(window, cx);
                    if let Some(dir) = spaces {
                        assert!(dir.is_absolute() && dir.is_dir());
                        view.appearance.preview(dark, window, cx);
                        view.space_sample("list", window, cx);
                        cx.spawn_in(window, async move |this, cx| {
                            cx.update(|w, cx| {
                                cx.activate(true);
                                w.activate_window();
                            })
                            .unwrap();
                            let scenes: &[&str] = if narrow || wide {
                                &[
                                    "search",
                                    "long",
                                    "back-search",
                                    "photo",
                                    "home",
                                    "add",
                                    "existing",
                                ]
                            } else if stage_two {
                                management::workspace::stage_two::SCENES
                            } else {
                                &[
                                    "list",
                                    "create",
                                    "open",
                                    "open-bottom",
                                    "empty",
                                    "newchat",
                                    "back-empty",
                                    "chat",
                                    "return",
                                    "home",
                                    "hidden",
                                    "member",
                                ]
                            };
                            for &scene in scenes {
                                if stage_two {
                                    this.update_in(cx, |v, w, cx| {
                                        v.space_stage_prepare(scene, w, cx)
                                    })
                                    .unwrap();
                                    cx.update(|w, cx| {
                                        management::workspace::stage_two::transition(scene, w, cx)
                                    })
                                    .unwrap();
                                    if scene == "linkFail" {
                                        this.update_in(cx, |v, w, cx| v.stage_link_failure(w, cx))
                                            .unwrap();
                                    }
                                } else {
                                    // Only the server responses and independent sample cards are fixtures.
                                    if matches!(
                                        scene,
                                        "empty" | "chat" | "home" | "hidden" | "member"
                                    ) {
                                        this.update_in(cx, |v, w, cx| {
                                            v.space_sample(scene, w, cx);
                                            cx.notify();
                                        })
                                        .unwrap();
                                    }
                                    cx.update(|w, cx| {
                                        w.render_frame(cx);
                                        match scene {
                                            "create" => {
                                                w.click("space-create", cx);
                                            }
                                            "open" => {
                                                w.click(("space-rule", 1usize), cx);
                                            }
                                            "open-bottom" => {
                                                w.hover("space-detail", cx);
                                                w.scroll(
                                                    "space-detail",
                                                    gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                                                        px(0.),
                                                        px(-900.),
                                                    )),
                                                    cx,
                                                );
                                            }
                                            "newchat" => {
                                                w.click(("manage", 1usize), cx);
                                            }
                                            "back-empty" | "return" => {
                                                w.press("escape", cx);
                                            }
                                            _ => {}
                                        }
                                        w.render_frame(cx);
                                        match scene {
                                            "create" | "open" => {
                                                assert!(
                                                    w.try_find(("space-rule", 1usize)).is_some()
                                                )
                                            }
                                            "empty" | "back-empty" => {
                                                assert!(w.try_find("empty-space").is_some())
                                            }
                                            "newchat" => assert!(w.try_find("apply").is_some()),
                                            "return" => assert!(
                                                w.try_find("timeline").is_none()
                                                    && w.try_find(("manage", 0usize)).is_some()
                                            ),
                                            _ => {}
                                        }
                                        // Present the frame to the native window as well as the snapshot.
                                        w.on_next_frame(|w, _| w.refresh());
                                        w.refresh();
                                    })
                                    .unwrap();
                                }
                                if stage_two {
                                    for _ in 0..4 {
                                        cx.update(|w, _| w.refresh()).unwrap();
                                        cx.background_executor()
                                            .timer(std::time::Duration::from_millis(100))
                                            .await;
                                    }
                                } else {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_millis(400))
                                        .await;
                                }
                                cx.update(|w, cx| {
                                    w.render_frame(cx);
                                    w.render_to_image()
                                        .unwrap()
                                        .save(dir.join(format!("{scene}.png")))
                                        .unwrap();
                                })
                                .unwrap();
                            }
                            cx.update(|_, cx| cx.quit()).unwrap();
                        })
                        .detach();
                        return view;
                    }
                    populate(&mut view, cx);
                    if performance {
                        let mut rooms = std::mem::take(&mut view.rooms);
                        for i in rooms.len()..10_000 {
                            let mut room = rooms[0].clone();
                            room.id = format!("!{i}:test");
                            room.title = format!("Команда {i}");
                            rooms.push(room);
                        }
                        view.replace_rooms(rooms);
                        view.show(scroll::page(0..10_000, true));
                        let list = view.scroll.clone();
                        cx.spawn_in(window, async move |_, cx| {
                            cx.background_spawn(async {
                                std::thread::sleep(std::time::Duration::from_millis(650))
                            })
                            .await;
                            let _ = cx.update(|w, cx| {
                                list.scroll_to(ListOffset {
                                    item_ix: 500,
                                    offset_in_item: px(0.),
                                });
                                w.render_frame(cx);
                                if w.is_visible() {
                                    scroll_frames(w, list, 0, std::time::Instant::now());
                                } else {
                                    let mut times = Vec::new();
                                    for _ in 0..180 {
                                        let start = std::time::Instant::now();
                                        list.scroll_by(px(48.));
                                        w.render_frame(cx);
                                        times.push(start.elapsed());
                                    }
                                    let top = list.logical_scroll_top().item_ix;
                                    assert!((501..1000).contains(&top), "unexpected row {top}");
                                    times.sort();
                                    eprintln!(
                                        "GPUI hidden window, draw only: p95={:?}, top row {top}",
                                        times[170]
                                    );
                                }
                            });
                        })
                        .detach();
                        return view;
                    }
                    cx.spawn_in(window, async move |this, cx| {
                        cx.update(|_, cx| cx.activate(true)).unwrap();
                        for name in ["chat", "selection", "search", "appearance"] {
                            this.update_in(cx, |v, w, cx| {
                                v.appearance.preview(name == "selection", w, cx);
                                v.clear_selection_state();
                                v.global = None;
                                v.search.update(cx, |f, cx| f.set_value("", w, cx));
                                if name == "selection" {
                                    v.selected_posts.extend(["$3".into(), "$5".into()]);
                                }
                                if name == "search" {
                                    v.show_global(w, cx);
                                    v.search.update(cx, |f, cx| f.set_value("Al", w, cx));
                                }
                                if name == "appearance" {
                                    v.open_settings_at(Panel::Appearance, w, cx);
                                }
                                cx.notify();
                            })
                            .unwrap();
                            let start = std::time::Instant::now();
                            let target = loop {
                                let target = this
                                    .update_in(cx, |v, w, _| {
                                        if name == "appearance" {
                                            v.settings_window
                                        } else {
                                            Some(w.window_handle())
                                        }
                                    })
                                    .unwrap();
                                if let Some(handle) = target {
                                    handle
                                        .update(cx, |_, w, cx| {
                                            cx.activate(true);
                                            w.activate_window();
                                            w.render_frame(cx);
                                        })
                                        .unwrap();
                                    let ready = this
                                        .update_in(cx, |v, w, cx| {
                                            if v.panel != Panel::Chats {
                                                return false;
                                            }
                                            match name {
                                                "appearance" => v.settings_window.is_some(),
                                                "selection" => {
                                                    appearance::dark()
                                                        && v.selected_posts.len() == 2
                                                }
                                                "search" => {
                                                    !appearance::dark()
                                                        && v.global.is_some()
                                                        && v.search.read(cx).value().as_ref()
                                                            == "Al"
                                                        && w.try_find(("search-row", 1usize))
                                                            .is_some()
                                                }
                                                _ => v.current.is_some() && !appearance::dark(),
                                            }
                                        })
                                        .unwrap();
                                    if ready {
                                        break handle;
                                    }
                                }
                                assert!(
                                    start.elapsed().as_secs() < 5,
                                    "Window not ready for {name}"
                                );
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(100))
                                    .await;
                            };
                            // render_frame draws the scene but does not present it to macOS.
                            #[cfg(target_os = "macos")]
                            let presented = {
                                let ready = std::rc::Rc::new(std::cell::Cell::new(false));
                                let done = ready.clone();
                                target
                                    .update(cx, |_, w, _| {
                                        w.on_next_frame(move |w, _| {
                                            w.on_next_frame(move |_, _| done.set(true));
                                            w.refresh();
                                        });
                                        w.refresh();
                                    })
                                    .unwrap();
                                for _ in 0..20 {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_millis(50))
                                        .await;
                                    if ready.get() {
                                        break;
                                    }
                                }
                                // The native window can still be zooming after GPUI presents the frame.
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(400))
                                    .await;
                                ready.get()
                            };
                            target
                                .update(cx, |_, w, _| {
                                    let path = format!("docs/screenshots/{name}.png");
                                    #[cfg(target_os = "macos")]
                                    if !presented || !capture_window(&path, &w.window_title()) {
                                        w.render_to_image().unwrap().save(&path).unwrap();
                                    }
                                    #[cfg(not(target_os = "macos"))]
                                    w.render_to_image().unwrap().save(&path).unwrap();
                                })
                                .unwrap();
                        }
                        cx.update(|_, cx| cx.quit()).unwrap();
                    })
                    .detach();
                    view
                })
            },
        )
        .detach_and_log_err(cx);
    });
}

#[cfg(target_os = "macos")]
fn capture_window(path: &str, title: &str) -> bool {
    // GPUI's render_to_image omits the native window frame and traffic lights.
    let main = objc2_foundation::MainThreadMarker::new().unwrap();
    let Some(window) = objc2_app_kit::NSApplication::sharedApplication(main)
        .windows()
        .iter()
        .find(|window| {
            window.isVisible()
                && window.canBecomeMainWindow()
                && window.title().to_string() == title
        })
    else {
        return false;
    };
    let id = window.windowNumber();
    if id <= 0 {
        return false;
    }
    std::process::Command::new("/usr/sbin/screencapture")
        .args(["-x", "-l", &id.to_string(), path])
        .status()
        .is_ok_and(|s| s.success())
        && std::path::Path::new(path).exists()
}

fn scroll_frames(window: &Window, list: ListState, frame: usize, start: std::time::Instant) {
    window.on_next_frame(move |w, _| {
        let start = if frame == 20 {
            std::time::Instant::now()
        } else {
            start
        };
        if frame == 200 {
            let top = list.logical_scroll_top().item_ix;
            assert!((501..1000).contains(&top), "unexpected row {top}");
            eprintln!(
                "GPUI scroll: {:.1} frames/s, top row {top}",
                180.0 / start.elapsed().as_secs_f64()
            );
            return;
        }
        list.scroll_by(px(48.));
        w.refresh();
        scroll_frames(w, list, frame + 1, start);
    });
}
