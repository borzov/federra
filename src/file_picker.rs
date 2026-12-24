use super::*;
use std::io::Write;

pub(super) enum UploadSource {
    Files(Vec<std::path::PathBuf>),
    Clipboard(Vec<u8>),
}

pub(super) fn pasted_media(cx: &App) -> Option<UploadSource> {
    if let Some(item) = cx.read_from_clipboard()
        && let Some(source) = media_source(item.into_entries())
    {
        return Some(source);
    }
    // macOS may advertise both the original image and its URL. GPUI returns text first.
    #[cfg(target_os = "macos")]
    {
        native_image(&objc2_app_kit::NSPasteboard::generalPasteboard())
    }
    #[cfg(not(target_os = "macos"))]
    None
}

#[cfg(target_os = "macos")]
fn native_image(board: &objc2_app_kit::NSPasteboard) -> Option<UploadSource> {
    use objc2_foundation::NSString;

    for kind in [
        "com.compuserve.gif",
        "public.png",
        "public.jpeg",
        "org.webmproject.webp",
        "public.tiff",
    ] {
        if let Some(data) = board.dataForType(&NSString::from_str(kind)) {
            return Some(UploadSource::Clipboard(data.to_vec()));
        }
    }
    None
}

fn media_source(entries: impl Iterator<Item = ClipboardEntry>) -> Option<UploadSource> {
    let mut image = None;
    for entry in entries {
        match entry {
            ClipboardEntry::ExternalPaths(paths) if !paths.0.is_empty() => {
                return Some(UploadSource::Files(paths.0.into_vec()));
            }
            ClipboardEntry::Image(i) => image = Some(UploadSource::Clipboard(i.bytes)),
            _ => {}
        }
    }
    image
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
                    Ok(Ok(None)) => return v.focus_composer(w, cx),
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

#[cfg(test)]
mod paste_tests {
    use super::{ClipboardEntry, ClipboardItem, ExternalPaths, UploadSource};
    #[test]
    fn prefer_files_to_clipboard_text_but_never_fetch_a_plain_link() {
        let url = "https://example.org/picture.jpg";
        let entries = || ClipboardItem::new_string(url.into()).into_entries();
        assert!(super::media_source(entries()).is_none());
        let path = std::path::PathBuf::from("/tmp/photo.png");
        let files = ClipboardEntry::ExternalPaths(ExternalPaths(vec![path.clone()].into()));
        let result = super::media_source(entries().chain([files]));
        assert!(matches!(result,Some(UploadSource::Files(paths)) if paths==[path]));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_image_with_url_uses_image_data() {
        use objc2_foundation::{NSData, NSString};
        let board = objc2_app_kit::NSPasteboard::pasteboardWithUniqueName();
        assert!(board.setString_forType(
            &NSString::from_str("https://example.org/i.png"),
            &NSString::from_str("public.utf8-plain-text")
        ));
        assert!(super::native_image(&board).is_none());
        assert!(board.setData_forType(
            Some(&NSData::with_bytes(b"image")),
            &NSString::from_str("public.png")
        ));
        assert!(
            matches!(super::native_image(&board), Some(UploadSource::Clipboard(bytes)) if bytes == b"image")
        );
        board.clearContents();
    }
}
