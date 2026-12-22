use super::*;

pub(super) fn displayed(post: &Post) -> String {
    if post.spans.is_empty() {
        post.body.clone()
    } else {
        post.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

#[derive(Debug, PartialEq)]
enum Link {
    External(String),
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

pub(super) fn body(post: &Post, messenger: Option<WeakEntity<Messenger>>) -> impl IntoElement {
    body_on(post, messenger, false)
}

pub(super) fn body_on(
    post: &Post,
    messenger: Option<WeakEntity<Messenger>>,
    blue: bool,
) -> impl IntoElement {
    let id = format!("text-{}", post.id);
    let text = displayed(post);
    let mut highlights = Vec::new();
    let mut start = 0;
    for span in &post.spans {
        let range = start..start + span.text.len();
        start = range.end;
        let style = HighlightStyle {
            font_weight: span.bold.then_some(FontWeight::BOLD),
            font_style: span.italic.then_some(FontStyle::Italic),
            background_color: span
                .code
                .then(|| if blue { rgb(0x104887) } else { tone(0xe4e9ef) }.into()),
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
        })
    });
    let container = div().cursor_text();
    if targets.is_empty() {
        return container.child(base::SelectableText::new(id, text).highlights(highlights));
    }
    let style = HighlightStyle {
        color: Some(if blue { rgb(0xffffff) } else { tone(0x14689e) }.into()),
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        ..Default::default()
    };
    let highlights =
        combine_highlights(highlights, targets.iter().map(|(r, _)| (r.clone(), style)))
            .collect::<Vec<_>>();
    // SelectableText keeps its layout private. Mirror it for byte-accurate hit testing.
    let mirror = StyledText::new(text.clone()).with_highlights(highlights.clone());
    let layout = mirror.layout().clone();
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
                if let Link::External(url) = target {
                    cx.open_url(url);
                } else if let Some(view) = &messenger {
                    let _ = view.update(cx, |v, cx| {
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
    fn click_opens_visible_url_but_selection_and_right_click_do_not() {
        struct Scene;
        impl Render for Scene {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let mut post = scroll::page(0..1, false).posts.remove(0);
                post.body = "https://example.org Привет".into();
                body(&post, None).into_any_element()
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
