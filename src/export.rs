use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ChatExportFormat {
    Txt,
    Html,
    Json,
}

impl ChatExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Html => "html",
            Self::Json => "json",
        }
    }
}

pub fn sanitize_export_filename(title: &str, ext: &str) -> String {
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
    local_time(ms)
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

pub fn format_chat_export(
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
                    displayed(post)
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
                    displayed(post)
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
                        displayed(post)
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

pub fn local_time(ms: u64) -> Option<jiff::ZonedDateTime> {
    jiff::Timestamp::from_millisecond(ms.try_into().ok()?)
        .ok()
        .map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()))
}

pub fn displayed(post: &Post) -> String {
    if post.spans.is_empty() {
        post.body.clone()
    } else {
        formatting::masked(&post.spans)
    }
}

#[derive(uniffi::Record)]
pub struct ChatExport {
    pub filename: String,
    pub data: Vec<u8>,
}

#[uniffi::export]
impl Session {
    pub fn export_chat(
        &self,
        room_id: String,
        title: String,
        format: ChatExportFormat,
    ) -> Result<ChatExport, ChatError> {
        let room = self.export_room_posts(room_id.clone())?;
        let text = format_chat_export(
            &title,
            &room_id,
            &room.posts,
            &room.names,
            room.has_older,
            format,
        );
        Ok(ChatExport {
            filename: sanitize_export_filename(&title, format.extension()),
            data: text.into_bytes(),
        })
    }
}
