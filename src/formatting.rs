use ruma::{
    events::room::message::{MessageFormat, MessageType},
    html::{Html, NodeData, NodeRef, SanitizerConfig},
};

#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, uniffi::Record)]
pub struct TextSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub underline: bool,
}

fn sanitized(html: &str) -> Option<Html> {
    // Limit the tree before parsing: even discarding a deeply nested DOM can
    // exhaust a worker stack. A plain Matrix fallback is always available.
    if html.matches('<').nth(512).is_some() {
        return None;
    }
    let doc = Html::parse(html);
    doc.sanitize_with(
        &SanitizerConfig::compat()
            .remove_reply_fallback()
            .remove_elements(["script", "style", "iframe", "object", "template"]),
    );
    Some(doc)
}

pub(super) fn markdown(text: String) -> MessageType {
    let mut message = MessageType::text_markdown(text);
    if let MessageType::Text(content) = &mut message
        && let Some(html) = &mut content.formatted
    {
        if let Some(clean) = sanitized(&html.body) {
            html.body = clean.to_string();
        } else {
            content.formatted = None;
        }
    }
    message
}

/// Return only styled Unicode text. Never send HTML, links, or resources to the renderer.
pub(super) fn spans(message: &MessageType) -> Vec<TextSpan> {
    let formatted = match message {
        MessageType::Text(m) => &m.formatted,
        MessageType::Notice(m) => &m.formatted,
        MessageType::Emote(m) => &m.formatted,
        _ => return vec![],
    };
    let Some(body) = formatted
        .as_ref()
        .filter(|b| b.format == MessageFormat::Html)
    else {
        return vec![];
    };
    let Some(doc) = sanitized(&body.body) else {
        return vec![];
    };
    let mut runs = Vec::new();
    for child in doc.children() {
        render(&child, TextSpan::default(), &mut runs);
    }
    while runs.last().is_some_and(|s| s.text == "\n") {
        runs.pop();
    }
    runs
}

fn newline(runs: &mut Vec<TextSpan>) {
    if runs.last().is_some_and(|r| !r.text.ends_with('\n')) {
        runs.push(TextSpan {
            text: "\n".into(),
            ..Default::default()
        });
    }
}

fn render(node: &NodeRef, mut style: TextSpan, runs: &mut Vec<TextSpan>) {
    let tag = match node.data() {
        NodeData::Text(value) => {
            let text = value.borrow();
            if text.is_empty() || (!style.code && text.trim().is_empty() && text.contains('\n')) {
                return;
            }
            runs.push(TextSpan {
                text: text.to_string(),
                ..style
            });
            return;
        }
        NodeData::Element(el) => el.name.local.as_ref(),
        _ => return,
    };
    let block = matches!(
        tag,
        "p" | "div" | "li" | "blockquote" | "pre" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "tr"
    );
    if block {
        newline(runs);
    }
    match tag {
        "b" | "strong" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => style.bold = true,
        "i" | "em" | "blockquote" => style.italic = true,
        "code" | "pre" => style.code = true,
        "s" | "strike" | "del" => style.strike = true,
        "u" => style.underline = true,
        "br" => runs.push(TextSpan {
            text: "\n".into(),
            ..Default::default()
        }),
        "li" => runs.push(TextSpan {
            text: "• ".into(),
            ..Default::default()
        }),
        "td" | "th" => runs.push(TextSpan {
            text: "\t".into(),
            ..Default::default()
        }),
        _ => {}
    }
    for child in node.children() {
        render(&child, style.clone(), runs);
    }
    if block {
        newline(runs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn markdown_keeps_original_body_and_renders_nested_styles() {
        let source = "**Привет *🦀*** и `code` ~~нет~~";
        let msg = super::super::outbox::content(source.into(), None).unwrap();
        assert_eq!(msg.body(), source);
        let runs = spans(&msg.msgtype);
        assert!(runs.iter().any(|r| r.bold && r.italic && r.text == "🦀"));
        assert!(runs.iter().any(|r| r.code && r.text == "code"));
        assert!(runs.iter().any(|r| r.strike && r.text == "нет"));
        assert!(spans(&MessageType::text_plain("**plain**")).is_empty());
    }

    #[test]
    fn excessive_nesting_and_empty_markup_use_plain_fallback() {
        for input in ["<strong></strong><br>".to_owned(), "<div>".repeat(8000)] {
            assert!(spans(&MessageType::text_html("fallback", input)).is_empty());
        }
    }

    #[test]
    fn render_only_inert_content_without_reply_or_remote_resources() {
        let msg = MessageType::text_html(
            "fallback",
            "<mx-reply>quote</mx-reply><script>bad()</script><style>hidden</style><strong>safe &amp; sound</strong><img src='https://invalid'><a href='javascript:alert(1)'> text</a>",
        );
        let runs = spans(&msg);
        assert_eq!(
            runs.iter().map(|r| r.text.as_str()).collect::<String>(),
            "safe & sound text"
        );
        assert!(runs[0].bold);
    }
}
