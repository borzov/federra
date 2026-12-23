use super::*;
use component::input::TextDecoration;
pub(super) use element_native::compose::Format;
use element_native::{TextSpan, compose::Document, formatting};
use std::ops::Range;

type Field = Entity<TextareaState>;
type Snapshot = (Document, Range<usize>);
#[derive(Default)]
struct Editor {
    doc: Document,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}
impl Editor {
    fn remember(&mut self, r: Range<usize>) {
        self.redo.clear();
        let bytes = self.doc.runs.iter().map(|r| r.text.len()).sum::<usize>();
        if self.undo.len() >= 64 || bytes.saturating_mul(self.undo.len() + 1) > 2_000_000 {
            self.undo.drain(..self.undo.len().div_ceil(2));
        }
        self.undo.push((self.doc.clone(), r));
    }
}
#[derive(Default)]
pub(super) struct Editors {
    fields: HashMap<EntityId, Editor>,
    pub(super) link: Option<format_link::LinkDialog>,
}
impl Editors {
    pub(super) fn forget(&mut self, input: &Field) {
        self.fields.remove(&input.entity_id());
    }
}

fn decorations(doc: &Document) -> Vec<TextDecoration> {
    doc.ranges()
        .filter_map(|(range, r)| {
            let style = HighlightStyle {
                font_weight: r.bold.then_some(FontWeight::BOLD),
                font_style: (r.italic || r.quote).then_some(FontStyle::Italic),
                color: (r.link.is_some() || r.quote).then(|| tone(0x14689e).into()),
                background_color: if r.spoiler {
                    Some(tone(0xb7dcff).into())
                } else if r.code || r.pre {
                    Some(tone(0xe4e9ef).into())
                } else {
                    None
                },
                underline: (r.underline || r.link.is_some()).then(|| UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                strikethrough: r.strike.then(|| StrikethroughStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                ..Default::default()
            };
            (style != HighlightStyle::default()).then(|| TextDecoration::new(range, style))
        })
        .collect()
}
impl Messenger {
    pub(super) fn watch_format(input: &Field, cx: &mut Context<Self>) {
        let id = input.entity_id();
        cx.observe_release(input, move |v, _, _| {
            v.formatting.fields.remove(&id);
        })
        .detach();
        let mut selection = input.read(cx).selected_range();
        cx.observe(input, move |_, field, cx| {
            let next = field.read(cx).selected_range();
            if selection != next {
                selection = next;
                cx.notify();
            }
        })
        .detach();
    }

    pub(super) fn format_input(&self, w: &Window, cx: &App) -> Option<Field> {
        if self.privacy.locked
            || self.formatting.link.is_some()
            || self.panel != Panel::Chats
            || self.forward.is_some()
            || self.group_editing()
        {
            return None;
        }
        let focused = |field: &Field| field.read(cx).focus_handle(cx).is_focused(w);
        if let Some(media) = &self.media {
            return media
                .upload
                .as_ref()?
                .files
                .iter()
                .find(|(_, f)| focused(f))
                .map(|(_, f)| f.clone());
        }
        let field = self.composer();
        focused(field).then(|| field.clone())
    }
    pub(super) fn document(&self, input: &Field, cx: &App) -> Document {
        let field = input.read(cx);
        let mut doc = self
            .formatting
            .fields
            .get(&input.entity_id())
            .map(|e| e.doc.clone())
            .unwrap_or_default();
        doc.sync(&field.value(), field.cursor());
        doc
    }
    pub(super) fn format_html(&self, input: &Field, cx: &App) -> Option<String> {
        self.document(input, cx).html()
    }
    pub(super) fn format_echo(&self, input: &Field, cx: &App) -> String {
        formatting::masked(&self.document(input, cx).runs)
    }
    pub(super) fn restore_format(
        &mut self,
        input: &Field,
        html: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let mut runs = html.map(formatting::from_html).unwrap_or_default();
        if html.is_some_and(|s| s.contains("data-mx-spoiler"))
            && runs.iter().map(|r| r.text.as_str()).collect::<String>()
                != input.read(cx).value().as_ref()
        {
            runs = vec![TextSpan {
                text: input.read(cx).value().to_string(),
                spoiler: true,
                ..Default::default()
            }];
        }
        self.set_runs(input, runs, cx);
    }
    pub(super) fn set_runs(&mut self, input: &Field, runs: Vec<TextSpan>, cx: &mut Context<Self>) {
        let mut doc = Document::from_runs(runs);
        let text = input.read(cx).value();
        if doc.text() != text.as_ref() {
            doc = Document::plain(&text)
        }
        input.update(cx, |field, cx| field.set_decorations(decorations(&doc), cx));
        self.formatting.fields.insert(
            input.entity_id(),
            Editor {
                doc,
                ..Default::default()
            },
        );
    }
    pub(super) fn sync_format(&mut self, input: &Field, w: &mut Window, cx: &mut Context<Self>) {
        let f = input.read(cx);
        if f.is_composing() {
            return;
        }
        let text = f.value();
        let caret = f.cursor();
        let state = self.formatting.fields.entry(input.entity_id()).or_default();
        let old = state.doc.text();
        if old == text.as_ref() {
            return;
        }
        let mut next = state.doc.clone();
        next.sync(&text, caret);
        let mut selection = f.selected_range();
        let typed = old.len() + 1 == text.len()
            && caret > 0
            && matches!(
                text.as_bytes()[caret - 1],
                b'*' | b'~' | b'|' | b'`' | b')' | b'_'
            );
        if typed && let Some(end) = next.auto_markdown(caret) {
            state.doc.sync(&text, caret);
            state.remember(selection);
            selection = end..end;
        } else if !state.undo.is_empty() || state.doc.html().is_some() {
            let pos = old.len().saturating_sub(text.len() - caret);
            let pos = old.floor_char_boundary(pos.min(old.len()));
            state.remember(pos..pos);
        } else {
            state.redo.clear();
        }
        state.doc = next;
        input.update(cx, |f, cx| {
            let value = state.doc.text();
            if value != text.as_ref() {
                f.set_value(value, w, cx);
                f.set_selected_range(selection, cx);
            }
            f.set_decorations(decorations(&state.doc), cx);
        });
        cx.notify();
    }
    pub(super) fn format_active(&self, field: &Field, action: Format, cx: &App) -> bool {
        self.formatting
            .fields
            .get(&field.entity_id())
            .is_some_and(|e| e.doc.active(field.read(cx).selected_range(), action))
    }
    fn install_format(
        &mut self,
        input: &Field,
        doc: Document,
        selection: Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.formatting.fields.entry(input.entity_id()).or_default();
        state.doc = doc;
        let text = state.doc.text();
        input.update(cx, |f, cx| {
            if f.value().as_ref() != text {
                f.set_value(text, w, cx);
            }
            f.set_selected_range(selection, cx);
            f.set_decorations(decorations(&state.doc), cx);
            f.focus(w, cx);
        });
        if self.media.is_none() {
            self.composer_changed(cx)
        }
        cx.notify();
    }
    fn commit_format(
        &mut self,
        input: &Field,
        doc: Document,
        selection: Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prev = self.document(input, cx);
        if prev == doc {
            return;
        }
        let state = self.formatting.fields.entry(input.entity_id()).or_default();
        state.doc = prev;
        state.remember(input.read(cx).selected_range());
        self.install_format(input, doc, selection, w, cx);
    }
    pub(super) fn apply_link(
        &mut self,
        input: &Field,
        range: Range<usize>,
        url: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut doc = self.document(input, cx);
        doc.toggle(range.clone(), Format::Link, url);
        self.commit_format(input, doc, range, w, cx);
    }
    pub(super) fn format(&mut self, action: Format, w: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.format_input(w, cx) else {
            return;
        };
        if action == Format::Link {
            return self.open_link(input, w, cx);
        }
        if action == Format::PlainPaste {
            self.paste_format(true, w, cx);
            return;
        }
        let mut doc = self.document(&input, cx);
        let mut selection = input.read(cx).selected_range();
        if matches!(action, Format::Ordered | Format::Bullet) {
            selection = doc.list(selection, action == Format::Ordered);
        } else {
            doc.toggle(selection.clone(), action, None);
        }
        self.commit_format(&input, doc, selection, w, cx)
    }
    pub(super) fn paste_format(
        &mut self,
        plain: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(input) = self.format_input(w, cx) else {
            return false;
        };
        if !plain
            && input == self.draft
            && let Some(source) = file_picker::pasted_media(cx)
        {
            self.prepare_upload(source, w, cx);
            return true;
        }
        let runs = if plain {
            cx.read_from_clipboard()
                .and_then(|i| i.text())
                .map(|s| Document::plain(&s).runs)
        } else {
            format_clipboard::pasted(cx)
        };
        let Some(runs) = runs.filter(|r| !r.is_empty()) else {
            return false;
        };
        let mut doc = self.document(&input, cx);
        let selection = input.read(cx).selected_range();
        let end = selection.start + runs.iter().map(|r| r.text.len()).sum::<usize>();
        doc.replace(selection, runs);
        self.commit_format(&input, doc, end..end, w, cx);
        true
    }
    pub(super) fn format_history(
        &mut self,
        redo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(input) = self.format_input(w, cx) else {
            return false;
        };
        let Some(state) = self.formatting.fields.get_mut(&input.entity_id()) else {
            return false;
        };
        let (from, to) = if redo {
            (&mut state.redo, &mut state.undo)
        } else {
            (&mut state.undo, &mut state.redo)
        };
        let Some((doc, range)) = from.pop() else {
            return false;
        };
        to.push((state.doc.clone(), input.read(cx).selected_range()));
        self.install_format(&input, doc, range, w, cx);
        true
    }
    pub(super) fn format_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &event.keystroke;
        let m = k.modifiers;
        let primary = if cfg!(target_os = "macos") {
            m.platform && !m.control
        } else {
            m.control && !m.platform
        };
        if m.alt || (!primary && !matches!(k.key.as_str(), "enter" | "tab")) {
            return false;
        }
        let Some(input) = self.format_input(w, cx) else {
            return false;
        };
        let f = input.read(cx);
        if f.is_composing() {
            return false;
        }
        let selection = f.selected_range();
        if !primary {
            if m.control
                || m.platform
                || k.key == "enter" && !m.shift && !self.appearance.modified_enter
            {
                return false;
            }
            let mut doc = self.document(&input, cx);
            if let Some(range) = doc.list_key(selection, &k.key, m.shift) {
                self.commit_format(&input, doc, range, w, cx);
                return true;
            }
            return false;
        }
        use Format::*;
        let key = k.key.to_lowercase();
        let cmd = match (key.as_str(), m.shift) {
            ("b" | "и", false) => Bold,
            ("i" | "ш", false) => Italic,
            ("u" | "г", false) => Underline,
            ("k" | "л", false) if !selection.is_empty() => Link,
            ("x" | "ч", true) => Strike,
            ("m" | "ь", true) => Code,
            ("p" | "з", true) => Spoiler,
            ("." | ">" | "ю", true) => Quote,
            ("c" | "с", true) => Pre,
            ("7" | "&" | "?", true) => Ordered,
            ("8" | "*", true) => Bullet,
            ("n" | "т", true) => Clear,
            ("v" | "м", true) => PlainPaste,
            ("z" | "я", _) => return self.format_history(m.shift, w, cx),
            _ => return false,
        };
        if !event.is_held {
            self.format(cmd, w, cx)
        }
        true
    }
}
#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::Messenger;
    use gpui_kit::{TestAppContext, test::TestWindowExt};
    #[test]
    fn styles_follow_input_and_survive_switching() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut v = Messenger::new(w, cx);
            v.preview = true;
            v.current = Some(crate::view::tests::room());
            v.draft.update(cx, |f, cx| {
                f.set_value("тест 🐱", w, cx);
                f.set_selected_range(0..8, cx);
                f.focus(w, cx)
            });
            v
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-b"
                } else {
                    "ctrl-b"
                },
                cx,
            );
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                assert_eq!(v.draft.read(cx).decorations().len(), 1);
                assert!(
                    v.format_html(&v.draft, cx)
                        .unwrap()
                        .contains("<strong>тест</strong>")
                );
            });
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-z"
                } else {
                    "ctrl-z"
                },
                cx,
            );
            w.render_frame(cx);
            assert!(view.read(cx).draft.read(cx).decorations().is_empty());
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-shift-z"
                } else {
                    "ctrl-shift-z"
                },
                cx,
            );
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                let id = v.current.as_ref().unwrap().id.clone();
                v.switch_draft("!other:test", w, cx);
                assert!(v.draft.read(cx).decorations().is_empty());
                v.current.as_mut().unwrap().id = "!other:test".into();
                v.switch_draft(&id, w, cx);
                assert_eq!(v.draft.read(cx).decorations().len(), 1);
            });
        });
    }
}
