use super::*;
use std::io::Write;

pub(super) enum UploadSource {
    Files(Vec<std::path::PathBuf>),
    Clipboard(Vec<u8>),
}

impl Messenger {
    pub(super) fn pick_file(&mut self, sticker: bool, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(session), Some(chat)) = (self.session.clone(), &self.current) else {
            return;
        };
        if self.busy || self.connection == Some(Connection::Expired) {
            return;
        }
        let room = chat.id.clone();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: !sticker,
            prompt: Some(
                if sticker {
                    crate::tr("Отправить стикер", "Send sticker")
                } else {
                    crate::tr("Выбрать файлы", "Choose files")
                }
                .into(),
            ),
        });
        cx.spawn_in(w, async move |this, cx| {
            let path = picker.await;
            let _ = this.update_in(cx, |v, w, cx| {
                if !v.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, &session))
                    || v.current.as_ref().map(|r| &r.id) != Some(&room)
                    || v.connection == Some(Connection::Expired)
                {
                    return;
                }
                let paths = match path {
                    Ok(Ok(Some(paths))) => paths,
                    Ok(Ok(None)) => return,
                    _ => {
                        v.error = Some(ChatError::Attachment);
                        cx.notify();
                        return;
                    }
                };
                if !sticker {
                    v.prepare_upload(UploadSource::Files(paths), w, cx);
                    return;
                }
                v.run(
                    w,
                    cx,
                    move || {
                        let path = paths
                            .first()
                            .and_then(|p| p.to_str())
                            .ok_or(ChatError::Attachment)?;
                        session.enqueue_sticker(room, path.to_owned())
                    },
                    |v, _, w, cx| {
                        v.media = None;
                        v.refresh(w, cx)
                    },
                );
            });
        })
        .detach();
    }

    pub(super) fn export_file(
        &mut self,
        event: String,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(session), Some(chat)) = (self.session.clone(), &self.current) else {
            return;
        };
        if self.busy {
            return;
        }
        let room = chat.id.clone();
        let Some(dir) = dirs::download_dir().or_else(dirs::home_dir) else {
            return;
        };
        let picker = cx.prompt_for_new_path(&dir, Some(name));
        cx.spawn_in(w, async move |this, cx| {
            let path = picker.await;
            let _ = this.update_in(cx, |v, w, cx| {
                if !v.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, &session))
                    || v.connection == Some(Connection::Expired)
                {
                    return;
                }
                let path = match path {
                    Ok(Ok(Some(path))) => path,
                    Ok(Ok(None)) => return,
                    _ => {
                        v.error = Some(ChatError::Attachment);
                        cx.notify();
                        return;
                    }
                };
                if v.busy {
                    return;
                }
                let request = element_native::Transfer::new();
                v.transfer = Some(request.clone());
                v.run(
                    w,
                    cx,
                    move || {
                        let bytes = request.download(session, room, event, false)?;
                        let mut file =
                            std::fs::File::create_new(&path).map_err(|_| ChatError::Attachment)?;
                        if file.write_all(&bytes).is_err() {
                            drop(file);
                            let _ = std::fs::remove_file(path);
                            return Err(ChatError::Attachment);
                        }
                        Ok(path)
                    },
                    |_, path, _, cx| cx.reveal_path(&path),
                );
            });
        })
        .detach();
    }
}
