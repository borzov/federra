//! README capture. No session, saved preferences, notifications or network.
use super::*;
use element_native::{Alerts, MediaKind, Reaction};
use gpui_kit::test::TestWindowExt;

fn populate(view: &mut Messenger, cx: &mut App) {
    view.preview = true;
    view.connection = Some(Connection::Online);
    let now = chrono::Local::now()
        .date_naive()
        .and_hms_opt(14, 32, 0)
        .unwrap()
        .and_local_timezone(chrono::Local)
        .earliest()
        .unwrap()
        .timestamp_millis() as u64;
    for (n, (title, last)) in [
        ("July in the Alps", "Perfect, I'll book the train! 🙌"),
        ("Anna Reed", "I'll send the photos tonight"),
        ("Design studio", "Maya: Ready for review"),
        ("Leo Brooks", "Voice message"),
        ("Family", "Who's coming over this weekend?"),
        ("Alex Kim", "Sounds good!"),
        ("Book club", "Next month's reading list"),
        ("Theo Park", "Thanks!"),
        ("Nora", "See you tomorrow"),
    ]
    .into_iter()
    .enumerate()
    {
        view.rooms.push(Chat {
            id: format!("!demo{n}:example.org"),
            title: title.into(),
            unread: if n == 2 || n == 1 { 3 } else { 0 },
            invited: false,
            encrypted: true,
            direct: n % 2 == 1,
            favourite: false,
            archived: false,
            folders: vec![],
            space: false,
            alerts: Alerts::Default,
            topic: None,
            preview: Some(last.into()),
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
    for (i, text) in [
        "Are we still going in July?",
        "Yes! Which dates work for you?",
        "July 9–16 works for me. We can hike up from the lake.",
        "Trail map.pdf",
        "This is the view from the top.",
        "Perfect, I'll book the train! 🙌",
    ]
    .into_iter()
    .enumerate()
    {
        let post = &mut page.posts[i];
        post.body = text.into();
        post.mine = i == 1 || i == 5;
        post.seen = post.mine;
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
        (4, MediaKind::Photo, "summit.jpg"),
    ] {
        page.posts[i].media = Some(kind);
        page.posts[i].filename = Some(file.into());
    }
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
    element_native::initialize_language("en".into());
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        component::set_locale(element_native::desktop_language());
        let bounds = Bounds::centered(None, size(px(1190.), px(760.)), cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            |window, cx| {
                cx.new(|cx| {
                    let mut view = Messenger::new(window, cx);
                    populate(&mut view, cx);
                    cx.spawn_in(window, async move |this, cx| {
                        for name in ["chat", "selection", "appearance"] {
                            this.update_in(cx, |v, w, cx| {
                                v.appearance.preview(name == "selection", w, cx);
                                v.selected_posts.clear();
                                if name == "selection" {
                                    v.selected_posts.extend(["$3".into(), "$5".into()]);
                                }
                                if name == "appearance" {
                                    v.panel = Panel::Appearance;
                                }
                                cx.notify();
                            })
                            .unwrap();
                            cx.background_spawn(async {
                                std::thread::sleep(std::time::Duration::from_millis(650))
                            })
                            .await;
                            cx.update(|w, cx| {
                                w.render_frame(cx);
                                w.render_to_image()
                                    .unwrap()
                                    .save(format!("docs/screenshots/{name}.png"))
                                    .unwrap();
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
