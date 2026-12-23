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
    pub link: Option<String>,
    pub spoiler: bool,
    pub quote: bool,
    pub pre: bool,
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

fn sanitized(html: &str, plain: &str, config: SanitizerConfig) -> Option<Html> {
    let spaced = spaced_paragraphs(html, plain);
    let html = spaced.as_deref().unwrap_or(html);
    // Limit the tree before parsing: even discarding a deeply nested DOM can
    // exhaust a worker stack. A plain Matrix fallback is always available.
    if html.matches('<').nth(512).is_some() {
        return None;
    }
    let doc = Html::parse(html);
    doc.sanitize_with(
        &config
            .remove_reply_fallback()
            .remove_elements(["script", "style", "iframe", "object", "template"]),
    );
    for child in doc.children() {
        clean_links(&child);
    }
    Some(doc)
}

fn clean_links(node: &NodeRef) {
    if let NodeData::Element(el) = node.data()
        && el.name.local.as_ref() == "a"
    {
        el.attrs
            .borrow_mut()
            .retain(|a| a.name.local.as_ref() != "href" || safe_link(&a.value));
    }
    for child in node.children() {
        clean_links(&child);
    }
}

pub(super) fn markdown(text: String) -> MessageType {
    rich(text, None)
}

// Never acknowledge an explicit formatted send if sanitization dropped its body.
pub(crate) fn outgoing(
    text: String,
    html: Option<String>,
) -> Result<MessageType, crate::ChatError> {
    let required = html.is_some();
    let msg = rich(text, html);
    if required && matches!(&msg,MessageType::Text(m) if m.formatted.is_none()) {
        return Err(crate::ChatError::Send);
    }
    Ok(msg)
}

fn rich(text: String, html: Option<String>) -> MessageType {
    let mut message = match html {
        Some(html) => MessageType::text_html(text, html),
        None => MessageType::text_markdown(text),
    };
    if let MessageType::Text(content) = &mut message
        && let Some(html) = &mut content.formatted
    {
        if let Some(clean) = sanitized(&html.body, &content.body, SanitizerConfig::compat()) {
            html.body = clean.to_string();
            if html.body.contains("data-mx-spoiler") {
                content.body = masked(&render_doc(&clean));
            }
        } else {
            if html.body.to_ascii_lowercase().contains("data-mx-spoiler") {
                content.body = "░░░".into();
            }
            content.formatted = None;
        }
    }
    message
}

pub fn safe_link(url: &str) -> bool {
    if url.contains(['\\', '<', '>', '"'])
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    if let Some(address) = url.strip_prefix("mailto:") {
        return address.split_once('@').is_some_and(|(local, host)| {
            !local.is_empty()
                && local
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
                && host.contains('.')
                && host.split('.').all(|label| {
                    !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-')
                })
        });
    }
    url.split_once("://").is_some_and(|(scheme, rest)| {
        (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
            && !rest.starts_with('/')
    }) && url::Url::parse(url).is_ok_and(|parsed| {
        parsed.has_host() && parsed.username().is_empty() && parsed.password().is_none()
    })
}

pub fn masked(spans: &[TextSpan]) -> String {
    spans
        .iter()
        .flat_map(|span| {
            span.text
                .chars()
                .map(|c| if span.spoiler && c != '\n' { '░' } else { c })
        })
        .collect()
}

pub fn from_html(html: &str) -> Vec<TextSpan> {
    sanitized(html, "", SanitizerConfig::compat()).map_or_else(Vec::new, |doc| render_doc(&doc))
}

pub fn from_clipboard_html(html: &str) -> Vec<TextSpan> {
    use ruma::html::{ListBehavior, PropertiesNames};
    let config = SanitizerConfig::compat().allow_attributes(
        [PropertiesNames {
            parent: "span",
            properties: &["style"],
        }],
        ListBehavior::Add,
    );
    sanitized(html, "", config).map_or_else(Vec::new, |doc| render_doc(&doc))
}

fn clipboard_style(style: &mut TextSpan, css: &str) {
    for declaration in css.to_ascii_lowercase().split(';') {
        let Some((key, value)) = declaration.split_once(':') else {
            continue;
        };
        match key.trim() {
            "font-weight" => {
                style.bold |= matches!(value.trim(), "bold" | "600" | "700" | "800" | "900")
            }
            "font-style" => style.italic |= value.trim() == "italic",
            "text-decoration" | "text-decoration-line" => {
                for decoration in value.split_whitespace() {
                    style.underline |= decoration == "underline";
                    style.strike |= decoration == "line-through";
                }
            }
            _ => {}
        }
    }
}

pub fn from_markdown(text: &str) -> Vec<TextSpan> {
    spans(&markdown(text.to_owned()))
}

pub(super) fn spans(message: &MessageType) -> Vec<TextSpan> {
    let formatted = match message {
        MessageType::Text(m) => &m.formatted,
        MessageType::Notice(m) => &m.formatted,
        MessageType::Image(m) => &m.formatted,
        MessageType::Video(m) => &m.formatted,
        MessageType::Audio(m) => &m.formatted,
        MessageType::File(m) => &m.formatted,
        MessageType::Emote(m) => &m.formatted,
        _ => return vec![],
    };
    let Some(body) = formatted
        .as_ref()
        .filter(|b| b.format == MessageFormat::Html)
    else {
        return vec![];
    };
    let Some(doc) = sanitized(&body.body, message.body(), SanitizerConfig::compat()) else {
        if body.body.to_ascii_lowercase().contains("data-mx-spoiler") {
            return vec![TextSpan {
                text: "░░░".into(),
                spoiler: true,
                ..Default::default()
            }];
        }
        return vec![];
    };
    render_doc(&doc)
}

fn render_doc(doc: &Html) -> Vec<TextSpan> {
    let mut runs = Vec::new();
    let mut explicit_breaks = 0;
    for child in doc.children() {
        render(&child, TextSpan::default(), &mut runs, None, 0);
        if matches!(child.data(), NodeData::Element(el) if el.name.local.as_ref() == "br") {
            explicit_breaks += 1;
        } else {
            explicit_breaks = 0;
        }
    }
    // Trim implicit block spacing, retaining the draft's explicit final line breaks.
    if let Some(last) = runs.iter().rposition(|r| r.text != "\n") {
        runs.truncate(last + 1 + explicit_breaks);
    } else {
        runs.clear();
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
        NodeData::Element(el) => {
            let tag = el.name.local.as_ref();
            if tag == "a" {
                style.link = el
                    .attrs
                    .borrow()
                    .iter()
                    .find(|a| a.name.local.as_ref() == "href")
                    .map(|a| a.value.to_string());
            } else if tag == "span" {
                for attr in el.attrs.borrow().iter() {
                    match attr.name.local.as_ref() {
                        "data-mx-spoiler" => style.spoiler = true,
                        "style" => clipboard_style(&mut style, &attr.value),
                        _ => {}
                    }
                }
            }
            tag
        }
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
        // Markdown follows a list with a paragraph. The composer supplies explicit breaks.
        if depth == 0
            && runs.len() >= start + 2
            && runs[runs.len() - 2].text != "\n"
            && node.next_sibling().is_some_and(|next| match next.data() {
                NodeData::Element(el) => el.name.local.as_ref() == "p",
                NodeData::Text(value) => value.borrow().starts_with('\n'),
                _ => false,
            })
        {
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
        "i" | "em" => style.italic = true,
        "blockquote" => style.quote = true,
        "pre" => {
            style.code = true;
            style.pre = true;
        }
        "code" => style.code = true,
        "s" | "strike" | "del" => style.strike = true,
        "u" => style.underline = true,
        "br" => runs.push(TextSpan {
            text: "\n".into(),
            ..style.clone()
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
    if tag == "li" {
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
    fn image_caption_never_exposes_spoilers_in_preview() {
        let event: ruma::events::room::message::RoomMessageEventContent=serde_json::from_value(serde_json::json!({
            "msgtype":"m.image","url":"mxc://example.org/a","filename":"x.jpg","body":"secret",
            "format":"org.matrix.custom.html","formatted_body":"<span data-mx-spoiler>secret</span>"
        })).unwrap();
        let runs = spans(&event.msgtype);
        assert!(runs.iter().any(|r| r.spoiler && r.text == "secret"));
        assert!(!masked(&runs).contains("secret"));
    }
    #[test]
    fn named_links_and_spoilers_preserve_nested_styles_and_mask_plain_text() {
        let html =
            "<a href='https://a.org'><b>site</b></a> <span data-mx-spoiler><i>🦀я</i></span>";
        let msg = rich("site 🦀я".into(), Some(html.into()));
        assert_eq!(msg.body(), "site ░░");
        let runs = spans(&msg);
        assert!(runs[0].bold);
        assert_eq!(runs[0].link.as_deref(), Some("https://a.org"));
        assert!(runs[2].spoiler && runs[2].italic);
        assert_eq!(runs[2].text, "🦀я");
        assert_eq!(masked(&runs), msg.body());
        let oversized = format!("{}{}", "<br>".repeat(600), html);
        assert!(outgoing("secret".into(), Some(oversized)).is_err());
    }

    #[test]
    fn invalid_links_never_reach_the_renderer_or_wire() {
        for url in [
            "javascript:x",
            "file:///tmp/x",
            "https://a@b.org",
            "https:example.org/://other.org",
            "ftp://a.org",
            "https://a.org/\\test",
            "mailto:a@b.org?bcc=z@z.org",
            "https://",
        ] {
            assert!(!safe_link(url));
            let msg = rich("x".into(), Some(format!("<a href='{url}'>x</a>")));
            assert!(spans(&msg)[0].link.is_none());
            assert!(
                !serde_json::to_value(msg).unwrap()["formatted_body"]
                    .as_str()
                    .unwrap()
                    .contains("href")
            );
        }
        assert!(safe_link("mailto:a+b@c.ru"));
        assert!(safe_link("https://a.org/тест"));
    }

    #[test]
    fn clipboard_styles_are_limited_to_supported_text_attributes() {
        let html = "<span style='font-weight:700;font-style: italic;text-decoration-line: underline line-through;background:url(x)'>x</span>";
        let span = &from_clipboard_html(html)[0];
        assert!(span.bold && span.italic && span.strike && span.underline);
        assert!(!from_html(html)[0].bold);
    }

    #[test]
    fn pasted_quotes_and_preformatted_code_are_distinct() {
        let runs = from_html("<blockquote>quote</blockquote><pre><code> x\n  y</code></pre>");
        assert!(runs[0].quote && !runs[0].italic);
        assert!(runs[2].code && runs[2].pre);
        assert_eq!(masked(&runs), "quote\n x\n  y");
        assert!(from_markdown("`code`")[0].code);
        assert_eq!(masked(&from_html("a<br><br>")), "a\n\n");
        assert_eq!(
            masked(&from_html(
                "<blockquote><pre><code>x</code></pre></blockquote><br>y"
            )),
            "x\n\ny"
        );
    }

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
        for gap in ["", "<br>", "<br><br>"] {
            let html = format!("<ol><li>one</li></ol>{gap}two");
            assert_eq!(
                text(&from_html(&html)),
                format!("1. one\n{}two", gap.replace("<br>", "\n"))
            );
        }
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
