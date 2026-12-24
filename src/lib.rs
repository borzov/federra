//! Shared Matrix client. Call blocking operations on a worker thread.
#![forbid(unsafe_code)]

mod language;
pub use language::{desktop_language, initialize_language, tr};
mod verification;
pub use verification::{CheckAnswer, CheckMode, CheckState, DeviceCheck};
mod backup;
pub use backup::BackupDraft;
mod drafts;
mod edits;
pub use edits::{MessageProtection, message_warning};
mod mentions;
pub use mentions::{InviteContact, MentionOption, complete_mention, mention_query};
mod archive;
mod search_index;
pub use search_index::{SearchHit, SearchIndex, ServerPage};
pub mod compose;
pub mod formatting;
mod polls;
pub use archive::ArchiveHit;
pub use formatting::TextSpan;
pub use polls::{Poll, PollChoice};
mod pins;
mod reactions;
mod receipts;
pub use reactions::{Reaction, reaction_choices};
pub use receipts::ReadVisibility;
mod files;
pub use files::PreparedFile;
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
    Choice, GroupPermissions, Manage, Management, Moderation, RoomChange, RoomOptions,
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
pub use store::{cleanup_pending, private_dir};
mod private;
pub use notifications::{
    Delivery, Notice, NoticeAction, NoticeSettings, linked_event, linked_room, linked_target,
    notice_matches, protected_delivery,
};
mod sync;
pub use sync::{Connection, SyncFeed};
mod text;
mod threads;
mod timeline;
#[cfg(feature = "desktop")]
pub use store::{DesktopSso, LockedDevice, Profile, desktop_profile};
pub use store::{
    LocalAccount, LoginTarget, SsoLogin, discover_login, forget_local_device, login,
    resume_session, saved_accounts, select_account,
};
pub use timeline::{History, RoomPeople, Timeline};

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
    pub latest: u64,
}

/// Plain content for display without executing event HTML.
#[derive(Clone, PartialEq, uniffi::Record)]
pub struct Post {
    pub protection: MessageProtection,
    pub undecrypted: bool,
    pub id: String,
    pub sender: String,
    pub body: String,
    pub mine: bool,
    pub seen: bool,
    pub readers: Vec<String>,
    pub reader_count: u64,
    pub pinned: bool,
    pub edited: bool,
    pub reactions: Vec<Reaction>,
    pub editable: bool,
    pub forwardable: bool,
    pub media: Option<MediaKind>,
    pub duration_ms: Option<u64>,
    pub coordinates: Option<String>,
    pub filename: Option<String>,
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
    let AnySyncTimelineEvent::MessageLike(msg) = event else {
        return None;
    };
    let mut spans = Vec::new();
    let poll = polls::start(&msg);
    let mut mentions_me = false;
    let mut reply_to = None;
    let mut thread_root = None;
    let mut forwardable = false;
    let mut filename = None;
    let mut media = None;
    let mut duration_ms = None;
    let mut coordinates = None;
    let body = match &msg {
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
            original.content.body()
        }
        AnySyncMessageLikeEvent::Sticker(ruma::events::sticker::SyncStickerEvent::Original(
            sticker,
        )) => {
            filename = Some("sticker.png".into());
            media = Some(MediaKind::Sticker);
            &sticker.content.body
        }
        AnySyncMessageLikeEvent::RoomEncrypted(_) if !msg.is_redacted() => crate::tr(
            "Не удалось расшифровать сообщение",
            "Could not decrypt message",
        ),
        _ if poll.is_some() => &poll.as_ref()?.question,
        _ => return None,
    };
    let undecrypted = matches!(&msg, AnySyncMessageLikeEvent::RoomEncrypted(_));
    Some(Post {
        protection: if undecrypted {
            MessageProtection::Undecrypted
        } else {
            MessageProtection::Plain
        },
        undecrypted,
        id: msg.event_id().to_string(),
        sender: msg.sender().to_string(),
        body: if spans.iter().any(|span| span.spoiler) {
            formatting::masked(&spans)
        } else {
            body.to_owned()
        },
        reply_to,
        thread_root,
        thread_replies: 0,
        thread_unread: 0,
        mentions_me,
        spans,
        poll,
        mine: msg.sender() == me,
        seen: false,
        readers: Vec::new(),
        reader_count: 0,
        pinned: false,
        edited: false,
        reactions: Vec::new(),
        filename,
        media,
        duration_ms,
        coordinates,
        editable: forwardable && msg.sender() == me,
        forwardable,
        timestamp: msg.origin_server_ts().0.into(),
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
    #[error(
        "{}",
        crate::tr(
            "Сообщение недоступно в локальном архиве.",
            "Message unavailable in local history."
        )
    )]
    Archive,
    #[error(
        "{}",
        crate::tr(
            "Не удалось выполнить действие с опросом. Проверьте варианты ответа и состояние опроса.",
            "Could not update the poll. Check the choices and poll status."
        )
    )]
    Poll,
    #[error(
        "{}",
        crate::tr(
            "Не удалось открыть хранилище сессии. Проверьте доступ к системной связке ключей и базе.",
            "Could not open session storage. Check access to the system keychain and database."
        )
    )]
    Storage,
    #[error(
        "{}",
        crate::tr(
            "Сессия завершена. Забудьте локальную сессию, чтобы войти заново.",
            "Session ended. Forget this local session to sign in again."
        )
    )]
    Revoked,
    #[error(
        "{}",
        crate::tr(
            "Сессия уже используется в другом окне или процессе",
            "This session is open in another window or process"
        )
    )]
    InUse,
    #[error(
        "{}",
        crate::tr(
            "Уже есть сохранённая сессия. Сначала восстановите её.",
            "A saved session already exists. Restore it first."
        )
    )]
    Existing,
    #[error(
        "{}",
        crate::tr(
            "Сессию не удалось сохранить и отозвать. Завершите её с другого устройства.",
            "Could not save or revoke this session. End it from another device."
        )
    )]
    Orphaned,
    #[error(
        "{}",
        crate::tr(
            "Проверьте данные для входа. Пример Matrix ID — @user:example.org",
            "Check your sign-in details. A Matrix ID looks like @user:example.org"
        )
    )]
    Credentials,
    #[error(
        "{}",
        crate::tr(
            "Укажите домен или HTTPS-адрес сервера без логина, параметров и фрагмента.",
            "Enter a domain or HTTPS server URL without credentials, query or fragment."
        )
    )]
    ServerAddress,
    #[error(
        "{}",
        crate::tr(
            "Не удалось проверить сервер Matrix. Проверьте адрес и соединение.",
            "Could not verify the Matrix server. Check the address and connection."
        )
    )]
    Discovery,
    #[error(
        "{}",
        crate::tr(
            "Сервер не предлагает вход по паролю.",
            "This server does not support password sign-in."
        )
    )]
    PasswordUnsupported,
    #[error(
        "{}",
        crate::tr(
            "Не удалось завершить вход через браузер. Начните вход заново.",
            "Browser sign-in failed. Start again."
        )
    )]
    Sso,
    #[error(
        "{}",
        crate::tr(
            "Сервер вернул другой Matrix ID. Сессия закрыта.",
            "The server returned a different Matrix ID. Session closed."
        )
    )]
    AccountMismatch,
    #[error(
        "{}",
        crate::tr(
            "Не удалось войти. Проверьте пароль и поддержку входа по паролю",
            "Sign-in failed. Check your password and server support for password sign-in."
        )
    )]
    Login,
    #[error(
        "{}",
        crate::tr(
            "Такой Matrix ID уже занят. Выберите другое имя или войдите.",
            "This Matrix ID is taken. Choose another or sign in."
        )
    )]
    NameTaken,
    #[error(
        "{}",
        crate::tr(
            "Проверьте имя пользователя и требования сервера к паролю.",
            "Check the username and the server password requirements."
        )
    )]
    RegistrationInput,
    #[error(
        "{}",
        crate::tr(
            "Регистрация закрыта или требует неподдерживаемого подтверждения.",
            "Registration is closed or requires unsupported verification."
        )
    )]
    RegistrationUnsupported,
    #[error(
        "{}",
        crate::tr(
            "Проверьте код приглашения на сервер.",
            "Check the server invitation code."
        )
    )]
    RegistrationToken,
    #[error(
        "{}",
        crate::tr(
            "Регистрация не подтверждена. Попробуйте войти, прежде чем создавать аккаунт повторно.",
            "Registration unconfirmed. Try signing in before creating another account."
        )
    )]
    Registration,
    #[error(
        "{}",
        crate::tr(
            "Сервер недоступен. Повторите попытку",
            "Server unavailable. Try again."
        )
    )]
    Network,
    #[error(
        "{}",
        crate::tr(
            "Введите Matrix ID пользователя, адрес комнаты или название группы с ID участников",
            "Enter a Matrix user ID, room address or group name with member IDs."
        )
    )]
    Address,
    #[error(
        "{}",
        crate::tr(
            "Не удалось выполнить действие. Проверьте адрес и права доступа к комнате.",
            "Action failed. Check the address and room permissions."
        )
    )]
    Membership,
    #[error(
        "{}",
        crate::tr(
            "Сервер отклонил вход в комнату. Уточните у администратора, нужно ли приглашение.",
            "The server denied access to the room. Ask the administrator if you need an invitation."
        )
    )]
    JoinForbidden,
    #[error("{}", crate::tr("Комната недоступна", "Room unavailable"))]
    MissingRoom,
    #[error(
        "{}",
        crate::tr(
            "Не удалось восстановить ключи. Проверьте ключ восстановления и соединение.",
            "Could not recover keys. Check your recovery key and connection."
        )
    )]
    Recovery,
    #[error(
        "{}",
        crate::tr(
            "Резервная копия или хранилище ключей уже существует. Введите прежний ключ восстановления.",
            "A backup or key store already exists. Enter the previous recovery key."
        )
    )]
    BackupExists,
    #[error(
        "{}",
        crate::tr(
            "Настройка не завершена. Введите сохранённый ключ, чтобы продолжить.",
            "Setup incomplete. Enter your saved key to resume."
        )
    )]
    BackupPending,
    #[error(
        "{}",
        crate::tr(
            "Введите ключ восстановления. Если резервной копии ещё нет, создайте её.",
            "Enter your recovery key. If you have no backup yet, create one."
        )
    )]
    BackupInactive,
    #[error(
        "{}",
        crate::tr(
            "Не удалось подтвердить создание копии. Сохраните ключ и проверьте подключение.",
            "Could not confirm backup creation. Keep your key and check the connection."
        )
    )]
    BackupSetup,
    #[error(
        "{}",
        crate::tr(
            "Загрузка ключей не подтверждена. Не выходите из аккаунта. Повторите проверку загрузки.",
            "Key upload unconfirmed. Stay signed in and check the upload again."
        )
    )]
    BackupUpload,
    #[error("{}", crate::tr("Введите сообщение", "Enter a message"))]
    Empty,
    #[error(
        "{}",
        crate::tr(
            "Не удалось отправить. Проверьте связь и доступ к комнате",
            "Could not send. Check your connection and room access."
        )
    )]
    Send,
    #[error(
        "{}",
        crate::tr(
            "Для отправки подтвердите это устройство или восстановите ключи.",
            "Verify this device or restore keys to send."
        )
    )]
    VerifySession,
    #[error(
        "{}",
        crate::tr(
            "Не удалось безопасно скопировать ключ. Запишите его вручную.",
            "Could not copy the key securely. Write it down manually."
        )
    )]
    Clipboard,
    #[error(
        "{}",
        crate::tr(
            "Ключ собеседника изменился. Повторите проверку в Element.",
            "Recipient identity changed. Verify again in Element."
        )
    )]
    VerifyRecipient,
    #[error(
        "{}",
        crate::tr(
            "Попросите собеседника подтвердить свои устройства.",
            "Ask the recipient to verify their devices."
        )
    )]
    RecipientDevices,
    #[error(
        "{}",
        crate::tr(
            "Не удалось удалить сообщение. Проверьте соединение и права в комнате.",
            "Could not delete message. Check your connection and room permissions."
        )
    )]
    Delete,
    #[error(
        "{}",
        crate::tr(
            "Не удалось изменить сообщение. Проверьте авторство и доступ к комнате.",
            "Could not edit message. Check authorship and room access."
        )
    )]
    Edit,
    #[error(
        "{}",
        crate::tr(
            "Не удалось изменить реакцию. Проверьте соединение и доступность сообщения.",
            "Could not update reaction. Check your connection and message availability."
        )
    )]
    Reaction,
    #[error(
        "{}",
        crate::tr(
            "Не удалось отметить чат прочитанным. Проверьте соединение и последнее сообщение.",
            "Could not mark chat as read. Check your connection and the latest message."
        )
    )]
    Receipt,
    #[error(
        "{}",
        crate::tr(
            "Не удалось изменить закреплённые сообщения. Проверьте права в чате и соединение.",
            "Could not update pins. Check room permissions and your connection."
        )
    )]
    Pin,
    #[error(
        "{}",
        crate::tr(
            "Ветка недоступна. Проверьте исходное сообщение и доступ к комнате.",
            "Thread unavailable. Check the original message and room access."
        )
    )]
    Thread,
    #[error(
        "{}",
        crate::tr(
            "Проверьте исходное сообщение и чат назначения перед повторной пересылкой.",
            "Check the original message and destination before forwarding again."
        )
    )]
    Forward,
    #[error(
        "{}",
        crate::tr(
            "Не удалось открыть файл или сохранить вложение.",
            "Could not open the file or save the attachment."
        )
    )]
    Attachment,
    #[error(
        "{}",
        crate::tr("Вложение превышает 25 МиБ.", "Attachment exceeds 25 MiB.")
    )]
    AttachmentSize,
    #[error(
        "{}",
        crate::tr(
            "Выберите до 10 файлов общим размером до 100 МиБ.",
            "Select up to 10 files totaling at most 100 MiB."
        )
    )]
    AttachmentBatch,
    #[error(
        "{}",
        crate::tr(
            "Укажите широту от −90 до 90 и долготу от −180 до 180 через запятую.",
            "Enter latitude from −90 to 90 and longitude from −180 to 180, separated by a comma."
        )
    )]
    Coordinates,
    #[error(
        "{}",
        crate::tr(
            "Проверьте доступ к микрофону и повторите запись.",
            "Check microphone access and record again."
        )
    )]
    Microphone,
    #[error("{}", crate::tr("Загрузка отменена.", "Download canceled."))]
    Cancelled,
    #[error(
        "{}",
        crate::tr(
            "Не удалось включить уведомления. Проверьте разрешения и настройки системы.",
            "Could not enable notifications. Check system settings and permissions."
        )
    )]
    Notifications,
    #[error(
        "{}",
        crate::tr(
            "Для выхода с этого устройства используйте «Выйти» в разделе «Аккаунт».",
            "To sign out here, choose Sign out under Account."
        )
    )]
    CurrentDevice,
    #[error(
        "{}",
        crate::tr(
            "Завершение сессии не подтверждено. Обновите список устройств.",
            "Session termination unconfirmed. Refresh the device list."
        )
    )]
    Revoke,
    #[error(
        "{}",
        crate::tr(
            "Сервер требует другой способ подтверждения. Он пока не поддерживается.",
            "This server requires a verification method that is not supported yet."
        )
    )]
    UnsupportedAuth,
    #[error(
        "{}",
        crate::tr(
            "Сервер не подтвердил пароль. Проверьте пароль или начните заново.",
            "The server rejected the password. Check it or start again."
        )
    )]
    DevicePassword,
    #[error(
        "{}",
        crate::tr(
            "Не удалось начать проверку. Убедитесь, что оба устройства в сети и синхронизированы.",
            "Could not start verification. Make sure both devices are online and in sync."
        )
    )]
    Verification,
}

#[uniffi::export]
pub fn error_message(error: ChatError) -> String {
    error.to_string()
}

/// One persistent Matrix device.
#[derive(uniffi::Object)]
pub struct Session {
    drafts: std::sync::OnceLock<drafts::Writer>,
    feed: std::sync::OnceLock<Arc<SyncFeed>>,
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
            let feed = self.feed.get().cloned();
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
                let cached = feed.as_ref().and_then(|f| {
                    f.room_cache
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&id, invited)
                        .cloned()
                });
                if let Some(meta) = cached {
                    result.push(Chat {
                        space: room.is_space(),
                        archived: meta.archived,
                        folders: meta.folders,
                        id,
                        title: meta.title,
                        unread: room.unread_notification_counts().notification_count,
                        mentioned: room.num_unread_mentions() > 0
                            || room.unread_notification_counts().highlight_count > 0,
                        encrypted: room.encryption_state().is_encrypted(),
                        invited,
                        direct: room.direct_targets_length() > 0,
                        favourite: room.is_favourite(),
                        alerts: meta.alerts,
                        topic: room.topic(),
                        latest: meta.latest,
                        preview: meta.preview,
                    });
                } else {
                    to_load.push(room);
                }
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
                    let preview = if room.state() == matrix_sdk::RoomState::Joined
                        && let Some(cache) = self.client.event_cache()
                        && let Ok((events, _)) = cache.room(room.room_id()).await
                    {
                        let mut edits = edits::Edits::default();
                        events
                            .rfind_map_event_in_memory_by(|event| {
                                edits.cached(
                                    edits::CachedEvent::read(
                                        event,
                                        room.encryption_state().is_encrypted(),
                                    )?,
                                    me,
                                )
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
                    let preview_text: Option<String> = preview.map(|p| {
                        p.protection
                            .preview(preview_body(&p.body, p.reply_to.is_some()))
                            .chars()
                            .take(140)
                            .collect()
                    });
                    let meta = sync::CachedRoomMeta {
                        invited,
                        title: title.clone(),
                        archived,
                        folders: folders.clone(),
                        alerts,
                        preview: preview_text.clone(),
                        latest,
                    };
                    let chat = Chat {
                        space: room.is_space(),
                        archived,
                        folders,
                        id,
                        title,
                        unread: room.unread_notification_counts().notification_count,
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
                    };
                    Ok::<_, ChatError>((chat, meta))
                };
                let mut loaded = Vec::with_capacity(to_load.len());
                // Bound concurrent SQLite reads and preserve order for equal timestamps.
                let (groups, rest) = to_load.as_chunks::<4>();
                for [a, b, c, d] in groups {
                    let (a, b, c, d) = tokio::try_join!(load(a), load(b), load(c), load(d))?;
                    loaded.extend([a, b, c, d]);
                }
                for room in rest {
                    loaded.push(load(room).await?);
                }
                if let Some(feed) = &feed {
                    let mut cache = feed.room_cache.lock().unwrap_or_else(|e| e.into_inner());
                    for (chat, meta) in loaded {
                        cache.insert(chat.id.clone(), meta);
                        result.push(chat);
                    }
                } else {
                    for (chat, _) in loaded {
                        result.push(chat);
                    }
                }
            }
            if let (Some(feed), Some(live)) = (feed, live_ids) {
                feed.room_cache
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .retain_rooms(&live);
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
