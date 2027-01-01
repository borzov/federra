use super::*;
use element_native::formatting;

pub(super) use element_native::export::displayed;

#[derive(Debug, PartialEq)]
enum Link {
    External(String),
    Confirm(String),
    Reveal,
    Member(String),
    Nick(String),
}

fn destination(word: &str) -> Option<Link> {
    if word.contains(['\\', '<', '>', '"']) || word.chars().any(char::is_control) {
        return None;
    }
    if let Some(name) = word.strip_prefix('@') {
        if name.contains(':') {
            return ruma::UserId::parse(word)
                .ok()
                .map(|id| Link::Member(id.to_string()));
        }
        return (!name.is_empty()
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || "._-".contains(c)))
        .then(|| Link::Nick(name.to_owned()));
    }
    let domain = |s: &str| {
        s.rsplit_once('.')
            .is_some_and(|(_, tld)| tld.len() >= 2 && tld.chars().all(char::is_alphabetic))
            && s.split('.').all(|label| {
                !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-')
            })
    };
    if word.starts_with("matrix:") && element_native::Manage::preview_link(word).is_some() {
        return Some(Link::External(word.to_owned()));
    }
    let url = if word.contains("://") {
        url::Url::parse(word).ok()?
    } else if let Some((user, host)) = word.split_once('@') {
        return (!user.is_empty()
            && user
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
            && domain(host))
        .then(|| Link::External(format!("mailto:{word}")));
    } else {
        if !domain(word.split(['/', '?', '#']).next()?) {
            return None;
        }
        url::Url::parse(&format!("https://{word}")).ok()?
    };
    (matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| Link::External(url.into()))
}

fn links(text: &str) -> Vec<(std::ops::Range<usize>, Link)> {
    text.split_whitespace()
        .filter_map(|token| {
            let word = token
                .trim_start_matches(['(', '[', '<', '"', '«', '“'])
                .trim_end_matches(['.', ',', '!', '?', ';', '…', ']', '>', '"', '»', '”']);
            let word =
                if word.ends_with(')') && word.matches(')').count() > word.matches('(').count() {
                    &word[..word.len() - 1]
                } else {
                    word
                };
            let link = destination(word)?;
            Some((text.substr_range(word)?.into(), link))
        })
        .collect()
}

fn open_destination(
    url: &str,
    messenger: Option<&WeakEntity<Messenger>>,
    w: &mut Window,
    cx: &mut App,
) {
    let preview = element_native::Manage::preview_link(url);
    let target = element_native::linked_target(url);
    if preview.is_none() && target.is_none() {
        return cx.open_url(url);
    }
    let Some(view) = messenger else { return };
    let _ = view.update(cx, |v, cx| {
        if v.busy
            || v.privacy.locked
            || v.inline_recording()
            || v.connection == Some(Connection::Expired)
        {
            return;
        }
        if let Some(action) = preview
            && v.session.is_some()
        {
            return v.manage(action, String::new(), w, cx);
        }
        let Some((id, event)) = target else {
            return;
        };
        if let Some(room) = v.rooms.iter().find(|room| room.id == id).cloned() {
            if room.invited || room.space {
                v.open(room, w, cx);
            } else {
                v.open_linked(room, event, w, cx);
            }
        } else {
            // Unknown links go through the same explicit confirmation as a pasted room ID.
            v.new_chat(w, cx);
            v.invitation = None;
            v.address.update(cx, |field, cx| field.set_value(id, w, cx));
            v.start(false, w, cx);
        }
    });
}

pub(super) fn body(
    post: &Post,
    messenger: Option<WeakEntity<Messenger>>,
    revealed: bool,
) -> impl IntoElement {
    body_on(post, messenger, appearance::dark(), revealed)
}

pub(super) fn body_on(
    post: &Post,
    messenger: Option<WeakEntity<Messenger>>,
    blue: bool,
    revealed: bool,
) -> impl IntoElement {
    let id = format!("text-{}", post.id);
    let mut text = if post.spans.is_empty() {
        post.body.clone()
    } else {
        String::new()
    };
    let mut highlights = Vec::new();
    let mut explicit = Vec::new();
    for span in &post.spans {
        let start = text.len();
        let hidden = span.spoiler && !revealed;
        if hidden {
            text.push_str(&formatting::masked(std::slice::from_ref(span)));
        } else {
            text.push_str(&span.text);
        }
        let range = start..text.len();
        if hidden {
            explicit.push((range.clone(), Link::Reveal));
        } else if !span.code
            && let Some(url) = &span.link
            && formatting::safe_link(url)
            && let Ok(parsed) = url::Url::parse(url)
        {
            let target = if span.text == *url {
                Link::External(parsed.into())
            } else {
                Link::Confirm(parsed.into())
            };
            explicit.push((range.clone(), target));
        }
        let style = HighlightStyle {
            font_weight: span.bold.then_some(FontWeight::BOLD),
            font_style: span.italic.then_some(FontStyle::Italic),
            color: span.quote.then(|| {
                if blue {
                    rgb(0xd0e6ff)
                } else {
                    appearance::light_tone(0x62758c)
                }
                .into()
            }),
            background_color: (span.code || hidden).then(|| {
                if blue {
                    rgb(0x104887)
                } else {
                    appearance::light_tone(0xe4e9ef)
                }
                .into()
            }),
            strikethrough: span.strike.then(|| StrikethroughStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            underline: span.underline.then(|| UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..Default::default()
        };
        highlights.push((range, style));
    }
    let mut targets = links(&text);
    targets.retain(|(range, _)| {
        !highlights.iter().any(|(r, style)| {
            style.background_color.is_some() && r.start < range.end && range.start < r.end
        }) && !explicit
            .iter()
            .any(|(r, _)| r.start < range.end && range.start < r.end)
    });
    targets.extend(explicit);
    let container = div().cursor_text().when(
        !post.spans.is_empty()
            && post
                .spans
                .iter()
                .all(|s| s.code || s.text.trim().is_empty()),
        |d| {
            d.font_family(if cfg!(target_os = "macos") {
                "Menlo"
            } else {
                "Consolas"
            })
        },
    );
    if targets.is_empty() {
        return container.child(base::SelectableText::new(id, text).highlights(highlights));
    }
    let style = HighlightStyle {
        color: Some(
            if blue {
                rgb(0xffffff)
            } else {
                appearance::light_tone(0x14689e)
            }
            .into(),
        ),
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        ..Default::default()
    };
    let highlights = combine_highlights(
        highlights,
        targets
            .iter()
            .filter(|(_, target)| *target != Link::Reveal)
            .map(|(r, _)| (r.clone(), style)),
    )
    .collect::<Vec<_>>();
    // SelectableText keeps its layout private. Mirror it for byte-accurate hit testing.
    let event_id = post.id.clone();
    let mirror = StyledText::new(text.clone()).with_highlights(highlights.clone());
    let layout = mirror.layout().clone();
    // Let GPUI paint per-line hand cursors. The parent checks selection and click type.
    let mirror = InteractiveText::new("link-cursors", mirror).on_click(
        targets.iter().map(|(range, _)| range.clone()).collect(),
        |_, _, _| {},
    );
    div().child(
        container
            .id(format!("links-{}", post.id))
            .child(base::SelectableText::new(id, text).highlights(highlights))
            .child(div().absolute().inset_0().opacity(0.).child(mirror))
            .on_click(move |event, w, cx| {
                if !event.standard_click() || base::TextSelection::has_selection(w, cx) {
                    return;
                }
                let Ok(index) = layout.index_for_position(event.position()) else {
                    return;
                };
                let Some((_, target)) = targets.iter().find(|(r, _)| r.contains(&index)) else {
                    return;
                };
                cx.stop_propagation();
                if let Link::External(url) | Link::Confirm(url) = target {
                    let check = element_native::inspect_link(url);
                    if !check.safe {
                        return;
                    }
                    let must_confirm =
                        matches!(target, Link::Confirm(_)) || check.suspicious_homograph;
                    if !must_confirm {
                        open_destination(url, messenger.as_ref(), w, cx);
                    } else {
                        let detail = match check.warning {
                            Some(warning) => format!("{warning}\n\n{url}"),
                            None => url.clone(),
                        };
                        let answer = w.prompt(
                            PromptLevel::Warning,
                            tr::open_link(),
                            Some(&detail),
                            &[tr::cancel(), tr::open()],
                            cx,
                        );
                        let url = url.clone();
                        let messenger = messenger.clone();
                        let window = w.window_handle();
                        cx.spawn(async move |cx| {
                            if matches!(answer.await, Ok(1)) {
                                let _ = window.update(cx, |_, w, cx| {
                                    open_destination(&url, messenger.as_ref(), w, cx)
                                });
                            }
                        })
                        .detach();
                    }
                } else if let Some(view) = &messenger {
                    let _ = view.update(cx, |v, cx| {
                        if *target == Link::Reveal {
                            v.revealed_spoilers.insert(event_id.clone());
                            cx.notify();
                            return;
                        }
                        let Some(id) = v.current.as_ref().map(|c| c.id.clone()) else {
                            return;
                        };
                        use element_native::Manage;
                        match target {
                            Link::Member(user) => v.manage(
                                Manage::Member {
                                    id,
                                    user: user.clone(),
                                },
                                String::new(),
                                w,
                                cx,
                            ),
                            Link::Nick(name) => {
                                v.manage(Manage::Members { id }, name.clone(), w, cx)
                            }
                            _ => {}
                        }
                    });
                }
            }),
    )
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Link, body, links};
    use crate::scroll;
    use gpui_kit::{
        AppContext, Context, IntoElement, Modifiers, MouseButton, Render, TestAppContext, Window,
        base, point, px, test::TestWindowExt,
    };

    #[test]
    fn addresses_use_visible_unicode_ranges_and_safe_destinations() {
        let text = "См. (https://a.org/тест), www.b.com! a+b@c.ru @me:matrix.org:8448 @Ник.";
        let found = links(text);
        assert_eq!(
            found
                .iter()
                .map(|(r, _)| &text[r.clone()])
                .collect::<Vec<_>>(),
            [
                "https://a.org/тест",
                "www.b.com",
                "a+b@c.ru",
                "@me:matrix.org:8448",
                "@Ник"
            ]
        );
        assert_eq!(found[1].1, Link::External("https://www.b.com/".into()));
        assert_eq!(found[2].1, Link::External("mailto:a+b@c.ru".into()));
        assert_eq!(found[3].1, Link::Member("@me:matrix.org:8448".into()));
        assert_eq!(found[4].1, Link::Nick("Ник".into()));
        assert!(links("javascript:alert(1) file:///tmp/a.org https://a.org@b.com a@b.com?bcc=z@z.com @ @x:").is_empty());
    }

    #[test]
    fn encoded_matrix_room_links_stay_in_the_app() {
        struct Scene(gpui_kit::WeakEntity<crate::Messenger>);
        impl Render for Scene {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let mut post = scroll::page(0..1, false).posts.remove(0);
                post.body =
                    "https://matrix.to/#/%21Fk_A8UUEIPZlnjZT-puCTmPMPukw-Y5emVrvx-jK7HU".into();
                body(&post, Some(self.0.clone()), false).into_any_element()
            }
        }
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let mut view = None;
        let (_, cx) = app.add_window_view(|w, cx| {
            let messenger = cx.new(|cx| crate::Messenger::new(w, cx));
            let scene = cx.new(|_| Scene(messenger.downgrade()));
            view = Some(messenger);
            base::Root::new(scene, w, cx)
        });
        cx.update(|w, cx| w.render_frame(cx));
        cx.simulate_click(point(px(10.), px(10.)), Modifiers::default());
        assert_eq!(cx.opened_url(), None);
        cx.update(|_, cx| {
            assert_eq!(
                view.unwrap().read(cx).room_review.as_deref(),
                Some("!Fk_A8UUEIPZlnjZT-puCTmPMPukw-Y5emVrvx-jK7HU")
            )
        });
    }

    #[test]
    fn named_link_waits_for_confirmation() {
        struct Scene;
        impl Render for Scene {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let mut post = scroll::page(0..1, false).posts.remove(0);
                post.spans = element_native::formatting::from_html(
                    "<a href='https://actual.org'>https://label.org</a>",
                );
                body(&post, None, false).into_any_element()
            }
        }
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            let scene = cx.new(|_| Scene);
            base::Root::new(scene, w, cx)
        });
        cx.update(|w, cx| w.render_frame(cx));
        cx.simulate_click(point(px(10.), px(10.)), Modifiers::default());
        assert_eq!(cx.opened_url(), None);
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer(super::tr::open());
        cx.run_until_parked();
        assert_eq!(cx.opened_url().as_deref(), Some("https://actual.org/"));
    }

    #[test]
    fn click_opens_visible_url_but_selection_and_right_click_do_not() {
        struct Scene;
        impl Render for Scene {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let mut post = scroll::page(0..1, false).posts.remove(0);
                post.body = "https://example.org Привет".into();
                body(&post, None, false).into_any_element()
            }
        }
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (_, cx) = app.add_window_view(|w, cx| {
            let scene = cx.new(|_| Scene);
            base::Root::new(scene, w, cx)
        });
        let pos = point(px(10.), px(10.));
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.drag(pos, point(px(60.), px(10.)), cx);
            w.render_frame(cx);
            assert!(base::TextSelection::has_selection(w, cx));
        });
        cx.simulate_mouse_down(pos, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(pos, MouseButton::Right, Modifiers::default());
        assert_eq!(cx.opened_url(), None);
        cx.simulate_click(pos, Modifiers::default());
        assert_eq!(cx.opened_url().as_deref(), Some("https://example.org/"));
    }
}
