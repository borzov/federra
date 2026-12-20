use super::*;
use crate::file_picker::UploadSource;
use element_native::PreparedFile;

pub(crate) struct Preview {
    room: String,
    file: Arc<PreparedFile>,
    image: Option<Arc<Image>>,
}

impl Messenger {
    pub(crate) fn prepare_upload(
        &mut self,
        source: UploadSource,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy
            || self.panel != crate::Panel::Chats
            || self.connection == Some(Connection::Expired)
            || self.forward.is_some()
            || self.thread.is_some()
            || self.editing.is_some()
            || self.poll_draft.is_some()
            || self
                .media
                .as_ref()
                .is_some_and(|p| p.upload.is_some() || p.recording.is_some() || p.image.is_some())
        {
            return;
        }
        let Some(room) = self.current.as_ref().map(|r| r.id.clone()) else {
            return;
        };
        self.run(
            w,
            cx,
            move || {
                let (file, thumb) = match source {
                    UploadSource::Files(paths) => {
                        let [path] = paths.as_slice() else {
                            return Err(ChatError::Attachment);
                        };
                        let file = PreparedFile::from_path(path)?;
                        let image = file.preview().ok();
                        (file, image)
                    }
                    UploadSource::Clipboard(bytes) => {
                        let file = PreparedFile::from_clipboard(bytes)?;
                        let image = file.preview()?;
                        (file, Some(image))
                    }
                };
                Ok(Preview {
                    room,
                    file: Arc::new(file),
                    image: thumb.map(|data| Arc::new(Image::from_bytes(ImageFormat::Png, data))),
                })
            },
            |v, preview, w, cx| {
                if v.connection != Some(Connection::Expired)
                    && v.current.as_ref().is_some_and(|c| c.id == preview.room)
                {
                    let p = v.media.get_or_insert_with(|| Self::media_panel(w, cx));
                    p.upload = Some(preview);
                    v.focus.focus(w, cx);
                }
            },
        );
    }

    pub(crate) fn confirm_upload(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), Some(c), Some(p)) = (
            self.session.clone(),
            self.current.as_ref(),
            self.media.as_ref().and_then(|p| p.upload.as_ref()),
        ) else {
            return;
        };
        if c.id != p.room || self.connection == Some(Connection::Expired) {
            return;
        }
        let file = p.file.clone();
        let room = p.room.clone();
        self.run(
            w,
            cx,
            move || file.enqueue(&s, &room),
            |view, _, w, cx| {
                view.media = None;
                view.draft.update(cx, |field, cx| field.focus(w, cx));
                view.refresh(w, cx);
            },
        );
    }

    pub(super) fn upload_view(&self, preview: &Preview, cx: &Context<Self>) -> Div {
        let title = self
            .current
            .as_ref()
            .map(|c| c.title.clone())
            .unwrap_or_default();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(tone(0xe4eff8))
            .child(
                div()
                    .id("upload-card")
                    .w(px(400.))
                    .max_w_full()
                    .max_h_full()
                    .overflow_y_scroll()
                    .rounded_2xl()
                    .bg(tone(0xffffff))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .p_5()
                    .gap_3()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("Отправить файл", "Send file")),
                    )
                    .child(div().truncate().child(title))
                    .child(
                        div()
                            .text_sm()
                            .text_color(tone(0x567085))
                            .child(preview.room.clone()),
                    )
                    .when_some(preview.image.clone(), |d, image| {
                        d.child(
                            img(image)
                                .w_full()
                                .h(px(230.))
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .child(div().truncate().child(preview.file.name().to_owned()))
                    .child(div().text_sm().text_color(tone(0x567085)).child(format!(
                        "{} {}",
                        preview.file.byte_count(),
                        tr("байт", "bytes")
                    )))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("upload-cancel")
                                    .ghost()
                                    .label(tr("Отмена", "Cancel"))
                                    .on_click(cx.listener(|v, _, w, cx| v.escape(w, cx))),
                            )
                            .child(
                                Button::new("upload-send")
                                    .primary()
                                    .label(tr("Отправить", "Send"))
                                    .on_click(cx.listener(|v, _, w, cx| v.confirm_upload(w, cx))),
                            ),
                    ),
            )
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Arc, Messenger, PreparedFile, Preview};
    use gpui_kit::{TestAppContext, test::TestWindowExt};

    #[test]
    fn upload_cancels_without_touching_the_composer_or_the_source_file() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"draft attachment").unwrap();
        let (view, cx) = app.add_window_view(|w, cx| {
            let mut view = Messenger::new(w, cx);
            view.draft
                .update(cx, |field, cx| field.set_value("unsent", w, cx));
            let mut p = Messenger::media_panel(w, cx);
            p.upload = Some(Preview {
                room: "!room:localhost".into(),
                file: Arc::new(PreparedFile::from_path(file.path()).unwrap()),
                image: None,
            });
            view.media = Some(p);
            view
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("upload-send").is_some());
            w.press("enter", cx);
            assert!(view.read(cx).media.is_some(), "no session or recipient");
            w.press("escape", cx);
            assert!(view.read(cx).media.is_none());
            assert_eq!(view.read(cx).draft.read(cx).value().as_ref(), "unsent");
            assert_eq!(std::fs::read(file.path()).unwrap(), b"draft attachment");
        });
    }
}
