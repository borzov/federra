use super::*;
use files::{LIMIT, SPOOL_THRESHOLD};
use matrix_sdk::{
    attachment::{AttachmentConfig, AttachmentInfo, BaseAudioInfo, Thumbnail},
    media::MediaRetentionPolicy,
};
use ruma::{
    api::{Metadata, client::authenticated_media},
    events::{
        room::{
            ImageInfo, MediaSource,
            message::{LocationMessageEventContent, MessageType},
        },
        sticker::{StickerEventContent, SyncStickerEvent},
    },
};
use std::io::{Cursor, Read, Seek, Write};

#[derive(Clone, Copy, PartialEq, Debug, uniffi::Enum)]
pub enum MediaKind {
    Photo,
    Video,
    Voice,
    Audio,
    Document,
    Sticker,
}

pub(super) fn kind(msg: &MessageType) -> Option<MediaKind> {
    Some(match msg {
        MessageType::Image(_) => MediaKind::Photo,
        MessageType::Video(_) => MediaKind::Video,
        MessageType::Audio(m) if m.voice.is_some() => MediaKind::Voice,
        MessageType::Audio(_) => MediaKind::Audio,
        MessageType::File(_) => MediaKind::Document,
        _ => return None,
    })
}

pub(super) fn coordinates(raw: &str) -> Result<String, ChatError> {
    let (lat, lon) = raw.split_once(',').ok_or(ChatError::Coordinates)?;
    let parse = |s: &str| s.trim().parse::<f64>().map_err(|_| ChatError::Coordinates);
    let (lat, lon) = (parse(lat)?, parse(lon)?);
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(ChatError::Coordinates);
    }
    Ok(format!("{lat},{lon}"))
}

pub(super) fn thumbnail(data: &[u8]) -> Result<Thumbnail, ChatError> {
    resized_image(data, 320)
}

// Only pass decoded and re-encoded pixels to GPUI. Never render remote SVG.
pub fn display_photo(data: &[u8]) -> Result<Vec<u8>, ChatError> {
    Ok(resized_image(data, 1600)?.data)
}

fn resized_image(data: &[u8], edge: u32) -> Result<Thumbnail, ChatError> {
    use image::ImageDecoder;
    let mut reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|_| ChatError::Attachment)?;
    if !matches!(
        reader.format(),
        Some(
            image::ImageFormat::Png
                | image::ImageFormat::Gif
                | image::ImageFormat::Jpeg
                | image::ImageFormat::WebP
        )
    ) {
        return Err(ChatError::Attachment);
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().map_err(|_| ChatError::Attachment)?;
    limits
        .reserve(decoder.total_bytes())
        .map_err(|_| ChatError::Attachment)?;
    decoder
        .set_limits(limits)
        .map_err(|_| ChatError::Attachment)?;
    let orientation = decoder.orientation().ok();
    let image = image::DynamicImage::from_decoder(decoder).map_err(|_| ChatError::Attachment)?;
    let mut image = if image.width() > edge || image.height() > edge {
        image.thumbnail(edge, edge)
    } else {
        image
    };
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    let mut out = Cursor::new(Vec::new());
    image
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|_| ChatError::Attachment)?;
    let data = out.into_inner();
    Ok(Thumbnail {
        height: image.height().into(),
        width: image.width().into(),
        size: (data.len() as u32).into(),
        data,
        content_type: "image/png".parse().unwrap(),
    })
}

#[derive(uniffi::Record)]
pub struct CacheUsage {
    pub images: u64,
    pub video: u64,
    pub audio: u64,
    pub files: u64,
}

#[derive(uniffi::Record)]
pub struct ProfilePhoto {
    pub name: Option<String>,
    pub photo: Option<Vec<u8>>,
}

#[uniffi::export]
impl Session {
    pub fn my_profile(&self, request: Arc<Transfer>) -> Result<ProfilePhoto, ChatError> {
        let (name, photo) = self
            .runtime
            .block_on(request.until_cancelled(self.profile_image()))?;
        Ok(ProfilePhoto {
            name: name
                .map(|s| crate::security::sanitize_display_text(&s))
                .filter(|s| !s.trim().is_empty()),
            photo,
        })
    }

    pub fn portrait(
        &self,
        room: &str,
        user: Option<String>,
        request: Arc<Transfer>,
    ) -> Result<Vec<u8>, ChatError> {
        self.runtime
            .block_on(request.until_cancelled(self.avatar_image(Some(room), user.as_deref())))
    }

    pub fn room_avatar(&self, id: &str) -> Result<Vec<u8>, ChatError> {
        self.avatar_thumbnail(Some(id))
    }

    pub fn space_cover(&self, id: &str) -> Result<Vec<u8>, ChatError> {
        let uri = match self.space(id) {
            Ok(room) => room.avatar_url().ok_or(ChatError::Attachment)?,
            Err(err) => self.preview_art(id).ok_or(err)?.1,
        };
        self.runtime.block_on(avatar_thumbnail_data(
            &self.client,
            uri,
            RequestKind::SpaceCover,
        ))
    }

    pub fn enqueue_location(&self, id: String, point: String) -> Result<String, ChatError> {
        let point = coordinates(&point)?;
        let message =
            LocationMessageEventContent::new(format!("📍 {point}"), format!("geo:{point}"));
        self.runtime.block_on(outbox::queue_content(
            &self.joined(&id)?,
            RoomMessageEventContent::new(MessageType::Location(message)),
        ))
    }

    pub fn enqueue_voice(
        &self,
        id: String,
        data: Vec<u8>,
        duration_ms: u64,
        waveform: Vec<f32>,
    ) -> Result<String, ChatError> {
        let room = self.joined(&id)?;
        if data.len() > LIMIT {
            return Err(ChatError::AttachmentSize);
        }
        if data.is_empty()
            || !(1..=301000).contains(&duration_ms)
            || waveform.len() > 1024
            || waveform.iter().any(|v| !(0.0..=1.0).contains(v))
        {
            return Err(ChatError::Microphone);
        }
        let name = if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WAVE") {
            "voice.wav"
        } else if data.get(4..8) == Some(b"ftyp") {
            "voice.m4a"
        } else {
            return Err(ChatError::Microphone);
        };
        let info = BaseAudioInfo {
            duration: Some(Duration::from_millis(duration_ms)),
            size: Some((data.len() as u32).into()),
            waveform: Some(waveform),
        };
        let config = AttachmentConfig::new().info(AttachmentInfo::Voice(info));
        self.runtime.block_on(async {
            let handle = room
                .send_queue()
                .send_attachment(
                    name,
                    mime_guess::from_path(name).first_or_octet_stream(),
                    data,
                    config,
                )
                .await
                .map_err(|_| ChatError::Attachment)?;
            Ok(handle.transaction_id().to_string())
        })
    }

    pub fn enqueue_sticker(&self, id: String, path: String) -> Result<String, ChatError> {
        let room = self.joined(&id)?;
        let png = thumbnail(&files::read_file(path.as_ref())?)?;
        let mut info = ImageInfo::new();
        info.width = Some(png.width);
        info.height = Some(png.height);
        info.size = Some(png.size);
        info.mimetype = Some("image/png".into());
        self.runtime.block_on(async {
            let source = if room
                .latest_encryption_state()
                .await
                .map_err(|_| ChatError::Network)?
                .is_encrypted()
            {
                MediaSource::Encrypted(Box::new(
                    self.client
                        .upload_encrypted_file(&mut png.data.as_slice())
                        .await
                        .map_err(|_| ChatError::Attachment)?,
                ))
            } else {
                let response = self
                    .client
                    .media()
                    .upload(&png.content_type, png.data, None)
                    .await
                    .map_err(|_| ChatError::Attachment)?;
                MediaSource::Plain(response.content_uri)
            };
            let event =
                StickerEventContent::with_source(crate::tr::sticker().into(), info, source.into());
            let handle = room
                .send_queue()
                .send(event.into())
                .await
                .map_err(|_| ChatError::Send)?;
            Ok(handle.transaction_id().to_string())
        })
    }

    /// Cached representations of media events in local history, including thumbnails.
    pub fn media_cache_size(&self) -> Result<u64, ChatError> {
        self.runtime
            .block_on(self.client.media_metrics())
            .map(|metrics| metrics.total.size)
            .map_err(|_| ChatError::Storage)
    }

    pub fn cache_usage(&self) -> Result<CacheUsage, ChatError> {
        use matrix_sdk::MediaType;
        let metrics = self
            .runtime
            .block_on(self.client.media_metrics())
            .map_err(|_| ChatError::Storage)?;
        let size = |kind| metrics.by_type.get(&kind).map_or(0, |usage| usage.size);
        Ok(CacheUsage {
            images: size(MediaType::Image),
            video: size(MediaType::Video),
            audio: size(MediaType::Audio),
            files: size(MediaType::File),
        })
    }

    pub fn clear_media_cache(&self) -> Result<(), ChatError> {
        self.runtime.block_on(clear(&self.client))
    }
}

async fn clear(client: &Client) -> Result<(), ChatError> {
    // A cleanup must not change retention for later sends, including after an error.
    static CLEANING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = CLEANING.lock().await;
    let media = client.media();
    let original = media
        .media_retention_policy()
        .await
        .map_err(|_| ChatError::Storage)?;
    // The SDK skips explicit cleanup if changing the policy starts an automatic one.
    let policy = MediaRetentionPolicy::new()
        .with_cleanup_frequency(None)
        .with_max_cache_size(Some(0));
    media
        .set_media_retention_policy(policy)
        .await
        .map_err(|_| ChatError::Storage)?;
    let cleaned = media.clean().await;
    media
        .set_media_retention_policy(original)
        .await
        .map_err(|_| ChatError::Storage)?;
    cleaned.map_err(|_| ChatError::Storage)
}

const SMALL_LIMIT: usize = 512 * 1024;

#[derive(Clone, Copy, PartialEq)]
enum RequestKind {
    File(Option<u64>),
    Preview,
    Small,
    Avatar,
    SpaceCover,
    Scaled,
}

fn size_error(kind: RequestKind) -> ChatError {
    match kind {
        RequestKind::File(_) => {
            eprintln!("Attachment exceeds declared size");
            ChatError::Attachment
        }
        _ => ChatError::AttachmentSize,
    }
}

fn append(
    kind: RequestKind,
    data: &mut tempfile::SpooledTempFile,
    chunk: &[u8],
    remaining: &mut u64,
) -> Result<(), ChatError> {
    *remaining = remaining
        .checked_sub(chunk.len() as u64)
        .ok_or_else(|| size_error(kind))?;
    data.write_all(chunk).map_err(|_| ChatError::Storage)
}

// The SDK's get_file buffers the complete HTTP body before returning.
async fn bounded(
    client: &Client,
    source: MediaSource,
    kind: RequestKind,
) -> Result<Vec<u8>, ChatError> {
    let limit = match kind {
        RequestKind::File(size) => size.unwrap_or(u64::MAX),
        RequestKind::Preview => LIMIT as u64,
        RequestKind::SpaceCover => 2 * 1024 * 1024,
        _ => SMALL_LIMIT as u64,
    };
    let query = match kind {
        RequestKind::Avatar => Some("method=crop&width=128&height=128&animated=false"),
        RequestKind::SpaceCover => Some("method=scale&width=1280&height=1280&animated=false"),
        RequestKind::Scaled => Some("method=scale&width=320&height=320&animated=false"),
        _ => None,
    };
    let operation = if query.is_some() {
        "thumbnail"
    } else {
        "download"
    };
    let uri = match &source {
        MediaSource::Plain(uri) => uri,
        MediaSource::Encrypted(file) => &file.url,
    };
    let (server, id) = uri.parts().map_err(|_| ChatError::Attachment)?;
    if matches!(id, "." | ".." | "") {
        return Err(ChatError::Attachment);
    }
    let versions = client
        .supported_versions()
        .await
        .map_err(|_| ChatError::Network)?;
    let auth = authenticated_media::get_content::v1::Request::PATH_BUILDER.is_supported(&versions);
    let mut url = client.homeserver();
    let mut path = url.path_segments_mut().map_err(|_| ChatError::Attachment)?;
    path.pop_if_empty();
    if auth {
        path.extend(["_matrix", "client", "v1", "media", operation]);
    } else {
        path.extend(["_matrix", "media", "v3", operation]);
    }
    path.push(server.as_str()).push(id);
    drop(path);
    url.set_query(query);
    // Large transfers may take longer than 90 seconds. Time out stalled reads separately.
    let idle = Duration::from_secs(90);
    let mut retried = false;
    let mut response = loop {
        let mut request = client.http_client().raw().get(url.clone());
        if !matches!(kind, RequestKind::File(_)) {
            request = request.timeout(Duration::from_secs(if kind == RequestKind::Preview {
                90
            } else {
                8
            }));
        }
        let token = client.access_token();
        if auth {
            request = request.bearer_auth(token.as_ref().ok_or(ChatError::Login)?);
        }
        let response = tokio::time::timeout(idle, request.send())
            .await
            .map_err(|_| ChatError::Network)?
            .map_err(|_| ChatError::Network)?;
        let status = response.status().as_u16();
        if status == 200 {
            break response;
        }
        // Raw streaming requests bypass the SDK's normal refresh-and-retry path.
        if status == 401
            && auth
            && !retried
            && matches!(kind, RequestKind::File(_))
            && (client.access_token() != token
                || (client
                    .session_tokens()
                    .is_some_and(|t| t.refresh_token.is_some())
                    && client.refresh_access_token().await.is_ok()))
        {
            retried = true;
            continue;
        }
        return Err(ChatError::DownloadHttp { status });
    };
    if response.content_length().is_some_and(|s| s > limit) {
        return Err(size_error(kind));
    }
    let mut data = tempfile::spooled_tempfile(SPOOL_THRESHOLD);
    let mut remaining = limit;
    while let Some(chunk) = tokio::time::timeout(idle, response.chunk())
        .await
        .map_err(|_| ChatError::Network)?
        .map_err(|_| ChatError::Network)?
    {
        append(kind, &mut data, &chunk, &mut remaining)?;
    }
    data.rewind().map_err(|_| ChatError::Storage)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact((limit - remaining) as usize)
        .map_err(|_| ChatError::Storage)?;
    if let MediaSource::Encrypted(file) = source {
        let mut reader = matrix_sdk_crypto::AttachmentDecryptor::new(&mut data, (*file).into())
            .map_err(|_| ChatError::Attachment)?;
        reader.read_to_end(&mut bytes).map_err(|error| {
            eprintln!(
                "Attachment decryption or integrity check: {:?}",
                error.kind()
            );
            ChatError::Attachment
        })?;
    } else {
        data.read_to_end(&mut bytes)
            .map_err(|_| ChatError::Storage)?;
    }
    Ok(bytes)
}

#[derive(uniffi::Object)]
pub struct Transfer(tokio::sync::Notify);

#[uniffi::export]
impl Transfer {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self(tokio::sync::Notify::new()))
    }
    pub fn cancel(&self) {
        self.0.notify_one();
    }
    pub fn preview_tile(
        &self,
        session: Arc<Session>,
        id: String,
        event_id: String,
    ) -> Result<Vec<u8>, ChatError> {
        self.fetch_mode(&session, id, event_id, Download::Inline)
    }

    pub fn download(
        &self,
        session: Arc<Session>,
        id: String,
        event_id: String,
        preview: bool,
    ) -> Result<Vec<u8>, ChatError> {
        self.fetch(&session, id, event_id, preview)
    }
}
impl Transfer {
    async fn until_cancelled<T>(
        &self,
        work: impl Future<Output = Result<T, ChatError>>,
    ) -> Result<T, ChatError> {
        tokio::select! {
            biased;
            _ = self.0.notified() => Err(ChatError::Cancelled),
            result = work => result,
        }
    }

    pub(super) fn fetch(
        &self,
        session: &Session,
        id: String,
        event_id: String,
        preview: bool,
    ) -> Result<Vec<u8>, ChatError> {
        self.fetch_mode(
            session,
            id,
            event_id,
            if preview {
                Download::Preview
            } else {
                Download::Original
            },
        )
    }

    fn fetch_mode(
        &self,
        session: &Session,
        id: String,
        event_id: String,
        mode: Download,
    ) -> Result<Vec<u8>, ChatError> {
        let room = session.joined(&id)?;
        let target = EventId::parse(event_id).map_err(|_| ChatError::Download)?;
        session
            .runtime
            .block_on(self.until_cancelled(fetch(session, &room, &target, mode)))
            .map_err(|error| match error {
                ChatError::Attachment => ChatError::Download,
                other => other,
            })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Download {
    Original,
    Preview,
    Inline,
}

async fn avatar_data(client: &Client, uri: ruma::OwnedMxcUri) -> Result<Vec<u8>, ChatError> {
    avatar_thumbnail_data(client, uri, RequestKind::Avatar).await
}

async fn avatar_thumbnail_data(
    client: &Client,
    uri: ruma::OwnedMxcUri,
    kind: RequestKind,
) -> Result<Vec<u8>, ChatError> {
    use matrix_sdk::media::{
        MediaFormat, MediaRequestParameters, MediaThumbnailSettings,
        store::IgnoreMediaRetentionPolicy,
    };
    let (method, edge, cache_limit) = if kind == RequestKind::SpaceCover {
        (ruma::media::Method::Scale, 1280u32, 8 * 1024 * 1024)
    } else {
        (ruma::media::Method::Crop, 128u32, SMALL_LIMIT)
    };
    let request = MediaRequestParameters {
        source: MediaSource::Plain(uri),
        format: MediaFormat::Thumbnail(MediaThumbnailSettings::with_method(
            method,
            edge.into(),
            edge.into(),
        )),
    };
    // Read the exact thumbnail key, never the send queue's local file fallback.
    let cached = match client.media_store().lock().await {
        Ok(store) => store.get_media_content(&request).await.ok().flatten(),
        Err(_) => None,
    };
    if let Some(data) = cached
        && data.len() <= cache_limit
        && let Ok(image) = resized_image(&data, edge)
    {
        return Ok(image.data);
    }
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
    let _slot = SLOTS.acquire().await.map_err(|_| ChatError::Attachment)?;
    let data = bounded(client, request.source.clone(), kind).await?;
    let image = resized_image(&data, edge)?.data;
    if let Ok(store) = client.media_store().lock().await {
        let _ = store
            .add_media_content(&request, image.clone(), IgnoreMediaRetentionPolicy::No)
            .await;
    }
    Ok(image)
}

impl Session {
    pub fn profile_thumbnail(&self) -> Result<(Option<String>, Option<Vec<u8>>), ChatError> {
        self.runtime.block_on(self.profile_image())
    }

    async fn profile_image(&self) -> Result<(Option<String>, Option<Vec<u8>>), ChatError> {
        use ruma::api::client::profile::{AvatarUrl, DisplayName};
        let profile = self
            .client
            .account()
            .fetch_user_profile()
            .await
            .map_err(|_| ChatError::Network)?;
        let name = profile.get_static::<DisplayName>().ok().flatten();
        let photo = match profile.get_static::<AvatarUrl>().ok().flatten() {
            Some(uri) => avatar_data(&self.client, uri).await.ok(),
            None => None,
        };
        Ok((name, photo))
    }

    /// None selects the signed-in user's profile. Room photos require membership.
    pub fn avatar_thumbnail(&self, id: Option<&str>) -> Result<Vec<u8>, ChatError> {
        self.load_avatar(id, None)
    }

    pub fn member_thumbnail(&self, room: &str, user: &str) -> Result<Vec<u8>, ChatError> {
        self.load_avatar(Some(room), Some(user))
    }

    fn load_avatar(&self, id: Option<&str>, member: Option<&str>) -> Result<Vec<u8>, ChatError> {
        self.runtime.block_on(self.avatar_image(id, member))
    }

    async fn avatar_image(
        &self,
        id: Option<&str>,
        member: Option<&str>,
    ) -> Result<Vec<u8>, ChatError> {
        let uri = match id {
            None => self
                .client
                .account()
                .get_avatar_url()
                .await
                .map_err(|_| ChatError::Network)?,
            Some(id) if member.is_none() && self.joined(id).is_err() => {
                Some(self.preview_art(id).ok_or(ChatError::MissingRoom)?.1)
            }
            Some(id) => {
                let room = self.joined(id)?;
                if let Some(user) = member {
                    let user = UserId::parse(user).map_err(|_| ChatError::Address)?;
                    room.get_member_no_sync(&user)
                        .await
                        .map_err(|_| ChatError::Storage)?
                        .and_then(|m| m.avatar_url().map(ToOwned::to_owned))
                } else if let Some(uri) = room.avatar_url() {
                    Some(uri)
                } else {
                    let targets = room.direct_targets();
                    if targets.len() != 1 {
                        return Err(ChatError::Attachment);
                    }
                    let user = targets
                        .iter()
                        .next()
                        .and_then(|t| t.as_user_id())
                        .ok_or(ChatError::Attachment)?;
                    match room
                        .get_member_no_sync(user)
                        .await
                        .map_err(|_| ChatError::Storage)?
                    {
                        Some(member) => member.avatar_url().map(ToOwned::to_owned),
                        None => room
                            .heroes()
                            .await
                            .into_iter()
                            .find(|h| h.user_id == user)
                            .and_then(|h| h.avatar_url),
                    }
                }
            }
        }
        .ok_or(ChatError::Attachment)?;
        avatar_data(&self.client, uri).await
    }

    pub fn inline_thumbnail(&self, id: &str, event: &str) -> Result<Vec<u8>, ChatError> {
        let room = self.joined(id)?;
        let target = EventId::parse(event).map_err(|_| ChatError::Attachment)?;
        self.runtime
            .block_on(fetch(self, &room, &target, Download::Inline))
    }
}

async fn fetch(
    session: &Session,
    room: &Room,
    target: &EventId,
    mode: Download,
) -> Result<Vec<u8>, ChatError> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _slot = SLOTS.acquire().await.map_err(|_| ChatError::Attachment)?;
    let event = room
        .load_or_fetch_event(target, None)
        .await
        .map_err(|_| ChatError::Attachment)?;
    let AnySyncTimelineEvent::MessageLike(msg) = event
        .raw()
        .deserialize()
        .map_err(|_| ChatError::Attachment)?
    else {
        return Err(ChatError::Attachment);
    };
    let (source, size, thumb) = match msg {
        AnySyncMessageLikeEvent::RoomMessage(SyncRoomMessageEvent::Original(m)) => {
            match m.content.msgtype {
                MessageType::Image(m) => (
                    m.source,
                    m.info.as_ref().and_then(|i| i.size),
                    m.info.and_then(|i| i.thumbnail_source),
                ),
                MessageType::Video(ref m)
                    if mode == Download::Inline
                        && m.info.as_ref().is_none_or(|i| i.thumbnail_source.is_none()) =>
                {
                    return Err(ChatError::Attachment);
                }
                MessageType::Video(m) => (
                    m.source,
                    m.info.as_ref().and_then(|i| i.size),
                    m.info.and_then(|i| i.thumbnail_source),
                ),
                _ if mode == Download::Inline => return Err(ChatError::Attachment),
                MessageType::Audio(m) => (m.source, m.info.and_then(|i| i.size), None),
                MessageType::File(m) => (m.source, m.info.and_then(|i| i.size), None),
                _ => return Err(ChatError::Attachment),
            }
        }
        AnySyncMessageLikeEvent::Sticker(SyncStickerEvent::Original(s)) => {
            (s.content.source.into(), s.content.info.size, None)
        }
        _ => return Err(ChatError::Attachment),
    };
    let (source, kind) = match (mode, thumb) {
        (Download::Inline, Some(thumb)) => (thumb, RequestKind::Small),
        (Download::Inline, None) => match source {
            MediaSource::Plain(_) => (source, RequestKind::Scaled),
            // Encrypted originals cannot be resized by the homeserver.
            MediaSource::Encrypted(_)
                if size.is_some_and(|s| u64::from(s) <= SMALL_LIMIT as u64) =>
            {
                (source, RequestKind::Small)
            }
            _ => return Err(ChatError::Attachment),
        },
        (Download::Preview, Some(thumb)) => (thumb, RequestKind::Preview),
        (Download::Preview, None) => {
            if size.is_some_and(|n| u64::from(n) > LIMIT as u64) {
                return Err(ChatError::AttachmentSize);
            }
            (source, RequestKind::Preview)
        }
        (Download::Original, _) => (source, RequestKind::File(size.map(u64::from))),
    };
    let data = bounded(&session.client, source, kind).await?;
    if mode != Download::Original {
        Ok(thumbnail(&data)?.data)
    } else {
        Ok(data)
    }
}
#[cfg(test)]
mod limits {
    use super::*;
    #[test]
    fn clear_drops_cached_media_without_changing_policy() {
        use matrix_sdk::{
            media::{MediaFormat, MediaRequestParameters},
            test_utils::mocks::MatrixMockServer,
        };
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            server.mock_versions().ok().mount().await;
            server
                .mock_authed_media_download()
                .ok_plain_text()
                .expect(1)
                .mount()
                .await;
            let client = server.client_builder().build().await;
            let request = MediaRequestParameters {
                source: MediaSource::Plain("mxc://example.com/f".into()),
                format: MediaFormat::File,
            };
            let media = client.media();
            let original = MediaRetentionPolicy::new().with_max_cache_size(Some(4096));
            media.set_media_retention_policy(original).await.unwrap();
            media.get_media_content(&request, true).await.unwrap();
            assert!(
                media
                    .get_cached_media_content(&request)
                    .await
                    .unwrap()
                    .is_some()
            );
            clear(&client).await.unwrap();
            assert!(
                media
                    .get_cached_media_content(&request)
                    .await
                    .unwrap()
                    .is_none()
            );
            assert_eq!(
                media.media_retention_policy().await.unwrap().max_cache_size,
                Some(4096)
            );
        });
    }

    #[test]
    fn download_rejects_data_larger_than_declared() {
        use matrix_sdk::test_utils::mocks::MatrixMockServer;
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            server
                .mock_versions()
                .with_versions(vec!["v1.11", "v1.12"])
                .ok()
                .mount()
                .await;
            server.mock_login().ok().mount().await;
            let client = backup::client_builder()
                .homeserver_url(server.uri())
                .build()
                .await
                .unwrap();
            client
                .matrix_auth()
                .login_username("tester", "fixture")
                .send()
                .await
                .unwrap();
            server
                .mock_authed_media_download()
                .ok_bytes(vec![0; 11])
                .expect(1)
                .mount()
                .await;
            let result = bounded(
                &client,
                MediaSource::Plain("mxc://example.com/file".into()),
                RequestKind::File(Some(10)),
            )
            .await;
            assert!(
                matches!(result, Err(ChatError::Attachment)),
                "{:?}",
                result.err()
            );
        });
    }

    #[test]
    fn corrupted_encrypted_download_does_not_return_partial_plaintext() {
        use matrix_sdk::test_utils::mocks::MatrixMockServer;
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            server
                .mock_versions()
                .with_versions(vec!["v1.11", "v1.12"])
                .ok()
                .mount()
                .await;
            let client = server.client_builder().build().await;
            let mut input = Cursor::new(b"fixture");
            let mut encryptor = matrix_sdk_crypto::AttachmentEncryptor::new(&mut input);
            let mut data = vec![];
            encryptor.read_to_end(&mut data).unwrap();
            let mut file = serde_json::to_value(encryptor.finish()).unwrap();
            file["url"] = "mxc://example.org/file".into();
            data[0] ^= 1;
            server
                .mock_authed_media_download()
                .ok_bytes(data)
                .expect(1)
                .mount()
                .await;
            let source = MediaSource::Encrypted(serde_json::from_value(file).unwrap());
            assert!(matches!(
                bounded(&client, source, RequestKind::File(None)).await,
                Err(ChatError::Attachment)
            ));
        });
    }

    #[test]
    fn download_retries_once_with_a_renewed_token() {
        use matrix_sdk::test_utils::mocks::MatrixMockServer;
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            server
                .mock_versions()
                .with_versions(vec!["v1.11", "v1.12"])
                .ok()
                .mount()
                .await;
            server
                .mock_login()
                .ok_with(
                    matrix_sdk::test_utils::mocks::LoginResponseTemplate200::with_default_fields()
                        .refresh_token("first"),
                )
                .mount()
                .await;
            let client = backup::client_builder()
                .homeserver_url(server.uri())
                .build()
                .await
                .unwrap();
            client
                .matrix_auth()
                .login_username("tester", "fixture")
                .request_refresh_token()
                .send()
                .await
                .unwrap();
            server
                .mock_authed_media_download()
                .error_unknown_token(false)
                .mock_once()
                .mount()
                .await;
            server
                .mock_refresh(None::<&str>)
                .ok_json(serde_json::json!({
                    "access_token":"second-access","refresh_token":"second"
                }))
                .expect(1)
                .mount()
                .await;
            server
                .mock_authed_media_download()
                .expect_access_token("second-access")
                .ok_bytes(vec![42])
                .expect(1)
                .mount()
                .await;
            let data = bounded(
                &client,
                MediaSource::Plain("mxc://example.org/file".into()),
                RequestKind::File(Some(1)),
            )
            .await
            .unwrap();
            assert_eq!(data, [42]);
        });
    }

    #[test]
    fn download_reports_http_status_without_disclosing_server_data() {
        use matrix_sdk::test_utils::{mocks::MatrixMockServer, wiremock::ResponseTemplate};
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            server
                .mock_versions()
                .with_versions(vec!["v1.11", "v1.12"])
                .ok()
                .mount()
                .await;
            let client = server.client_builder().build().await;
            for code in [302, 401, 403, 404, 429, 503] {
                let _mock = server
                    .mock_authed_media_download()
                    .respond_with(ResponseTemplate::new(code).set_body_string("private"))
                    .expect(1)
                    .mount_as_scoped()
                    .await;
                let error = bounded(
                    &client,
                    MediaSource::Plain("mxc://example.org/file".into()),
                    RequestKind::File(None),
                )
                .await
                .unwrap_err();
                assert!(matches!(error, ChatError::DownloadHttp {status} if status == code));
                assert!(!error.to_string().contains("private"));
            }
        });
    }

    #[test]
    fn avatar_cache_tracks_mxc_and_respects_clear() {
        use matrix_sdk::test_utils::{mocks::MatrixMockServer, wiremock::ResponseTemplate};
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            let dir = tempfile::tempdir().unwrap();
            let open = || {
                server
                    .client_builder()
                    .on_builder(|b| b.sqlite_store(dir.path(), Some("fixture")))
                    .build()
            };
            let mut png = Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(256, 256)
                .write_to(&mut png, image::ImageFormat::Png)
                .unwrap();
            server
                .mock_authed_media_thumbnail(ruma::media::Method::Scale, 1280, 1280, false)
                .respond_with(
                    ResponseTemplate::new(200).set_body_raw(png.get_ref().clone(), "image/png"),
                )
                .expect(1)
                .mount()
                .await;
            server
                .mock_authed_media_thumbnail(ruma::media::Method::Crop, 128, 128, false)
                .respond_with(
                    ResponseTemplate::new(200).set_body_raw(png.into_inner(), "image/png"),
                )
                .expect(3)
                .mount()
                .await;
            let client = open().await;
            avatar_data(&client, "mxc://example.org/first".into())
                .await
                .unwrap();
            drop(client);
            let client = open().await;
            for id in ["first", "second"] {
                let data = avatar_data(&client, format!("mxc://example.org/{id}").into())
                    .await
                    .unwrap();
                assert_eq!(image::load_from_memory(&data).unwrap().width(), 128);
            }
            // The cover and list share the MXC URI, but not thumbnail dimensions.
            for _ in 0..2 {
                let cover = avatar_thumbnail_data(
                    &client,
                    "mxc://example.org/first".into(),
                    RequestKind::SpaceCover,
                )
                .await
                .unwrap();
                assert_eq!(image::load_from_memory(&cover).unwrap().width(), 256);
            }
            clear(&client).await.unwrap();
            avatar_data(&client, "mxc://example.org/first".into())
                .await
                .unwrap();
        });
    }

    #[test]
    fn background_images_request_only_authenticated_thumbnails() {
        use matrix_sdk::test_utils::mocks::MatrixMockServer;
        use ruma::media::Method;
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            server
                .mock_versions()
                .with_versions(vec!["v1.11", "v1.12"])
                .ok()
                .mount()
                .await;
            let client = server.client_builder().build().await;
            for (kind, method, edge) in [
                (RequestKind::Avatar, Method::Crop, 128),
                (RequestKind::SpaceCover, Method::Scale, 1280),
                (RequestKind::Scaled, Method::Scale, 320),
            ] {
                server
                    .mock_authed_media_thumbnail(method, edge, edge, false)
                    .ok()
                    .expect(1)
                    .mount()
                    .await;
                let data = bounded(
                    &client,
                    MediaSource::Plain("mxc://example.org/photo".into()),
                    kind,
                )
                .await
                .unwrap();
                assert_eq!(data, b"binaryjpegthumbnaildata");
                assert!(thumbnail(&data).is_err());
            }
            server
                .mock_authed_media_download()
                .ok_bytes(vec![0; SMALL_LIMIT + 1])
                .expect(1)
                .mount()
                .await;
            assert!(matches!(
                bounded(
                    &client,
                    MediaSource::Plain("mxc://example.org/small".into()),
                    RequestKind::Small
                )
                .await,
                Err(ChatError::AttachmentSize)
            ));
        });
    }

    #[test]
    fn untrusted_transfer_cannot_cross_limit() {
        let mut data = tempfile::spooled_tempfile(10);
        let mut remaining = 1;
        append(RequestKind::Preview, &mut data, &[1], &mut remaining).unwrap();
        assert!(matches!(
            append(RequestKind::Preview, &mut data, &[2], &mut remaining),
            Err(ChatError::AttachmentSize)
        ));
        assert_eq!(data.stream_position().unwrap(), 1);
    }
    #[test]
    fn map_links_are_rebuilt_from_valid_coordinates() {
        assert_eq!(coordinates("55.75, 37.61").unwrap(), "55.75,37.61");
        for invalid in ["NaN,0", "0,181", "91,0", "0,-181", "0,0?url=x", "1,2,3", ""] {
            assert!(coordinates(invalid).is_err());
        }
    }
    #[test]
    fn thumbnail_rejects_bombs_and_preserves_aspect() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(640, 320)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let small = thumbnail(png.get_ref()).unwrap();
        assert_eq!(
            (u64::from(small.width), u64::from(small.height)),
            (320, 160)
        );
        assert_eq!(
            image::load_from_memory(&display_photo(png.get_ref()).unwrap())
                .unwrap()
                .width(),
            640
        );
        assert!(thumbnail(b"not an image").is_err());
        let mut wide = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(8193, 1)
            .write_to(&mut wide, image::ImageFormat::Png)
            .unwrap();
        assert!(thumbnail(wide.get_ref()).is_err());
    }
}
