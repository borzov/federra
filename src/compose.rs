//! Shared composer logic. All offsets are UTF-8 byte boundaries.
use crate::{TextSpan, formatting};
use std::ops::Range;

mod typing;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Format {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Spoiler,
    Link,
    Quote,
    Pre,
    Ordered,
    Bullet,
    Clear,
    PlainPaste,
}

#[derive(Default, Clone, PartialEq, uniffi::Object)]
pub struct Document {
    pub runs: Vec<TextSpan>,
    typing: Option<(usize, TextSpan)>,
}
fn style(r: &TextSpan) -> TextSpan {
    TextSpan {
        text: String::new(),
        ..r.clone()
    }
}
fn change(r: &mut TextSpan, f: Format, on: bool, url: Option<&str>) {
    match f {
        Format::Bold => r.bold = on,
        Format::Italic => r.italic = on,
        Format::Underline => r.underline = on,
        Format::Strike => r.strike = on,
        Format::Code => r.code = on,
        Format::Spoiler => r.spoiler = on,
        Format::Quote => r.quote = on,
        Format::Pre => {
            r.pre = on;
            r.code = on
        }
        Format::Link => r.link = url.filter(|u| formatting::safe_link(u)).map(str::to_owned),
        Format::Clear => {
            *r = TextSpan {
                text: std::mem::take(&mut r.text),
                ..Default::default()
            }
        }
        _ => {}
    }
}
fn enabled(r: &TextSpan, f: Format) -> bool {
    match f {
        Format::Bold => r.bold,
        Format::Italic => r.italic,
        Format::Underline => r.underline,
        Format::Strike => r.strike,
        Format::Code => r.code,
        Format::Spoiler => r.spoiler,
        Format::Quote => r.quote,
        Format::Pre => r.pre,
        Format::Link => r.link.is_some(),
        _ => false,
    }
}
pub fn marker(line: &str) -> Option<(usize, usize)> {
    if line.starts_with("• ") {
        return Some((4, 0));
    }
    if line.starts_with("- ") || line.starts_with("* ") {
        return Some((2, 0));
    }
    let (n, _) = line.split_once(". ")?;
    let value = n.parse::<usize>().ok()?;
    (value > 0 && n.len() < 10).then_some((n.len() + 2, value))
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn inline(r: &TextSpan, text: &str) -> String {
    let mut value = escape(text);
    for (on, tag) in [
        (r.bold, "strong"),
        (r.italic, "em"),
        (r.strike, "del"),
        (r.underline, "u"),
        (r.code && !r.pre, "code"),
    ] {
        if on {
            value = format!("<{tag}>{value}</{tag}>");
        }
    }
    if let Some(url) = r.link.as_deref().filter(|u| formatting::safe_link(u)) {
        value = format!("<a href=\"{}\">{value}</a>", escape(url));
    }
    if r.spoiler {
        value = format!("<span data-mx-spoiler>{value}</span>");
    }
    value
}
fn close_lists(html: &mut String, lists: &mut Vec<usize>, keep: usize) {
    while lists.len() > keep {
        html.push_str(if lists.pop() == Some(0) {
            "</li></ul>"
        } else {
            "</li></ol>"
        });
    }
}

fn close_block(html: &mut String, (quote, pre): (bool, bool)) {
    if pre {
        html.push_str("</code></pre>");
    }
    if quote {
        html.push_str("</blockquote>");
    }
}

impl Document {
    pub fn plain(text: &str) -> Self {
        Self::from_runs(vec![TextSpan {
            text: text.into(),
            ..Default::default()
        }])
    }
    pub fn from_runs(runs: Vec<TextSpan>) -> Self {
        let mut merged: Vec<TextSpan> = vec![];
        for r in runs.into_iter().filter(|r| !r.text.is_empty()) {
            if let Some(last) = merged.last_mut()
                && style(last) == style(&r)
            {
                last.text.push_str(&r.text)
            } else {
                merged.push(r)
            }
        }
        Self {
            runs: merged,
            typing: None,
        }
    }
    pub fn ranges(&self) -> impl Iterator<Item = (Range<usize>, &TextSpan)> {
        let mut pos = 0;
        self.runs.iter().map(move |r| {
            let start = pos;
            pos += r.text.len();
            (start..pos, r)
        })
    }
    pub fn slice(&self, range: Range<usize>) -> Vec<TextSpan> {
        self.ranges()
            .filter_map(|(p, r)| {
                let a = p.start.max(range.start);
                let b = p.end.min(range.end);
                if a >= b {
                    return None;
                }
                Some(TextSpan {
                    text: r.text.get(a - p.start..b - p.start)?.to_string(),
                    ..style(r)
                })
            })
            .collect()
    }
    fn at(&self, pos: usize) -> TextSpan {
        if let Some((i, r)) = &self.typing
            && *i == pos
        {
            return r.clone();
        }
        self.ranges()
            .find(|(p, _)| p.contains(&pos.saturating_sub(1)))
            .map(|(_, r)| style(r))
            .unwrap_or_default()
    }
    pub fn active(&self, range: Range<usize>, f: Format) -> bool {
        if range.is_empty() {
            return enabled(&self.at(range.start), f);
        }
        self.ranges()
            .filter(|(p, _)| p.start < range.end && range.start < p.end)
            .all(|(_, r)| enabled(r, f))
    }
    pub fn replace(&mut self, range: Range<usize>, runs: Vec<TextSpan>) {
        let mut head = self.slice(0..range.start);
        head.extend(runs);
        head.extend(self.slice(range.end..usize::MAX));
        *self = Self::from_runs(head)
    }
    pub fn sync(&mut self, new: &str, caret: usize) {
        let old = self.text();
        if old == new {
            return;
        }
        let mut start = old
            .bytes()
            .zip(new.bytes())
            .take_while(|(a, b)| a == b)
            .count()
            .min(caret);
        while !old.is_char_boundary(start) {
            start -= 1
        }
        let tail = old[start..]
            .chars()
            .rev()
            .zip(new[start..].chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum::<usize>();
        let end = new.len() - tail;
        let mut r = self.at(if old.len() - tail > start && end > start {
            start + 1
        } else {
            start
        });
        if start == old.len() || !self.active(start..start + 1, Format::Link) {
            r.link = None
        }
        let typing = self.typing.as_ref().is_some_and(|(pos, _)| *pos == start);
        r.text = new[start..end].into();
        self.replace(start..old.len() - tail, vec![r.clone()]);
        if typing {
            self.typing = Some((end, style(&r)))
        }
    }
    pub fn toggle(&mut self, mut range: Range<usize>, f: Format, url: Option<&str>) {
        if matches!(f, Format::Pre | Format::Quote) {
            range = self.lines(range)
        }
        let on = !self.active(range.clone(), f);
        if range.is_empty() {
            let mut r = self.at(range.start);
            change(&mut r, f, on, url);
            self.typing = Some((range.start, r));
            return;
        }
        let mut middle = self.slice(range.clone());
        for r in &mut middle {
            change(r, f, on, url)
        }
        self.replace(range, middle)
    }
    fn lines(&self, r: Range<usize>) -> Range<usize> {
        let t = self.text();
        let start = t[..r.start].rfind('\n').map_or(0, |p| p + 1);
        let end = if !r.is_empty() && t[..r.end].ends_with('\n') {
            r.end - 1
        } else {
            t[r.end..].find('\n').map_or(t.len(), |i| i + r.end)
        };
        start..end
    }
    pub fn list(&mut self, range: Range<usize>, ordered: bool) -> Range<usize> {
        let text = self.text();
        let lines = self.lines(range.clone());
        let mut pos = lines.start;
        let remove = text[lines.clone()]
            .split('\n')
            .all(|line| marker(line.trim_start()).is_some_and(|(_, n)| (n > 0) == ordered));
        let mut runs = Vec::new();
        for (i, line) in text[lines.clone()].split('\n').enumerate() {
            let indent = line.len() - line.trim_start().len();
            let skip = marker(&line[indent..]).map_or(0, |m| m.0);
            let prefix = if remove {
                String::new()
            } else if ordered {
                format!("{}. ", i + 1)
            } else {
                "• ".into()
            };
            runs.push(TextSpan {
                text: format!(
                    "{}{}{prefix}",
                    if i == 0 { "" } else { "\n" },
                    &line[..indent]
                ),
                ..Default::default()
            });
            runs.extend(self.slice(pos + indent + skip..pos + line.len()));
            pos += line.len() + 1;
        }
        let end = lines.start + runs.iter().map(|r| r.text.len()).sum::<usize>();
        self.replace(lines.clone(), runs);
        if range.is_empty() {
            end..end
        } else {
            lines.start..end
        }
    }
    fn serialize(&self, lists_enabled: bool) -> Option<String> {
        let text = self.text();
        if self.runs.iter().all(|r| style(r) == TextSpan::default())
            && !text.lines().any(|l| l.trim_start().starts_with("• "))
        {
            return None;
        }
        let mut html = String::new();
        let mut offset = 0;
        let mut lists = Vec::new();
        let mut block = (false, false);
        let mut ranges = self.ranges().peekable();
        let body = text.trim_end_matches('\n');
        for line in body.split('\n') {
            let end = offset + line.len();
            while ranges.peek().is_some_and(|(p, _)| p.end <= offset) {
                ranges.next();
            }
            let next_block = ranges
                .peek()
                .map_or((false, false), |(_, r)| (r.quote, r.pre));
            let (quote, pre) = next_block;
            let indent = line.len() - line.trim_start_matches(' ').len();
            let item = marker(&line[indent..]).filter(|(len, _)| {
                lists_enabled
                    && !quote
                    && !pre
                    && !self
                        .slice(offset..offset + indent + len)
                        .iter()
                        .any(|r| r.spoiler || r.code || r.link.is_some())
            });
            let previous_block = !lists.is_empty() || block != (false, false);
            if block != next_block {
                close_block(&mut html, block);
            }
            if item.is_none() {
                close_lists(&mut html, &mut lists, 0);
            }
            if offset > 0
                && !previous_block
                && ((!quote && !pre && item.is_none())
                    || text[..offset - 1].ends_with('\n')
                    || offset == 1)
            {
                html.push_str("<br>");
            }
            if let Some((_, number)) = item {
                // Keep the parent item open while emitting its nested list.
                let level = (indent / 4).min(lists.len());
                close_lists(&mut html, &mut lists, level + 1);
                if lists.get(level).is_some_and(|expected| *expected != number) {
                    close_lists(&mut html, &mut lists, level);
                }
                if lists.len() == level {
                    match number {
                        0 => html.push_str("<ul>"),
                        1 => html.push_str("<ol>"),
                        _ => html.push_str(&format!("<ol start=\"{number}\">")),
                    }
                    lists.push(number);
                } else {
                    html.push_str("</li>");
                }
                html.push_str("<li>");
                if number > 0 {
                    lists[level] += 1;
                }
            }
            if block != next_block {
                if quote {
                    html.push_str("<blockquote>");
                }
                if pre {
                    html.push_str("<pre><code>");
                }
            } else if pre {
                html.push('\n');
            } else if quote {
                html.push_str("<br>");
            }
            block = next_block;
            let mut pos = offset + item.map_or(0, |m| indent + m.0);
            while pos < end {
                let Some((p, r)) = ranges.peek() else { break };
                if p.end <= pos {
                    ranges.next();
                    continue;
                }
                let next = p.end.min(end);
                html.push_str(&inline(r, &text[pos..next]));
                pos = next;
            }
            offset = end + 1;
        }
        close_block(&mut html, block);
        close_lists(&mut html, &mut lists, 0);
        html.push_str(&"<br>".repeat(text.len() - body.len()));
        Some(html)
    }
}

// UIKit selections are UTF-16 offsets. Clamp stale ranges at a scalar boundary.
fn byte_offset(text: &str, units: u64) -> usize {
    let mut n = 0;
    for (i, c) in text.char_indices() {
        n += c.len_utf16() as u64;
        if n > units {
            return i;
        }
    }
    text.len()
}

#[uniffi::export]
impl Document {
    #[uniffi::constructor]
    pub fn new(text: String, html: Option<String>) -> Self {
        if let Some(html) = html {
            let doc = Self::from_runs(formatting::from_html(&html));
            if doc.text() == text {
                return doc;
            }
            if html.contains("data-mx-spoiler") {
                return Self::from_runs(vec![TextSpan {
                    text,
                    spoiler: true,
                    ..Default::default()
                }]);
            }
        }
        Self::plain(&text)
    }

    #[uniffi::constructor]
    pub fn editing(spans: Vec<TextSpan>) -> Self {
        Self::from_runs(spans)
    }

    pub fn updated(&self, text: String, caret: u64) -> Self {
        let mut doc = self.clone();
        doc.sync(&text, byte_offset(&text, caret));
        doc
    }

    pub fn formatted(&self, start: u64, end: u64, action: Format, url: Option<String>) -> Self {
        let text = self.text();
        let range = byte_offset(&text, start)..byte_offset(&text, end.max(start));
        let mut doc = self.clone();
        if matches!(action, Format::Bullet | Format::Ordered) {
            doc.list(range, action == Format::Ordered);
        } else {
            doc.toggle(range, action, url.as_deref());
        }
        doc
    }

    pub fn spans(&self) -> Vec<TextSpan> {
        self.runs.clone()
    }
    pub fn preview(&self) -> String {
        formatting::masked(&self.runs)
    }
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
    pub fn html(&self) -> Option<String> {
        self.serialize(true)
    }
    // Drafts keep literal markers and indentation so byte offsets survive restoration.
    pub fn draft_html(&self) -> Option<String> {
        self.serialize(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mobile_selection_and_draft_preserve_styles_and_original_snapshot() {
        let initial = Document::plain("🦀 Ёж");
        let bold = initial.formatted(3, 5, Format::Bold, None);
        assert!(initial.html().is_none());
        assert!(bold.active(5..9, Format::Bold));
        let hidden = bold.formatted(3, 5, Format::Spoiler, None);
        let restored = Document::new(hidden.text(), hidden.draft_html());
        assert_eq!(restored.preview(), "🦀 ░░");
        assert_eq!(restored.html(), hidden.html());
        let typed = initial
            .formatted(5, 5, Format::Italic, None)
            .updated("🦀 Ёж!".into(), 6);
        assert!(typed.active(9..10, Format::Italic));
        assert_eq!(
            initial.formatted(1, 999, Format::Quote, None).text(),
            initial.text()
        );
        assert_eq!(
            Document::new("секрет".into(), hidden.draft_html()).preview(),
            "░░░░░░"
        );
    }
    #[test]
    fn replacing_hidden_text_keeps_it_hidden() {
        let mut d = Document::plain("a secret!");
        d.toggle(2..8, Format::Spoiler, None);
        d.sync("a другое!", 14);
        assert!(d.active(2..14, Format::Spoiler));
    }
    #[test]
    fn draft_restores_exact_list_text_and_hidden_style() {
        let mut d = Document::plain("- secret");
        d.toggle(2..8, Format::Spoiler, None);
        let runs = formatting::from_html(&d.draft_html().unwrap());
        assert_eq!(formatting::masked(&runs), "- ░░░░░░");
    }
    #[test]
    fn spoiler_does_not_become_a_numbered_marker() {
        let mut d = Document::plain("123456. secret");
        d.toggle(0..d.text().len(), Format::Spoiler, None);
        assert!(!formatting::masked(&formatting::from_html(&d.html().unwrap())).contains("123456"));
    }
    #[test]
    fn styles_survive_unicode_and_insertions() {
        let mut d = Document::plain("Я 🐈 & <ты>");
        d.toggle(0..7, Format::Bold, None);
        d.toggle(3..7, Format::Italic, None);
        d.sync("Я 🐈! & <ты>", 8);
        assert_eq!(d.text(), "Я 🐈! & <ты>");
        let html = d.html().unwrap();
        assert!(html.contains("&amp; &lt;ты&gt;"));
        let spans = crate::formatting::from_html(&html);
        assert!(
            spans
                .iter()
                .any(|r| r.bold && r.italic && r.text.contains("🐈"))
        );
        d.toggle(0..8, Format::Clear, None);
        assert_eq!(d.text(), "Я 🐈! & <ты>");
    }
    #[test]
    fn nested_list_draft_keeps_numbers_indentation_and_empty_items() {
        let text = "3. parent\n    • nested\n        4. deep\n    • next\n4. end\n5. \n\n";
        let d = Document::plain(text);
        let html = d.html().unwrap();
        assert!(html.contains("<ol start=\"3\"><li>parent<ul><li>nested<ol start=\"4\">"));
        assert_eq!(
            Document::from_runs(formatting::from_html(&html)).text(),
            text
        );
        assert!(Document::plain("1. **Markdown**").html().is_none());
    }

    #[test]
    fn multiline_blocks_preserve_whitespace_and_escape_markup() {
        for f in [Format::Quote, Format::Pre] {
            let text = "  <x>\n\n  y & z\n\n";
            let mut d = Document::plain(text);
            d.toggle(0..text.len(), f, None);
            let html = d.html().unwrap();
            let tag = if f == Format::Pre {
                "<pre><code>"
            } else {
                "<blockquote>"
            };
            assert_eq!(html.matches(tag).count(), 1);
            assert!(html.contains("&lt;x&gt;") && html.contains("&amp;"));
            let restored = Document::from_runs(formatting::from_html(&html));
            assert_eq!(restored.text(), text);
            assert!(restored.active(0..5, f));
        }
    }

    #[test]
    fn list_keeps_blank_lines_and_styles() {
        let mut d = Document::plain("Раз\nДва\n\nТри");
        d.toggle(0..6, Format::Bold, None);
        d.list(0..13, true);
        assert_eq!(d.text(), "1. Раз\n2. Два\n\nТри");
        let html = d.html().unwrap();
        assert!(html.contains("<ol") && html.contains("<li><strong>Раз"));
        assert_eq!(
            Document::from_runs(crate::formatting::from_html(&html)).text(),
            d.text()
        );
    }
}
