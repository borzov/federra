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

// Markdown collapses any number of blank lines into one paragraph boundary.
// Recover exact spacing only when the plain and formatted paragraphs agree.
fn spaced_paragraphs(html: &str, plain: &str) -> Option<String> {
    let boundary = ["</p>\n<p>", "</p><p>"]
        .into_iter()
        .find(|b| html.contains(b))?;
    let gaps = plain
        .trim()
        .split(|c| !matches!(c, '\r' | '\n' | ' ' | '\t'))
        .map(|s| s.matches('\n').count())
        .filter(|&n| n > 1);
    if gaps.clone().count() != html.matches(boundary).count() {
        return None;
    }
    let mut paragraphs = html.split(boundary);
    let mut joined = paragraphs.next()?.to_owned();
    for (count, paragraph) in gaps.zip(paragraphs) {
        joined.push_str(&"<br>".repeat(count));
        joined.push_str(paragraph);
    }
    Some(joined)
}

fn sanitized(html: &str, plain: &str) -> Option<Html> {
    let spaced = spaced_paragraphs(html, plain);
    let html = spaced.as_deref().unwrap_or(html);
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
        if let Some(clean) = sanitized(&html.body, &content.body) {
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
    let Some(doc) = sanitized(&body.body, message.body()) else {
        return vec![];
    };
    let mut runs = Vec::new();
    for child in doc.children() {
        render(&child, TextSpan::default(), &mut runs, None, 0);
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

fn render(
    node: &NodeRef,
    mut style: TextSpan,
    runs: &mut Vec<TextSpan>,
    marker: Option<String>,
    depth: usize,
) {
    let tag = match node.data() {
        NodeData::Text(value) => {
            let text = value.borrow();
            // Markdown emits a source newline after <br>, already rendered above.
            let text = if !style.code && runs.last().is_some_and(|s| s.text == "\n") {
                text.strip_prefix('\n').unwrap_or(&text)
            } else {
                &text
            };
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
    if matches!(tag, "ol" | "ul") {
        let NodeData::Element(el) = node.data() else {
            return;
        };
        let mut number = el
            .attrs
            .borrow()
            .iter()
            .find(|a| a.name.local.as_ref() == "start")
            .and_then(|a| a.value.parse::<i64>().ok())
            .unwrap_or(1);
        let start = runs.len();
        for child in node.children() {
            if !matches!(child.data(), NodeData::Element(e) if e.name.local.as_ref() == "li") {
                continue;
            }
            let prefix = if tag == "ol" {
                let text = format!("{number}. ");
                number = number.saturating_add(1);
                text
            } else {
                "• ".to_owned()
            };
            render(
                &child,
                style.clone(),
                runs,
                Some("    ".repeat(depth) + prefix.as_str()),
                depth + 1,
            );
        }
        if depth == 0 && runs.len() >= start + 2 && runs[runs.len() - 2].text != "\n" {
            runs.push(TextSpan {
                text: "\n".into(),
                ..Default::default()
            });
        }
        return;
    }
    let block = matches!(
        tag,
        "p" | "div" | "li" | "blockquote" | "pre" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "tr"
    );
    if block {
        newline(runs);
    }
    let start = runs.len();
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
        "td" | "th" => runs.push(TextSpan {
            text: "\t".into(),
            ..Default::default()
        }),
        _ => {}
    }
    for child in node.children() {
        render(&child, style.clone(), runs, None, depth);
    }
    if tag == "li" && runs.len() > start {
        // Loose Markdown lists wrap the item text in <p>. Insert the marker
        // after laying out children so that it stays on the first text line.
        runs.insert(
            start,
            TextSpan {
                text: marker.unwrap_or_else(|| "• ".into()),
                ..Default::default()
            },
        );
    }
    if block {
        newline(runs);
        if tag == "p" && runs.len() > start {
            runs.push(TextSpan {
                text: "\n".into(),
                ..Default::default()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lists_keep_numbers_and_paragraphs() {
        let source = "Перечень\n\n1. **Один**\n\n2. Два\n\nИтог";
        let runs = spans(&markdown(source.into()));
        assert!(runs.iter().any(|r| r.text == "Один" && r.bold));
        let text = |runs: &[TextSpan]| runs.iter().map(|r| r.text.as_str()).collect::<String>();
        assert_eq!(text(&runs), source.replace("**", ""));
        assert_eq!(
            text(&spans(&markdown("- раз\n- два\n\nИтог".into()))),
            "• раз\n• два\n\nИтог"
        );
        let html = "<ol start='4'><li>one<ul><li>inner</li></ul></li><li>two</li></ol>";
        assert_eq!(
            text(&spans(&MessageType::text_html("fallback", html))),
            "4. one\n    • inner\n5. two"
        );
    }

    #[test]
    fn sent_paragraphs_preserve_blank_lines_and_styles() {
        for gap in ["\n", "\n\n", "\n\n\n"] {
            let source = format!("**один**{gap}два{gap}три");
            let msg = super::super::outbox::content(source.clone(), None).unwrap();
            assert_eq!(msg.body(), source);
            if gap.len() > 1 {
                let wire = serde_json::to_value(&msg).unwrap();
                assert!(
                    wire["formatted_body"]
                        .as_str()
                        .unwrap()
                        .contains(&"<br>".repeat(gap.len()))
                );
            }
            let runs = spans(&msg.msgtype);
            assert!(runs[0].bold);
            assert_eq!(
                runs.iter().map(|r| r.text.as_str()).collect::<String>(),
                format!("один{gap}два{gap}три")
            );
        }
    }

    #[test]
    fn old_html_paragraphs_recover_spacing_from_plain_fallback() {
        for separator in ["", "\n"] {
            let msg = MessageType::text_html(
                "a\r\n\r\nb\r\n\r\n\r\nc",
                format!("<p>a</p>{separator}<p>b</p>{separator}<p>c</p>"),
            );
            assert_eq!(
                spans(&msg)
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect::<String>(),
                "a\n\nb\n\n\nc"
            );
        }
    }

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
