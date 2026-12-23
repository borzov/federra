use super::*;

impl Document {
    /// Called only after a typed delimiter. Pasting and restoring drafts bypass this.
    pub fn auto_markdown(&mut self, caret: usize) -> Option<usize> {
        let text = self.text();
        let before = text.get(..caret)?;
        let line = before.rsplit('\n').next()?;
        let (start, mut body, format, url) = if let Some(link) = line.strip_suffix(')') {
            let (caption, url) = link.rsplit_once("](")?;
            let open = caption.rfind('[')?;
            if !formatting::safe_link(url) || caption[open..].contains(']') {
                return None;
            }
            let offset = before.len() - line.len();
            (
                offset + open,
                offset + open + 1..offset + caption.len(),
                Format::Link,
                Some(url),
            )
        } else {
            let (token, format) = [
                ("```", Format::Pre),
                ("**", Format::Bold),
                ("~~", Format::Strike),
                ("||", Format::Spoiler),
                ("`", Format::Code),
                ("*", Format::Italic),
            ]
            .into_iter()
            .find(|(token, _)| line.ends_with(token))?;
            let scope = if format == Format::Pre { before } else { line };
            let prefix = scope.strip_suffix(token)?;
            let index = prefix.rfind(token)?;
            if prefix[..index].ends_with(&token[..1]) {
                return None;
            }
            let start = before.len() - scope.len() + index;
            (
                start,
                start + token.len()..caret - token.len(),
                format,
                None,
            )
        };
        let left = &before[..start];
        if left.ends_with('\\') || self.active(start..start + 1, Format::Code) {
            return None;
        }
        if format == Format::Pre {
            if !left.ends_with('\n') && !left.is_empty() {
                return None;
            }
            if text[body.clone()].starts_with('\n') {
                body.start += 1;
            }
            if text[body.clone()].ends_with('\n') {
                body.end -= 1;
            }
        } else if !left
            .rsplit('\n')
            .next()?
            .matches('`')
            .count()
            .is_multiple_of(2)
            || !left.matches("```").count().is_multiple_of(2)
            || text[body.clone()].trim() != &text[body.clone()]
        {
            return None;
        }
        if text[body.clone()].trim().is_empty() {
            return None;
        }
        let next = start + body.len();
        let after = self.at(start + 1);
        let mut runs = self.slice(body);
        for run in &mut runs {
            change(run, format, true, url);
        }
        self.replace(start..caret, runs);
        self.typing = Some((next, after));
        Some(next)
    }

    pub fn list_key(
        &mut self,
        range: Range<usize>,
        key: &str,
        shift: bool,
    ) -> Option<Range<usize>> {
        let text = self.text();
        text.get(range.clone())?;
        let lines = self.lines(range.clone());
        let selected = &text[lines.clone()];
        let line = selected.split('\n').next()?;
        let item = line.trim_start();
        let (size, n) = marker(item)?;
        let indent = line.len() - item.len();
        if self.active(lines.start..lines.start + line.len(), Format::Code) {
            return None;
        }
        if key == "tab" {
            let mut runs = Vec::new();
            let mut pos = lines.start;
            let mut selection = range.clone();
            for line in selected.split_inclusive('\n') {
                marker(line.trim_start())?;
                let end = pos + line.len();
                if shift {
                    let spaces = line.bytes().take(4).take_while(|c| *c == b' ').count();
                    selection.start -= spaces.min(range.start.saturating_sub(pos));
                    selection.end -= spaces.min(range.end.saturating_sub(pos));
                    pos += spaces;
                } else {
                    runs.push(TextSpan {
                        text: "    ".into(),
                        ..Default::default()
                    });
                    if range.start >= pos {
                        selection.start += 4;
                    }
                    selection.end += 4;
                }
                runs.extend(self.slice(pos..end));
                pos = end;
            }
            self.replace(lines, runs);
            return Some(selection);
        }
        if key != "enter" || selected.contains('\n') || range.start < lines.start + indent + size {
            return None;
        }
        if item[size..].trim().is_empty() {
            let pos = lines.start;
            self.replace(lines, vec![]);
            return Some(pos..pos);
        }
        let prefix = if n == 0 {
            item[..size].to_owned()
        } else {
            format!("{}. ", n + 1)
        };
        let insertion = format!("\n{}{prefix}", &line[..indent]);
        let pos = range.start + insertion.len();
        self.replace(range, Document::plain(&insertion).runs);
        Some(pos..pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(input: &str) -> Document {
        let mut d = Document::default();
        for ch in input.chars() {
            let mut s = d.text();
            s.push(ch);
            d.sync(&s, s.len());
            if let Some(caret) = d.auto_markdown(s.len()) {
                assert_eq!(caret, d.text().len());
            }
        }
        d
    }

    #[test]
    fn typed_markers_preserve_nested_styles_and_stop_at_the_caret() {
        let d = typed("Я **да *🐈***!");
        assert_eq!(d.text(), "Я да 🐈!");
        let cat = d.runs.iter().find(|r| r.text == "🐈").unwrap();
        assert!(cat.bold && cat.italic);
        assert!(!d.runs.last().unwrap().bold);
        for (input, format) in [
            ("~~я~~", Format::Strike),
            ("||я||", Format::Spoiler),
            ("`я`", Format::Code),
            ("```\nя\n```", Format::Pre),
            ("[я](https://example.org)", Format::Link),
        ] {
            let d = typed(input);
            assert_eq!(d.text(), "я");
            assert!(d.active(0..2, format));
        }
    }

    #[test]
    fn ignores_invalid_links_code_literals_and_broken_boundaries() {
        for input in [
            "[я](javascript:bad)",
            "**я*",
            "2 * 3 *",
            "\\*я*",
            "x *a\nb*",
        ] {
            assert_eq!(typed(input).text(), input);
        }
        assert_eq!(typed("`**я**`").text(), "**я**");
        let mut d = Document::plain("• я");
        assert_eq!(d.auto_markdown(1), None);
        assert_eq!(d.list_key(0..1, "tab", false), None);
    }

    #[test]
    fn lists_indent_continue_and_end_with_byte_offsets() {
        let mut d = Document::plain("9. Я");
        d.toggle(3..5, Format::Bold, None);
        let pos = d.list_key(5..5, "tab", false).unwrap();
        let pos = d.list_key(pos, "enter", false).unwrap();
        assert_eq!(d.text(), "    9. Я\n    10. ");
        assert!(d.active(7..9, Format::Bold));
        let pos = d.list_key(pos, "tab", true).unwrap();
        assert_eq!(d.text(), "    9. Я\n10. ");
        assert_eq!(d.list_key(pos, "enter", false), Some(10..10));
        assert_eq!(d.text(), "    9. Я\n");
        let mut d = Document::plain("• я\n• ты");
        let selected = 0..d.text().len();
        let indented = d.list_key(selected.clone(), "tab", false).unwrap();
        assert_eq!(d.text(), "    • я\n    • ты");
        assert_eq!(d.list_key(indented, "tab", true), Some(selected));
        assert_eq!(d.text(), "• я\n• ты");
    }
}
