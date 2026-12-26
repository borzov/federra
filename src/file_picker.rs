use super::*;
use std::io::Write;

pub(super) enum UploadSource {
    Files(Vec<std::path::PathBuf>),
    Clipboard(Vec<u8>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChatExportFormat {
    Txt,
    Html,
    Json,
}

impl ChatExportFormat {
    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Html => "html",
            Self::Json => "json",
        }
    }
}

pub(super) fn sanitize_export_filename(title: &str, ext: &str) -> String {
    let mut stem = String::new();
    for ch in title.trim().chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' || ch == ' ' {
            stem.push(ch);
        } else {
            stem.push('_');
        }
        if stem.len() >= 64 {
            break;
        }
    }
    let stem = stem.trim().trim_matches('_');
    let base = if stem.is_empty() { "chat" } else { stem };
    format!("{base}.{ext}")
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn export_timestamp(ms: u64) -> String {
    if ms == 0 {
        return String::new();
    }
    view::local_time(ms)
        .map(|t| t.strftime("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

fn export_sender(sender: &str, names: &HashMap<String, String>) -> String {
    names.get(sender).cloned().unwrap_or_else(|| {
        sender
            .trim_start_matches('@')
            .split(':')
            .next()
            .unwrap_or(sender)
            .to_owned()
    })
}

pub(super) fn format_chat_export(
    title: &str,
    room_id: &str,
    posts: &[Post],
    names: &HashMap<String, String>,
    has_older: bool,
    format: ChatExportFormat,
) -> String {
    match format {
        ChatExportFormat::Txt => {
            let mut out = format!("{title} ({room_id})\n{}\n", "=".repeat(40));
            if has_older {
                out.push_str(
                    "[Note: Contains locally cached messages. Load older history in chat to include earlier messages.]\n",
                );
            }
            out.push('\n');
            for post in posts {
                let ts = export_timestamp(post.timestamp);
                let sender = export_sender(&post.sender, names);
                let body = if post.undecrypted {
                    tr::could_not_decrypt_message().to_owned()
                } else {
                    crate::rich_text::displayed(post)
                };
                out.push_str(&format!("[{ts}] {sender}: {body}"));
                if let Some(file) = &post.filename {
                    out.push_str(&format!(" [file: {file}]"));
                }
                if post.edited {
                    out.push_str(" (edited)");
                }
                out.push('\n');
            }
            out
        }
        ChatExportFormat::Html => {
            let esc_title = escape_html(title);
            let esc_room = escape_html(room_id);
            let partial_note = if has_older {
                " · partial local cache (load older messages in chat for full history)"
            } else {
                ""
            };
            let mut out = format!(
                "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{esc_title}</title>\n<style>body{{font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;max-width:760px;margin:24px auto;padding:0 16px;background:#f7f7f8;color:#18191c}}h1{{font-size:20px;margin-bottom:4px}}.meta{{color:#62758c;font-size:12px;margin-bottom:20px}}.msg{{background:#fff;border:1px solid #e6ecf2;border-radius:10px;padding:10px 14px;margin-bottom:10px}}.hdr{{display:flex;justify-content:space-between;font-size:12px;color:#62758c;margin-bottom:4px}}.sender{{font-weight:600;color:#146fc8}}.body{{white-space:pre-wrap;word-break:break-word;font-size:14px;line-height:1.45}}.file{{font-size:12px;color:#62758c;margin-top:4px}}@media(prefers-color-scheme:dark){{body{{background:#191c22;color:#f4f5f6}}.meta,.hdr,.file{{color:#b8bec9}}.msg{{background:#292a30;border-color:#35485d}}.sender{{color:#8dd2ff}}}}</style>\n</head>\n<body>\n<h1>{esc_title}</h1>\n<div class=\"meta\">{esc_room}{partial_note}</div>\n"
            );
            for post in posts {
                let ts = escape_html(&export_timestamp(post.timestamp));
                let sender = escape_html(&export_sender(&post.sender, names));
                let body = escape_html(&if post.undecrypted {
                    tr::could_not_decrypt_message().to_owned()
                } else {
                    crate::rich_text::displayed(post)
                });
                let edited = if post.edited { " · edited" } else { "" };
                out.push_str(&format!(
                    "<div class=\"msg\"><div class=\"hdr\"><span class=\"sender\">{sender}</span><span>{ts}{edited}</span></div><div class=\"body\">{body}</div>"
                ));
                if let Some(file) = &post.filename {
                    out.push_str(&format!(
                        "<div class=\"file\">📎 {}</div>",
                        escape_html(file)
                    ));
                }
                out.push_str("</div>\n");
            }
            out.push_str("</body>\n</html>\n");
            out
        }
        ChatExportFormat::Json => {
            let messages: Vec<_> = posts
                .iter()
                .map(|post| {
                    let body = if post.undecrypted {
                        tr::could_not_decrypt_message().to_owned()
                    } else {
                        crate::rich_text::displayed(post)
                    };
                    serde_json::json!({
                        "event_id": post.id,
                        "sender": post.sender,
                        "sender_name": export_sender(&post.sender, names),
                        "timestamp_ms": post.timestamp,
                        "timestamp": export_timestamp(post.timestamp),
                        "body": body,
                        "edited": post.edited,
                        "reply_to": post.reply_to,
                        "filename": post.filename,
                    })
                })
                .collect();
            let payload = serde_json::json!({
                "room_id": room_id,
                "title": title,
                "complete_history": !has_older,
                "exported_messages": messages.len(),
                "messages": messages,
            });
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".into())
        }
    }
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
                        let content = format_chat_export(
                            &title, &room_id, &posts, &names, has_older, format,
                        );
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
