use super::*;

pub(super) fn displayed(post: &Post) -> String {
    if post.spans.is_empty() {
        post.body.clone()
    } else {
        post.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

pub(super) fn body(post: &Post) -> impl IntoElement {
    let id = format!("text-{}", post.id);
    if post.spans.is_empty() {
        return div()
            .cursor_text()
            .child(base::SelectableText::new(id, post.body.clone()));
    }
    let mut text = String::new();
    let mut highlights = Vec::new();

    for span in &post.spans {
        let start = text.len();
        text.push_str(&span.text);
        let range = start..text.len();
        let style = HighlightStyle {
            font_weight: span.bold.then_some(FontWeight::BOLD),
            font_style: span.italic.then_some(FontStyle::Italic),
            background_color: span.code.then(|| tone(0xe4e9ef).into()),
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
    div()
        .cursor_text()
        .child(base::SelectableText::new(id, text).highlights(highlights))
}
