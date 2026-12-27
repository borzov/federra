use super::*;
use crate::file_picker::UploadSource;
use element_native::PreparedFile;

pub(crate) struct Preview {
    room: String,
    pub(crate) files: Vec<(Arc<PreparedFile>, Entity<TextareaState>)>,
    image: Option<Arc<Image>>,
}

fn prepare_files(
    paths: &[std::path::PathBuf],
    limit: Option<u64>,
) -> Result<Vec<Arc<PreparedFile>>, ChatError> {
    let count = paths.len() as u64;
    element_native::check_attachment_batch(count, 0)?;
    let mut total = 0u64;
    paths
        .iter()
        .map(|path| {
            let size = path
                .symlink_metadata()
                .map_err(|_| ChatError::Attachment)?
                .len();
            if let Some(limit) = limit
                && size > limit
            {
                return Err(ChatError::UploadSize { limit });
            }
            if count > 1 {
                element_native::check_attachment_batch(count, total.saturating_add(size))?;
            }
            let file = PreparedFile::from_path(path)?;
            total += file.size();
            element_native::check_attachment_batch(count, total)?;
            Ok(Arc::new(file))
        })
        .collect()
}

fn enqueue_batch<T>(
    files: &mut Vec<T>,
    mut enqueue: impl FnMut(&T) -> Result<(), ChatError>,
) -> Result<(), ChatError> {
    while let Some(file) = files.first() {
        enqueue(file)?;
        files.remove(0);
    }
    Ok(())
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
        let Some(session) = self.session.clone() else {
            return;
        };
        self.run(
            w,
            cx,
            move || {
                let limit = session.upload_limit();
                let (files, thumb) = match source {
                    UploadSource::Files(paths) => {
                        let files = prepare_files(&paths, limit)?;
                        let image = if files.len() == 1 {
                            files[0].preview().ok()
                        } else {
                            None
                        };
                        (files, image)
                    }
                    UploadSource::Clipboard(bytes) => {
                        let file = PreparedFile::from_clipboard(bytes)?;
                        let image = file.preview()?;
                        (vec![Arc::new(file)], Some(image))
                    }
                };
                if let Some(limit) = limit
                    && files.iter().any(|file| file.size() > limit)
                {
                    return Err(ChatError::UploadSize { limit });
                }
                Ok((room, files, thumb))
            },
            |v, (room, files, thumb), w, cx| {
                if v.connection != Some(Connection::Expired)
                    && v.current.as_ref().is_some_and(|c| c.id == room)
                {
                    let p = v.media.get_or_insert_with(|| Self::media_panel(w, cx));
                    let files = files
                        .into_iter()
                        .map(|file| {
                            let field =
                                cx.new(|cx| Self::message_input(w, cx).placeholder(tr::caption()));
                            Self::watch_format(&field, cx);
                            cx.subscribe_in(&field, w, |v, input, event: &InputEvent, w, cx| {
                                if matches!(event, InputEvent::Change) {
                                    v.sync_format(input, w, cx);
                                }
                            })
                            .detach();
                            (file, field)
                        })
                        .collect();
                    p.upload = Some(Preview {
                        room,
                        files,
                        image: thumb
                            .map(|data| Arc::new(Image::from_bytes(ImageFormat::Png, data))),
                    });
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
        let mut files: Vec<_> = p
            .files
            .iter()
            .map(|(file, field)| {
                (
                    file.clone(),
                    field.read(cx).value().to_string(),
                    self.format_html(field, cx),
                )
            })
            .collect();
        let room = p.room.clone();
        self.run(
            w,
            cx,
            move || {
                let result = enqueue_batch(&mut files, |(file, caption, html)| {
                    file.enqueue_rich(&s, &room, caption, html.clone())
                        .map(|_| ())
                });
                Ok((files.len(), result))
            },
            |view, (remaining, result), w, cx| {
                if let Err(error) = result {
                    if let Some(p) = view.media.as_mut().and_then(|p| p.upload.as_mut()) {
                        p.files.drain(..p.files.len() - remaining);
                    }
                    view.error = Some(error);
                    return;
                }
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
                    .rounded(px(14.))
                    .border_1()
                    .border_color(appearance::surface_border())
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
                            .child(tr::attachments(preview.files.len())),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(tone(0x567085))
                            .truncate()
                            .child(title),
                    )
                    .when_some(preview.image.clone(), |d, image| {
                        d.child(
                            div()
                                .rounded_lg()
                                .overflow_hidden()
                                .border_1()
                                .border_color(appearance::media_outline())
                                .child(
                                    img(image)
                                        .w_full()
                                        .h(px(230.))
                                        .object_fit(ObjectFit::Contain),
                                ),
                        )
                    })
                    .children(preview.files.iter().map(|(file, caption)| {
                        let bytes = file.byte_count();
                        let size_text = if bytes >= 1024 * 1024 {
                            format!("{:.1} MB", bytes as f64 / (1024. * 1024.))
                        } else if bytes >= 1024 {
                            format!("{:.1} KB", bytes as f64 / 1024.)
                        } else {
                            format!("{bytes} {}", tr::bytes())
                        };
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(file.name().to_owned()),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_sm()
                                            .text_color(tone(0x567085))
                                            .child(size_text),
                                    ),
                            )
                            .child(
                                format_ui::field(caption, cx)
                                    .aria_label(tr::caption_for(file.name())),
                            )
                    }))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("upload-cancel")
                                    .ghost()
                                    .label(tr::cancel())
                                    .on_click(cx.listener(|v, _, w, cx| v.escape(w, cx))),
                            )
                            .child(
                                Button::new("upload-send")
                                    .primary()
                                    .label(tr::send())
                                    .on_click(cx.listener(|v, _, w, cx| v.confirm_upload(w, cx))),
                            ),
                    ),
            )
    }
}

#[cfg(all(test, feature = "desktop-tests"))]
mod tests {
    use super::{Arc, Messenger, PreparedFile, Preview};
    use gpui_kit::{AppContext, TestAppContext, test::TestWindowExt};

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
                files: vec![(
                    Arc::new(PreparedFile::from_path(file.path()).unwrap()),
                    cx.new(|cx| super::TextareaState::new(w, cx)),
                )],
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

#[cfg(test)]
mod batch_tests {
    use super::{ChatError, enqueue_batch, prepare_files};
    #[test]
    fn batch_keeps_order_and_retries_only_unsent_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths = ["b.txt", "a.txt"].map(|name| dir.path().join(name));
        for path in &paths {
            std::fs::write(path, b"x").unwrap();
        }
        assert!(matches!(
            prepare_files(&paths, Some(0)),
            Err(ChatError::UploadSize { limit: 0 })
        ));
        let mut files = prepare_files(&paths, Some(1)).unwrap();
        assert_eq!(files[0].name(), "b.txt");
        assert!(
            enqueue_batch(&mut files, |file| if file.name() == "a.txt" {
                Err(ChatError::Attachment)
            } else {
                Ok(())
            })
            .is_err()
        );
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name(), "a.txt");
        enqueue_batch(&mut files, |_| Ok(())).unwrap();
        assert!(files.is_empty());
        assert!(prepare_files(&[], None).is_err());
        assert!(prepare_files(&vec![paths[0].clone(); 11], None).is_err());
    }
}
