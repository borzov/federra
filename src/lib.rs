//! Shared Matrix client. Call blocking operations on a worker thread.
#![forbid(unsafe_code)]

mod language;
pub mod localize;
pub use language::{desktop_language, initialize_language, tr};
mod verification;
pub use verification::{CheckAnswer, CheckMode, CheckState, ContactRequest, DeviceCheck};
mod backup;
pub use backup::BackupDraft;
mod drafts;
mod edits;
pub mod export;
pub use edits::{EditVersion, EventInspection};
pub use edits::{MessageProtection, message_warning};
pub use export::ChatExportFormat;
mod mentions;
pub use mentions::{InviteContact, MentionOption, complete_mention, mention_query};
mod archive;
mod search_index;
pub use search_index::{HistoryQuery, HistorySearch, SearchHit, SearchIndex, ServerPage};
pub mod compose;
pub mod formatting;
mod polls;
pub use archive::ArchiveHit;
pub use formatting::TextSpan;
pub use polls::{Poll, PollChoice};
mod pins;
pub use pins::PinnedPosts;
mod reactions;
mod receipts;
pub use reactions::{Reaction, emoji_choices, reaction_choices};
pub use receipts::ReadVisibility;
mod files;
pub use files::{PreparedFile, check_attachment_batch, save_download};
mod audio;
pub use audio::{decode_opus, encode_wav, opus_to_wav};
mod media;
pub use media::{MediaKind, Transfer, display_photo};
mod forward;
pub use drafts::{SavedDraft, can_submit, submission_matches};
mod devices;
pub use devices::{DeviceChallenge, DeviceInfo};
mod organize;
mod outbox;
mod rooms;
pub use organize::{
    Choice, GroupPermissions, Manage, Management, MemberBadge, Moderation, RoomChange, RoomOptions,
    SpaceCard, SpaceInfo, preview_link, room_confirmation, rule_label,
};
pub use outbox::{PendingMessage, QueueAction};
pub use rooms::{Alerts, room_matches_filter, room_title_matches};
mod notifications;
pub mod screen_lock;
pub mod security;
pub use security::{
    DangerOption, DangerWarning, DangerZoneSettings, LinkInspection, RoomTrust, TrustShield,
    danger_warning, inspect_link, load_danger_zone, sanitize_display_text, save_danger_zone,
    update_danger_zone,
};
mod store;
#[cfg(target_os = "macos")]
pub const SANDBOX_PREVIEW: bool = option_env!("FEDERRA_SANDBOX_PREVIEW").is_some();
pub use store::{cleanup_pending, private_dir};
mod private;
pub use notifications::{
    Delivery, Notice, NoticeAction, NoticeSettings, linked_event, linked_room, linked_target,
    matrix_to_url, notice_matches, protected_delivery,
};
mod calls;
#[cfg(any(
    test,
    all(target_os = "macos", feature = "desktop-tests", debug_assertions)
))]
#[path = "tests/synapse/fixture.rs"]
mod synapse_fixture;

#[cfg(all(target_os = "macos", feature = "desktop-tests", debug_assertions))]
#[doc(hidden)]
pub fn call_lab_session(
    user: &str,
    federated: bool,
    dir: &std::path::Path,
    password: &str,
) -> (Arc<Session>, String) {
    assert!(matches!(user, "native" | "peer" | "third"));
    let port = if user == "peer" && federated {
        18718
    } else {
        18708
    };
    let s = synapse_fixture::device_with_password(port, user, dir, "fixture", None, password);
    synapse_fixture::wait(&s);
    let room = s
        .runtime
        .block_on(
            s.client
                .create_room(ruma::api::client::room::create_room::v3::Request::new()),
        )
        .unwrap();
    (Arc::new(s), room.room_id().to_string())
}
pub use calls::{CallInfo, CallLaunch, CallPhase};
mod sync;
pub use sync::{Connection, SyncFeed};
mod text;
mod threads;
mod timeline;
pub use store::{
    AccountSummary, DeletionChallenge, LocalAccount, LoginTarget, SsoLogin, discover_login,
    forget_local_device, login, park_revoked_account, resume_session, saved_accounts,
    select_account,
};
#[cfg(feature = "desktop")]
pub use store::{DesktopSso, LockedDevice, Profile, desktop_profile};
pub use timeline::ExportedRoom;
pub use timeline::{History, RoomPeople, SystemEvent, Timeline};

use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::{
    Client, Room,
    config::SyncSettings,
    ruma::{
        EventId, RoomId, UserId,
        events::{
            AnySyncMessageLikeEvent, AnySyncTimelineEvent,
            relation::Reply,
            room::message::{Relation, RoomMessageEventContent, SyncRoomMessageEvent},
        },
    },
};
use std::{sync::Arc, time::Duration};
use tokio::runtime::{Handle, Runtime};

pub(crate) fn shared_runtime() -> Result<Handle, ChatError> {
    static RUNTIME: std::sync::OnceLock<Runtime> = std::sync::OnceLock::new();
    if let Some(rt) = RUNTIME.get() {
        return Ok(rt.handle().clone());
    }
    static INIT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(rt) = RUNTIME.get() {
        return Ok(rt.handle().clone());
    }
    let built = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|_| ChatError::Network)?;
    Ok(RUNTIME.get_or_init(|| built).handle().clone())
}

uniffi::setup_scaffolding!();

/// A joined room or a pending invitation. Names may be duplicated, IDs are stable.
#[derive(Clone, uniffi::Record)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub unread: u64,
    pub marked_unread: bool,
    pub mentioned: bool,
    pub invited: bool,
    pub encrypted: bool,
    pub direct: bool,
    pub favourite: bool,
    pub archived: bool,
    pub folders: Vec<String>,
    pub space: bool,
    pub alerts: Alerts,
    pub topic: Option<String>,
    pub preview: Option<String>,
    pub latest_event: Option<String>,
    pub latest: u64,
}

/// Plain content for display without executing event HTML.
#[derive(Clone, PartialEq, uniffi::Record)]
pub struct Post {
    pub system: Option<SystemEvent>,
    pub protection: MessageProtection,
    pub undecrypted: bool,
    pub id: String,
    pub sender: String,
    pub body: String,
    pub mine: bool,
    pub seen: bool,
    pub readers: Vec<String>,
    pub reader_count: u64,
    pub activity_count: u64,
    pub pinned: bool,
    pub edited: bool,
    pub reactions: Vec<Reaction>,
    pub editable: bool,
    pub forwardable: bool,
    pub media: Option<MediaKind>,
    pub duration_ms: Option<u64>,
    pub coordinates: Option<String>,
    pub filename: Option<String>,
    pub file_size: Option<u64>,
    pub timestamp: u64,
    pub reply_to: Option<String>,
    pub thread_root: Option<String>,
    pub thread_replies: u64,
    pub thread_unread: u64,
    pub mentions_me: bool,
    pub spans: Vec<TextSpan>,
    pub poll: Option<Poll>,
}

fn post(event: AnySyncTimelineEvent, me: &UserId) -> Option<Post> {
    let AnySyncTimelineEvent::MessageLike(msg) = &event else {
        return None;
    };
    let mut spans = Vec::new();
    let poll = polls::start(msg);
    let mut mentions_me = false;
    let mut reply_to = None;
    let mut thread_root = None;
    let mut forwardable = false;
    let mut filename = None;
    let mut file_size = None;
    let mut media = None;
    let mut duration_ms = None;
    let mut coordinates = None;
    let body = match msg {
        AnySyncMessageLikeEvent::RoomMessage(SyncRoomMessageEvent::Original(original)) => {
            if matches!(original.content.relates_to, Some(Relation::Replacement(_))) {
                return None;
            }
            forwardable = matches!(
                original.content.msgtype,
                matrix_sdk::ruma::events::room::message::MessageType::Text(_)
            );
            (thread_root, reply_to) = threads::links(&original.content);
            mentions_me = original
                .content
                .mentions
                .as_ref()
                .is_some_and(|m| m.user_ids.contains(me));
            spans = formatting::spans(&original.content.msgtype);
            filename = files::filename(&original.content.msgtype)
                .map(|name| security::sanitize_display_text(&name));
            media = media::kind(&original.content.msgtype);
            use ruma::events::room::message::MessageType;
            file_size = match &original.content.msgtype {
                MessageType::File(m) => m.info.as_ref().and_then(|i| i.size),
                MessageType::Audio(m) => m.info.as_ref().and_then(|i| i.size),
                MessageType::Video(m) => m.info.as_ref().and_then(|i| i.size),
                MessageType::Image(m) => m.info.as_ref().and_then(|i| i.size),
                _ => None,
            }
            .map(u64::from);
            duration_ms = match &original.content.msgtype {
                MessageType::Audio(m) => m.info.as_ref().and_then(|i| i.duration),
                MessageType::Video(m) => m.info.as_ref().and_then(|i| i.duration),
                _ => None,
            }
            .and_then(|d| u64::try_from(d.as_millis()).ok());
            if let ruma::events::room::message::MessageType::Location(loc) =
                &original.content.msgtype
            {
                coordinates = loc
                    .geo_uri
                    .strip_prefix("geo:")
                    .and_then(|s| media::coordinates(s.split(';').next()?).ok());
            }
            match original.content.msgtype {
                MessageType::VerificationRequest(_) => tr::emoji_verification(),
                _ => original.content.body(),
            }
        }
        AnySyncMessageLikeEvent::Sticker(ruma::events::sticker::SyncStickerEvent::Original(
            sticker,
        )) => {
            filename = Some("sticker.png".into());
            media = Some(MediaKind::Sticker);
            &sticker.content.body
        }
        AnySyncMessageLikeEvent::RoomEncrypted(_) if !msg.is_redacted() => {
            crate::tr::could_not_decrypt_message()
        }
        _ if poll.is_some() => &poll.as_ref()?.question,
        _ => return None,
    };
    let undecrypted = matches!(msg, AnySyncMessageLikeEvent::RoomEncrypted(_));
    Some(Post {
        protection: if undecrypted {
            MessageProtection::Undecrypted
        } else {
            MessageProtection::Plain
        },
        undecrypted,
        body: if spans.iter().any(|span| span.spoiler) {
            formatting::masked(&spans)
        } else {
            body.to_owned()
        },
        reply_to,
        thread_root,
        mentions_me,
        spans,
        poll,
        filename,
        file_size,
        media,
        duration_ms,
        coordinates,
        editable: forwardable && msg.sender() == me,
        forwardable,
        ..Post::new(&event, me)
    })
}

impl Post {
    fn new(event: &AnySyncTimelineEvent, me: &UserId) -> Self {
        Self {
            id: event.event_id().to_string(),
            sender: event.sender().to_string(),
            timestamp: event.origin_server_ts().0.into(),
            mine: event.sender() == me,
            system: None,
            body: String::new(),
            protection: MessageProtection::Plain,
            undecrypted: false,
            seen: false,
            readers: Vec::new(),
            reader_count: 0,
            activity_count: 0,
            pinned: false,
            edited: false,
            reactions: Vec::new(),
            editable: false,
            forwardable: false,
            media: None,
            duration_ms: None,
            coordinates: None,
            filename: None,
            file_size: None,
            reply_to: None,
            thread_root: None,
            thread_replies: 0,
            thread_unread: 0,
            mentions_me: false,
            spans: Vec::new(),
            poll: None,
        }
    }

    fn preview_text(&self) -> String {
        let mut preview = String::new();
        let mut after_mention = false;
        let mut append = |text: &str, mention: bool| {
            if !text.is_empty() {
                if (after_mention || mention)
                    && preview.ends_with(char::is_alphanumeric)
                    && text.starts_with(char::is_alphanumeric)
                {
                    preview.push(' ');
                }
                preview.push_str(text);
                after_mention = mention;
            }
        };

        if self.spans.is_empty() {
            let mut body = preview_body(&self.body, self.reply_to.is_some());
            while let Some(end) = body.find("](https://matrix.to/#/") {
                let (head, tail) = body.split_at(end);
                let Some((url, rest)) = tail[2..].split_once(')') else {
                    break;
                };
                if let Some((before, label)) = head.rsplit_once('[')
                    && !label.trim().is_empty()
                    && !label.contains([']', '\n', '\r'])
                    && mention_link(url)
                {
                    append(before, false);
                    append(label, true);
                    body = rest;
                } else {
                    append(head, false);
                    append("](", false);
                    body = &tail[2..];
                }
            }
            append(body, false);
        } else {
            // HTML parsing already removed the reply fallback. Keep nested styles together.
            for spans in self.spans.chunk_by(|a, b| a.link == b.link) {
                append(
                    &formatting::masked(spans),
                    spans[0].link.as_deref().is_some_and(mention_link),
                );
            }
        }
        preview
    }
}

fn mention_link(url: &str) -> bool {
    url.starts_with("https://matrix.to/#/")
        && ruma::MatrixToUri::parse(url).is_ok_and(|uri| {
            matches!(uri.id(), ruma::matrix_uri::MatrixId::User(id) if id.validate_strict().is_ok())
        })
}

// Matrix plain-text replies prepend a quoted fallback for older clients.
fn preview_body(body: &str, reply: bool) -> &str {
    if reply && body.starts_with("> <@") {
        let mut rest = body;
        while rest.starts_with('>') {
            let Some((_, next)) = rest.split_once('\n') else {
                return body;
            };
            rest = next;
        }
        if let Some(answer) = rest
            .strip_prefix("\r\n")
            .or_else(|| rest.strip_prefix('\n'))
            && !answer.trim().is_empty()
        {
            return answer;
        }
    }
    body
}

#[test]
fn preview_skips_only_matrix_reply_quotes_before_truncation() {
    let quoted = format!(
        "> <@alice:example.org> {}\n> second\n\nОтвет",
        "a".repeat(200)
    );
    assert_eq!(preview_body(&quoted, true), "Ответ");
    assert_eq!(preview_body(&quoted, false), quoted);
    assert_eq!(preview_body("> <@a:test> x\r\n\r\nYes", true), "Yes");
    for plain in ["> quote\n\ntext", "> <@a:test> line", "2 > 1"] {
        assert_eq!(preview_body(plain, true), plain);
    }
}

#[test]
fn preview_mention_labels_preserve_punctuation_and_non_mentions() {
    let message = |text: &str| {
        let event = serde_json::from_value(serde_json::json!({
            "type":"m.room.message", "event_id":"$message", "sender":"@a:test", "origin_server_ts":1,
            "content":{"msgtype":"m.text", "body":text}
        })).unwrap();
        post(event, ruma::user_id!("@me:test")).unwrap()
    };
    let link = "[Анна](https://matrix.to/#/@anna:example.org)";
    assert_eq!(
        message("[Анна (QA)](https://matrix.to/#/@anna:test), привет").preview_text(),
        "Анна (QA), привет"
    );
    let mut reply = message(&format!("> <@a:test> quote\n\n{link}давай подпишем"));
    reply.reply_to = Some("$original".into());
    assert_eq!(reply.preview_text(), "Анна давай подпишем");
    assert_eq!(
        message(&format!("{link}, [Zoë](https://matrix.to/#/@z:test).")).preview_text(),
        "Анна, Zoë."
    );
    assert_eq!(
        message(&format!("Привет{link}{link}")).preview_text(),
        "Привет Анна Анна"
    );
    for plain in [
        "https://matrix.to/#/@anna:example.org",
        "[сайт](https://example.org/)",
        "[Анна](https://matrix.to.example/#/@anna:test)",
        "[Анна](https://matrix.to/#/!room:test)",
        "[Анна](https://matrix.to/#/@anna)",
        "[Анна](https://matrix.to/#/@:test)",
        "[Анна](https://matrix.to/#/@anna:test",
    ] {
        assert_eq!(message(plain).preview_text(), plain);
    }
    let mut rich = message(link);
    rich.spans = formatting::from_html(
        "<a href='https://matrix.to/#/@anna:test'><b>Ан</b>на</a>давай <span data-mx-spoiler>secret</span>",
    );
    assert_eq!(rich.preview_text(), "Анна давай ░░░░░░");
    assert_eq!(rich.body, link);
    assert_eq!(
        rich.spans[0].link.as_deref(),
        Some("https://matrix.to/#/@anna:test")
    );
}

/// Insert a standalone Matrix ID without trimming whitespace from the draft.
#[uniffi::export]
pub fn append_mention(mut text: String, sender: String) -> String {
    if !text.is_empty() && !text.ends_with(char::is_whitespace) {
        text.push(' ');
    }
    text.push_str(&sender);
    text.push(' ');
    text
}

/// Errors contain no credentials or server responses.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ChatError {
    #[cfg_attr(
        any(target_os = "macos", target_os = "ios"),
        error("{}", crate::tr::native_call_media())
    )]
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "ios")),
        error("{}", crate::tr::call_unavailable())
    )]
    Call,
    #[error("{}", crate::tr::message_unavailable_in_local_history())]
    Archive,
    #[error("{}", crate::tr::could_not_update_the_poll_check_the())]
    Poll,
    #[error("{}", crate::tr::could_not_open_session_storage_check_access())]
    Storage,
    #[error("{}", crate::tr::session_ended_forget_this_local_session_to())]
    Revoked,
    #[error("{}", crate::tr::you_will_need_to_sign_in_again())]
    Reauthenticate,
    #[error("{}", crate::tr::this_session_is_open_in_another_window())]
    InUse,
    #[error("{}", crate::tr::a_saved_session_already_exists_restore_it())]
    Existing,
    #[error("{}", crate::tr::could_not_save_or_revoke_this_session())]
    Orphaned,
    #[error("{}", crate::tr::check_your_sign_in_details_a_matrix())]
    Credentials,
    #[error("{}", crate::tr::enter_a_domain_or_https_server_url())]
    ServerAddress,
    #[error("{}", crate::tr::could_not_verify_the_matrix_server_check())]
    Discovery,
    #[error("{}", crate::tr::this_server_does_not_support_password_sign())]
    PasswordUnsupported,
    #[error("{}", crate::tr::browser_sign_in_failed_start_again())]
    Sso,
    #[error("{}", crate::tr::the_server_returned_a_different_matrix_id())]
    AccountMismatch,
    #[error("{}", crate::tr::sign_in_failed_check_your_password_and())]
    Login,
    #[error("{}", crate::tr::this_matrix_id_is_taken_choose_another())]
    NameTaken,
    #[error("{}", crate::tr::check_the_username_and_the_server_password())]
    RegistrationInput,
    #[error(
        "{}",
        crate::tr::registration_is_closed_or_requires_unsupported_verification()
    )]
    RegistrationUnsupported,
    #[error("{}", crate::tr::check_the_server_invitation_code())]
    RegistrationToken,
    #[error(
        "{}",
        crate::tr::registration_unconfirmed_try_signing_in_before_creating()
    )]
    Registration,
    #[error("{}", crate::tr::server_unavailable_try_again())]
    Network,
    #[error("{}", crate::tr::space_alias_taken())]
    SpaceAliasTaken,
    #[error("{}", crate::tr::space_directory_denied())]
    SpaceDirectoryDenied,
    #[error("{}", crate::tr::space_uncertain())]
    SpaceUncertain,
    #[error("{}", crate::tr::space_wait(seconds))]
    SpaceRateLimited { seconds: u64 },
    #[error("{}", crate::tr::enter_a_matrix_user_id_room_address())]
    Address,
    #[error("{}", crate::tr::action_failed_check_the_address_and_room())]
    Membership,
    #[error("{}", crate::tr::the_server_denied_access_to_the_room())]
    JoinForbidden,
    #[error("{}", crate::tr::room_unavailable())]
    MissingRoom,
    #[error("{}", crate::tr::could_not_recover_keys_check_your_recovery())]
    Recovery,
    #[error("{}", crate::tr::a_backup_or_key_store_already_exists())]
    BackupExists,
    #[error("{}", crate::tr::setup_incomplete_enter_your_saved_key_to())]
    BackupPending,
    #[error("{}", crate::tr::enter_your_recovery_key_if_you_have())]
    BackupInactive,
    #[error("{}", crate::tr::could_not_confirm_backup_creation_keep_your())]
    BackupSetup,
    #[error("{}", crate::tr::key_upload_unconfirmed_stay_signed_in_and())]
    BackupUpload,
    #[error("{}", crate::tr::enter_a_message())]
    Empty,
    #[error("{}", crate::tr::could_not_send_check_your_connection_and())]
    Send,
    #[error("{}", crate::tr::verify_this_device_or_restore_keys_to())]
    VerifySession,
    #[error("{}", crate::tr::could_not_copy_the_key_securely_write())]
    Clipboard,
    #[error("{}", crate::tr::recipient_identity_changed_verify_again_in_element())]
    VerifyRecipient,
    #[error("{}", crate::tr::ask_the_recipient_to_verify_their_devices())]
    RecipientDevices,
    #[error("{}", crate::tr::could_not_delete_message_check_your_connection())]
    Delete,
    #[error("{}", crate::tr::could_not_edit_message_check_authorship_and())]
    Edit,
    #[error("{}", crate::tr::could_not_update_reaction_check_your_connection())]
    Reaction,
    #[error("{}", crate::tr::could_not_mark_chat_as_read_check())]
    Receipt,
    #[error("{}", crate::tr::could_not_update_pins_check_room_permissions())]
    Pin,
    #[error("{}", crate::tr::thread_unavailable_check_the_original_message_and())]
    Thread,
    #[error("{}", crate::tr::check_the_original_message_and_destination_before())]
    Forward,
    #[error("{}", crate::tr::could_not_open_the_file_or_save())]
    Attachment,
    #[error("{}", crate::tr::could_not_save_file())]
    SaveFile,
    #[error("{}", crate::tr::could_not_download_file())]
    Download,
    #[error("{} (HTTP {status})", crate::tr::could_not_download_file())]
    DownloadHttp { status: u16 },
    #[error("{}", crate::tr::attachment_exceeds_25_mib())]
    AttachmentSize,
    #[error("{}", crate::tr::server_upload_limit(limit))]
    UploadSize { limit: u64 },
    #[error("{}", crate::tr::select_up_to_10_files())]
    AttachmentBatch,
    #[error("{}", crate::tr::enter_latitude_from_90_to_90_and())]
    Coordinates,
    #[error("{}", crate::tr::check_microphone_access_and_record_again())]
    Microphone,
    #[error("{}", crate::tr::download_canceled())]
    Cancelled,
    #[error(
        "{}",
        crate::tr::could_not_enable_notifications_check_system_settings()
    )]
    Notifications,
    #[error("{}", crate::tr::to_sign_out_here_choose_sign_out())]
    CurrentDevice,
    #[error(
        "{}",
        crate::tr::session_termination_unconfirmed_refresh_the_device_list()
    )]
    Revoke,
    #[error("{}", crate::tr::this_server_requires_a_verification_method_that())]
    UnsupportedAuth,
    #[error("{}", crate::tr::deletion_unconfirmed())]
    Deactivation,
    #[error("{}", crate::tr::deletion_cleanup_failed())]
    DeactivationCleanup,
    #[error("{}", crate::tr::the_server_rejected_the_password_check_it())]
    DevicePassword,
    #[error("{}", crate::tr::could_not_start_verification_make_sure_both())]
    Verification,
    #[error("{}", crate::tr::voice_download_error())]
    VoiceDownload,
    #[error("{}", crate::tr::voice_format_error())]
    VoiceFormat,
    #[error("{}", crate::tr::voice_output_error())]
    VoiceOutput,
}

#[uniffi::export]
pub fn error_message(error: ChatError) -> String {
    error.to_string()
}

/// One persistent Matrix device.
#[derive(uniffi::Object)]
pub struct Session {
    drafts: std::sync::OnceLock<drafts::Writer>,
    feed: sync::FeedSlot,
    client: Client,
    runtime: Handle,
    store: store::Store,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(feed) = self.feed.get() {
            if Handle::try_current().is_ok() {
                feed.abort();
            } else {
                self.runtime.block_on(feed.stop());
            }
        }
    }
}

impl Session {
    fn room(&self, id: &str) -> Result<Room, ChatError> {
        let id = RoomId::parse(id).map_err(|_| ChatError::MissingRoom)?;
        self.client.get_room(&id).ok_or(ChatError::MissingRoom)
    }

    pub(crate) fn invalidate_room(&self, id: &str) {
        if let Some(feed) = self.feed.get() {
            feed.invalidate_room(id);
        }
    }
}

#[uniffi::export]
impl Session {
    /// Read room metadata from the SDK without requiring network access.
    pub fn cached_chats(&self) -> Result<Vec<Chat>, ChatError> {
        self.runtime.block_on(async {
            let mut rooms = self.client.joined_rooms();
            rooms.extend(self.client.invited_rooms());
            let me = self.client.user_id().ok_or(ChatError::Login)?;
            let feed = self.feed.get();
            let blocked = organize::blocked_users(&self.client);
            let mut result = Vec::with_capacity(rooms.len());
            let mut to_load = Vec::new();
            let mut live_ids = feed
                .as_ref()
                .map(|_| std::collections::HashSet::with_capacity(rooms.len()));
            for room in &rooms {
                let id = room.room_id().to_string();
                let invited = room.state() == matrix_sdk::RoomState::Invited;
                if let Some(set) = &mut live_ids {
                    set.insert(id.clone());
                }
                let Some(feed) = &feed else {
                    to_load.push((room, None));
                    continue;
                };
                let mut cache = feed.room_cache.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(meta) = cache.get(&id, invited).cloned() {
                    drop(cache);
                    result.push(Chat {
                        space: room.is_space(),
                        archived: meta.archived,
                        folders: meta.folders,
                        id,
                        title: meta.title,
                        unread: room.unread_notification_counts().notification_count,
                        marked_unread: room.is_marked_unread(),
                        mentioned: room.num_unread_mentions() > 0
                            || room.unread_notification_counts().highlight_count > 0,
                        encrypted: room.encryption_state().is_encrypted(),
                        invited,
                        direct: room.direct_targets_length() > 0,
                        favourite: room.is_favourite(),
                        alerts: meta.alerts,
                        topic: room.topic(),
                        latest_event: meta.latest_event,
                        latest: meta.latest,
                        preview: meta.preview,
                    });
                } else {
                    to_load.push((room, Some(cache.reserve(id))));
                }
            }
            if let (Some(feed), Some(live)) = (&feed, live_ids) {
                feed.room_cache
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .retain_rooms(&live);
            }
            if !to_load.is_empty() {
                let settings = self.client.notification_settings().await;
                let load = async |room: &Room| {
                    let id = room.room_id().to_string();
                    let invited = room.state() == matrix_sdk::RoomState::Invited;
                    let title = security::sanitize_display_text(
                        &room
                            .display_name()
                            .await
                            .map(|name| name.to_string())
                            .unwrap_or_else(|_| id.clone()),
                    );
                    let mut latest_call = None;
                    let preview = if room.state() == matrix_sdk::RoomState::Joined
                        && let Some(cache) = self.client.event_cache()
                        && let Ok((events, _)) = cache.room(room.room_id()).await
                    {
                        let mut edits = edits::Edits::new(&blocked);
                        events
                            .rfind_map_event_in_memory_by(|event| {
                                let item = edits::CachedEvent::read(
                                    event,
                                    room.encryption_state().is_encrypted(),
                                )?;
                                if latest_call.is_none()
                                    && !edits.blocked(item.event.sender())
                                    && timeline::call_receipt(&item.event, me)
                                {
                                    latest_call = Some(item.event.event_id().to_string());
                                }
                                edits.cached(item, me)
                            })
                            .await
                            .ok()
                            .flatten()
                    } else {
                        None
                    };
                    let tags = room
                        .tags()
                        .await
                        .map_err(|_| ChatError::Storage)?
                        .unwrap_or_default();
                    let archived = tags.keys().any(|t| t.as_ref() == organize::ARCHIVE);
                    let folders: Vec<String> = tags
                        .keys()
                        .filter_map(|t| {
                            t.as_ref().strip_prefix(organize::PREFIX).map(str::to_owned)
                        })
                        .collect();
                    let alerts: Alerts = settings
                        .get_user_defined_room_notification_mode(room.room_id())
                        .await
                        .into();
                    let latest = preview.as_ref().map(|p| p.timestamp).unwrap_or_default();
                    let latest_event =
                        latest_call.or_else(|| preview.as_ref().map(|p| p.id.clone()));
                    let preview_text: Option<String> = preview.map(|p| {
                        p.protection
                            .chat_preview(&p.preview_text())
                            .chars()
                            .take(140)
                            .collect()
                    });
                    // Named spaces may lack a summary count. Read local membership on
                    // cache misses, never in the sidebar's synchronous render path.
                    let space_members = if room.is_space()
                        && !invited
                        && room.joined_members_count() == 0
                        && room.are_members_synced()
                    {
                        self.client
                            .state_store()
                            .get_user_ids(room.room_id(), matrix_sdk::RoomMemberships::JOIN)
                            .await
                            .map_or(0, |ids| ids.len() as u64)
                    } else {
                        0
                    };
                    let meta = sync::CachedRoomMeta {
                        invited,
                        space_members,
                        title: title.clone(),
                        archived,
                        folders: folders.clone(),
                        alerts,
                        preview: preview_text.clone(),
                        latest_event: latest_event.clone(),
                        latest,
                    };
                    let chat = Chat {
                        space: room.is_space(),
                        archived,
                        folders,
                        id,
                        title,
                        unread: room.unread_notification_counts().notification_count,
                        marked_unread: room.is_marked_unread(),
                        mentioned: room.num_unread_mentions() > 0
                            || room.unread_notification_counts().highlight_count > 0,
                        encrypted: room.encryption_state().is_encrypted(),
                        invited,
                        direct: room.direct_targets_length() > 0,
                        favourite: room.is_favourite(),
                        alerts,
                        topic: room.topic(),
                        latest,
                        preview: preview_text,
                        latest_event,
                    };
                    Ok::<_, ChatError>((chat, meta))
                };
                let mut loaded = Vec::with_capacity(to_load.len());
                // Bound concurrent SQLite reads and preserve order for equal timestamps.
                let (groups, rest) = to_load.as_chunks::<4>();
                for [(a, _), (b, _), (c, _), (d, _)] in groups {
                    let (a, b, c, d) = tokio::try_join!(load(a), load(b), load(c), load(d))?;
                    loaded.extend([a, b, c, d]);
                }
                for (room, _) in rest {
                    loaded.push(load(room).await?);
                }
                if blocked != organize::blocked_users(&self.client) {
                    return Err(ChatError::Cancelled);
                }
                for ((_, slot), (chat, meta)) in to_load.into_iter().zip(loaded) {
                    if let Some(slot) = slot {
                        let _ = slot.set(meta);
                    }
                    result.push(chat);
                }
            }
            result.sort_by_key(|chat| std::cmp::Reverse(chat.latest));
            Ok(result)
        })
    }

    /// Show the last page in chronological order.
    pub fn history(&self, id: String) -> Result<Vec<Post>, ChatError> {
        Ok(self
            .runtime
            .block_on(timeline::read(
                &self.client,
                &id,
                timeline::PAGE,
                false,
                None,
                &mut Default::default(),
            ))?
            .posts)
    }

    /// The active Matrix user and device, for checking a restored session.
    pub fn device_label(&self) -> String {
        self.client
            .session_meta()
            .map(|m| format!("{} · {}", m.user_id, m.device_id))
            .unwrap_or_default()
    }

    /// The SDK handles transaction IDs and room encryption.
    pub fn send(&self, id: String, body: String) -> Result<(), ChatError> {
        self.send_message(id, body, None)
    }

    /// Send a Matrix rich reply without putting a quoted copy of the message on the wire.
    pub fn send_message(
        &self,
        id: String,
        body: String,
        reply_to: Option<String>,
    ) -> Result<(), ChatError> {
        let content = outbox::content(body, reply_to)?;
        self.runtime.block_on(async {
            self.room(&id)?
                .send(content)
                .await
                .map_err(|error| outbox::send_error(&matrix_sdk::QueueWedgeError::from(&error)))?;
            Ok(())
        })
    }

    /// Only redact a known message sent by this account, even for room moderators.
    pub fn delete_message(&self, id: String, event_id: String) -> Result<(), ChatError> {
        let target = EventId::parse(event_id).map_err(|_| ChatError::Delete)?;
        let room = self.room(&id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        self.runtime.block_on(async {
            let (cache, _guard) = self
                .client
                .event_cache()
                .ok_or(ChatError::Storage)?
                .room(room.room_id())
                .await
                .map_err(|_| ChatError::Storage)?;
            let event = cache
                .find_event(&target)
                .await
                .map_err(|_| ChatError::Storage)?
                .ok_or(ChatError::Delete)?;
            let message = post(
                event.raw().deserialize().map_err(|_| ChatError::Delete)?,
                me,
            )
            .ok_or(ChatError::Delete)?;
            if !message.mine {
                return Err(ChatError::Delete);
            }
            room.redact(&target, None, None)
                .await
                .map_err(|_| ChatError::Delete)?;
            Ok(())
        })
    }

    /// Invalidate this device on the server before discarding the session.
    pub fn logout(&self) -> Result<(), ChatError> {
        if let Some(feed) = self.feed.get() {
            self.runtime.block_on(feed.stop_call());
        }
        self.runtime
            .block_on(notifications::unregister_on_logout(&self.records()))?;
        let result = self.runtime.block_on(self.client.logout());
        if let Err(e) = result
            && !matches!(e, matrix_sdk::Error::Http(ref error) if sync::rejected(error))
        {
            return Err(ChatError::Network);
        }
        self.stop_sending();
        self.store.forget()
    }
}

#[cfg(test)]
mod tests;
