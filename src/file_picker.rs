use super::*;
use std::io::Write;

pub(super) enum UploadSource {
    Files(Vec<std::path::PathBuf>),
    Clipboard(Vec<u8>),
}

pub(super) use element_native::export::{
    ChatExportFormat, format_chat_export, sanitize_export_filename,
};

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
        if self.busy || self.inline_recording() || self.connection == Some(Connection::Expired) {
            return;
        }
        let room = chat.id.clone();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: !sticker,
            prompt: Some(
                if sticker {
                    crate::tr::send_sticker()
                } else {
                    crate::tr::choose_files()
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

    pub(super) fn export_chat_history(
        &mut self,
        format: ChatExportFormat,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.current.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        let Some(dir) = dirs::download_dir().or_else(dirs::home_dir) else {
            return;
        };
        let suggested = sanitize_export_filename(&chat.title, format.extension());
        let session = self.session.clone();
        let fallback_posts = self.posts.clone();
        let fallback_names = self.people.names.clone();
        let fallback_older = self.older;
        let title = chat.title.clone();
        let room_id = chat.id.clone();
        let picker = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn_in(w, async move |this, cx| {
            let path = picker.await;
            let _ = this.update_in(cx, |v, w, cx| {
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
                v.run(
                    w,
                    cx,
                    move || {
                        let (posts, names, has_older) = match session
                            .as_ref()
                            .and_then(|s| s.export_room_posts(room_id.clone()).ok())
                        {
                            Some(full) => (full.posts, full.names, full.has_older),
                            None => (fallback_posts, fallback_names, fallback_older),
                        };
                        let content =
                            format_chat_export(&title, &room_id, &posts, &names, has_older, format);
                        let mut file =
                            std::fs::File::create(&path).map_err(|_| ChatError::Attachment)?;
                        file.write_all(content.as_bytes())
                            .map_err(|_| ChatError::Attachment)?;
                        Ok(path)
                    },
                    |v, path, _, cx| {
                        cx.reveal_path(&path);
                        v.mark_copied("toast-export", cx);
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
            self.error = Some(ChatError::SaveFile);
            cx.notify();
            return;
        };
        let epoch = self.account_epoch;
        let picker = cx.prompt_for_new_path(&dir, Some(name));
        cx.spawn_in(w, async move |this, cx| {
            let path = picker.await;
            let _ = this.update_in(cx, |v, w, cx| {
                if v.account_epoch != epoch
                    || !v.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, &session))
                    || v.connection == Some(Connection::Expired)
                    || v.privacy.locked
                    || v.current.as_ref().map(|c| &c.id) != Some(&room)
                {
                    return;
                }
                let path = match path {
                    Ok(Ok(Some(path))) => path,
                    Ok(Ok(None)) => return,
                    _ => {
                        v.error = Some(ChatError::SaveFile);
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
                    move || request.download(session, room, event, false),
                    move |v, bytes, w, cx| {
                        if v.privacy.locked {
                            return;
                        }
                        let generation = v.privacy.generation;
                        v.run(
                            w,
                            cx,
                            move || element_native::save_download(&path, &bytes),
                            move |v, path, _, cx| {
                                if !v.privacy.locked && v.privacy.generation == generation {
                                    cx.reveal_path(&path);
                                }
                            },
                        );
                    },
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

    #[test]
    fn chat_export_formats_txt_html_and_json_safely() {
        let mut names = std::collections::HashMap::new();
        names.insert("@alice:example.org".into(), "Alice <Admin>".into());
        let post = crate::Post {
            id: "$e1".into(),
            sender: "@alice:example.org".into(),
            body: "Hello <script>alert(1)</script> & \"friends\"".into(),
            timestamp: 1_700_000_000_000,
            mine: false,
            seen: false,
            edited: true,
            editable: false,
            forwardable: true,
            system: None,
            undecrypted: false,
            protection: element_native::MessageProtection::Verified,
            reply_to: None,
            thread_root: None,
            thread_replies: 0,
            thread_unread: 0,
            pinned: false,
            media: None,
            filename: Some("report <1>.pdf".into()),
            file_size: Some(42),
            duration_ms: None,
            coordinates: None,
            poll: None,
            reactions: Vec::new(),
            spans: Vec::new(),
            mentions_me: false,
            readers: Vec::new(),
            reader_count: 0,
            activity_count: 0,
        };
        let txt = super::format_chat_export(
            "Team / Chat",
            "!room:example.org",
            std::slice::from_ref(&post),
            &names,
            true,
            super::ChatExportFormat::Txt,
        );
        assert!(txt.contains("Alice <Admin>: Hello <script>"));
        assert!(txt.contains("[file: report <1>.pdf]"));
        assert!(txt.contains("(edited)"));
        assert!(txt.contains("locally cached messages"));

        let html = super::format_chat_export(
            "Team <1>",
            "!room:example.org",
            std::slice::from_ref(&post),
            &names,
            false,
            super::ChatExportFormat::Html,
        );
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;friends&quot;"));
        assert!(html.contains("Alice &lt;Admin&gt;"));
        assert!(html.contains("report &lt;1&gt;.pdf"));

        let json_str = super::format_chat_export(
            "Team",
            "!room:example.org",
            &[post],
            &names,
            false,
            super::ChatExportFormat::Json,
        );
        let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(parsed["room_id"], "!room:example.org");
        assert_eq!(parsed["complete_history"], true);
        assert_eq!(parsed["exported_messages"], 1);
        assert_eq!(parsed["messages"][0]["event_id"], "$e1");
        assert_eq!(parsed["messages"][0]["edited"], true);
        assert_eq!(
            super::sanitize_export_filename("Team / Chat: 2026!", "html"),
            "Team _ Chat_ 2026.html"
        );
    }
}
