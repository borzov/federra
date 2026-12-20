use super::*;
use element_native::{MentionOption, complete_mention, mention_query};

#[derive(Default)]
pub(super) struct Suggestions {
    task: Option<Task<()>>,
    options: Vec<MentionOption>,
    text: String,
}

impl Messenger {
    pub(super) fn composer(&self) -> &Entity<TextareaState> {
        if let Some(t) = &self.thread {
            &t.input
        } else if let Some((_, input)) = &self.editing {
            input
        } else {
            &self.draft
        }
    }

    pub(super) fn suggest(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.suggestions.task = None;
        self.suggestions.options.clear();
        cx.notify();
        let (Some(s), Some(chat)) = (self.session.clone(), &self.current) else {
            return;
        };
        let input = self.composer().clone();
        let text = input.read(cx).value().to_string();
        let Some(query) = mention_query(text.clone()) else {
            return;
        };
        let id = chat.id.clone();
        let delay = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(150));
        self.suggestions.task = Some(cx.spawn_in(w, async move |this, cx| {
            delay.await;
            let options = cx
                .background_spawn(async move { s.mention_options(id, query) })
                .await;
            let _ = this.update_in(cx, |v, _, cx| {
                if v.composer() == &input && input.read(cx).value().as_ref() == text {
                    v.suggestions.options = options.unwrap_or_default();
                    v.suggestions.text = text;
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn suggestions(&self, cx: &Context<Self>) -> impl IntoElement {
        let input = self.composer();
        let visible = input.read(cx).value().as_ref() == self.suggestions.text;
        div()
            .flex()
            .flex_col()
            .bg(tone(0xffffff))
            .when(visible, |d| {
                d.children(self.suggestions.options.iter().enumerate().map(|(i, m)| {
                    let sender = m.id.clone();
                    let input = input.clone();
                    Button::new(("mention-suggestion", i))
                        .ghost()
                        .compact()
                        .label(format!("{}  {}", m.name, m.id))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if v.composer() != &input
                                || input.read(cx).value().as_ref() != v.suggestions.text
                            {
                                return;
                            }
                            let text = complete_mention(v.suggestions.text.clone(), sender.clone());
                            v.suggestions = Default::default();
                            input.update(cx, |field, cx| {
                                field.set_value(text, w, cx);
                                field.focus(w, cx);
                            });
                            if v.thread.is_some() {
                                v.save_discussion(cx);
                            } else if v.editing.is_none() {
                                v.save_draft(cx);
                            }
                            cx.notify();
                        }))
                }))
            })
    }
}
