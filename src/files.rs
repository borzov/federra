//! Attachments go through the SDK queue and media decryption.
use super::*;
use matrix_sdk::{attachment::AttachmentConfig, ruma::events::room::message::MessageType};
use std::{io::Read, path::Path};

// Manual transfers share the selection budget. Automatic previews and avatar inputs stay small.
pub(super) const TRANSFER_LIMIT: usize = 100 * 1024 * 1024;
pub(super) const LIMIT: usize = 25 * 1024 * 1024;

pub(super) fn filename(message: &MessageType) -> Option<String> {
    let name = match message {
        MessageType::File(m) => m.filename(),
        MessageType::Audio(m) => m.filename(),
        MessageType::Image(m) => m.filename(),
        MessageType::Video(m) => m.filename(),
        _ => return None,
    };
    Some(suggested_name(name))
}

fn suggested_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c))
        .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(150)
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    if clean.is_empty() {
        "attachment".into()
    } else {
        clean.to_owned()
    }
}

pub(super) fn read_file(path: &Path) -> Result<Vec<u8>, ChatError> {
    read_bounded(path, LIMIT, ChatError::AttachmentSize)
}

fn read_attachment(path: &Path) -> Result<Vec<u8>, ChatError> {
    read_bounded(path, TRANSFER_LIMIT, ChatError::TransferSize)
}

fn read_bounded(path: &Path, limit: usize, too_large: ChatError) -> Result<Vec<u8>, ChatError> {
    if path.is_symlink() || !path.is_file() {
        return Err(ChatError::Attachment);
    }
    let file = std::fs::File::open(path).map_err(|_| ChatError::Attachment)?;
    let size = file.metadata().map_err(|_| ChatError::Attachment)?.len();
    if size > limit as u64 {
        return Err(too_large);
    }
    let mut data = Vec::with_capacity(size as usize);
    // The file can grow between the metadata check and the read.
    file.take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| ChatError::Attachment)?;
    if data.len() > limit {
        return Err(too_large);
    }
    Ok(data)
}

#[uniffi::export]
impl Session {
    pub fn enqueue_file(&self, id: String, path: String) -> Result<String, ChatError> {
        let room = self.joined(&id)?;
        let path = Path::new(&path);
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(ChatError::Attachment)?;
        self.queue_file(&room, name, read_attachment(path)?, "", None)
    }

    pub fn forward_attachment(
        &self,
        source: String,
        event_id: String,
        expected_name: String,
        destination: String,
        allow_plaintext: bool,
    ) -> Result<String, ChatError> {
        self.forward_with_caption(
            source,
            event_id,
            expected_name,
            None,
            destination,
            allow_plaintext,
        )
    }
}

#[uniffi::export]
impl Session {
    pub fn forward_with_caption(
        &self,
        source: String,
        event_id: String,
        expected_name: String,
        caption: Option<String>,
        destination: String,
        allow_plaintext: bool,
    ) -> Result<String, ChatError> {
        let from = self.joined(&source)?;
        let to = self.forward_destination(&from, &destination, allow_plaintext)?;
        let target = EventId::parse(&event_id).map_err(|_| ChatError::Forward)?;
        let check = || {
            let (event, _) = self.runtime.block_on(self.cached_events(&from, &target))?;
            let me = self.client.user_id().ok_or(ChatError::Login)?;
            let original = post(event.event, me).ok_or(ChatError::Forward)?;
            if original.filename.as_deref() != Some(&expected_name)
                || caption.as_ref().is_some_and(|text| text != &original.body)
            {
                return Err(ChatError::Forward);
            }
            Ok(())
        };
        check()?;
        let data = self.download_file(source, event_id)?;
        check()?;
        self.queue_file(
            &to,
            &expected_name,
            data,
            caption.as_deref().unwrap_or_default(),
            None,
        )
    }

    pub fn enqueue_prepared(
        &self,
        id: String,
        file: Arc<PreparedFile>,
        caption: String,
        html: Option<String>,
    ) -> Result<String, ChatError> {
        file.enqueue_rich(self, &id, &caption, html)
    }

    /// Offline selection must still work. The SDK also checks the limit at upload time.
    pub fn upload_limit(&self) -> Option<u64> {
        self.runtime.block_on(async {
            tokio::time::timeout(
                Duration::from_secs(3),
                self.client.load_or_fetch_max_upload_size(),
            )
            .await
            .ok()?
            .ok()
            .map(u64::from)
        })
    }
}

#[uniffi::export]
pub fn check_attachment_batch(count: u64, total: u64) -> Result<(), ChatError> {
    if count == 0 {
        return Err(ChatError::Attachment);
    }
    if count > 10 || total > TRANSFER_LIMIT as u64 {
        return Err(ChatError::AttachmentBatch);
    }
    Ok(())
}

/// Keep the exact bytes selected by the user until confirmation.
#[derive(uniffi::Object)]
pub struct PreparedFile {
    name: String,
    data: Vec<u8>,
}

impl PreparedFile {
    pub fn from_path(path: &Path) -> Result<Self, ChatError> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(ChatError::Attachment)?;
        Ok(Self {
            name: suggested_name(name),
            data: read_attachment(path)?,
        })
    }

    pub fn from_clipboard(data: Vec<u8>) -> Result<Self, ChatError> {
        if data.len() > TRANSFER_LIMIT {
            return Err(ChatError::TransferSize);
        }
        #[cfg(feature = "desktop")]
        let data = if matches!(
            image::guess_format(&data),
            Ok(image::ImageFormat::Tiff | image::ImageFormat::Bmp)
        ) {
            let mut reader = image::ImageReader::new(std::io::Cursor::new(data))
                .with_guessed_format()
                .map_err(|_| ChatError::Attachment)?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            limits.max_alloc = Some(64 * 1024 * 1024);
            reader.limits(limits);
            let image = reader.decode().map_err(|_| ChatError::Attachment)?;
            let mut png = std::io::Cursor::new(Vec::new());
            image
                .write_to(&mut png, image::ImageFormat::Png)
                .map_err(|_| ChatError::Attachment)?;
            if png.get_ref().len() > TRANSFER_LIMIT {
                return Err(ChatError::TransferSize);
            }
            png.into_inner()
        } else {
            data
        };
        let ext = match image::guess_format(&data) {
            Ok(image::ImageFormat::Png) => "png",
            Ok(image::ImageFormat::Jpeg) => "jpg",
            Ok(image::ImageFormat::WebP) => "webp",
            Ok(image::ImageFormat::Gif) => "gif",
            _ => return Err(ChatError::Attachment),
        };
        Ok(Self {
            name: format!("image.{ext}"),
            data,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn byte_count(&self) -> usize {
        self.data.len()
    }

    pub fn enqueue(&self, session: &Session, id: &str, caption: &str) -> Result<String, ChatError> {
        self.enqueue_rich(session, id, caption, None)
    }

    pub fn enqueue_rich(
        &self,
        session: &Session,
        id: &str,
        caption: &str,
        html: Option<String>,
    ) -> Result<String, ChatError> {
        session.queue_file(
            &session.joined(id)?,
            &self.name,
            self.data.clone(),
            caption,
            html,
        )
    }
}

#[uniffi::export]
impl PreparedFile {
    #[uniffi::constructor]
    pub fn new(path: String) -> Result<Self, ChatError> {
        Self::from_path(Path::new(&path))
    }

    pub fn filename(&self) -> String {
        self.name.clone()
    }

    pub fn size(&self) -> u64 {
        self.data.len() as u64
    }

    pub fn preview(&self) -> Result<Vec<u8>, ChatError> {
        Ok(media::thumbnail(&self.data)?.data)
    }
}

fn upload_info(kind: &str, bytes: usize) -> matrix_sdk::attachment::AttachmentInfo {
    use matrix_sdk::attachment::{
        AttachmentInfo, BaseAudioInfo, BaseFileInfo, BaseImageInfo, BaseVideoInfo,
    };
    let size = Some((bytes as u32).into());
    match kind {
        "image" => AttachmentInfo::Image(BaseImageInfo {
            size,
            ..Default::default()
        }),
        "video" => AttachmentInfo::Video(BaseVideoInfo {
            size,
            ..Default::default()
        }),
        "audio" => AttachmentInfo::Audio(BaseAudioInfo {
            size,
            ..Default::default()
        }),
        _ => AttachmentInfo::File(BaseFileInfo { size }),
    }
}

fn attachment_config(caption: &str, html: Option<String>) -> Result<AttachmentConfig, ChatError> {
    use ruma::events::room::message::TextMessageEventContent;
    let text = caption.trim();
    let caption = if text.is_empty() {
        None
    } else if html.is_some() {
        let MessageType::Text(message) = formatting::outgoing(caption.to_owned(), html)? else {
            unreachable!("formatted caption is always text");
        };
        Some(message)
    } else {
        Some(TextMessageEventContent::plain(text))
    };
    Ok(AttachmentConfig::new()
        .mentions(Some(Default::default()))
        .caption(caption))
}

impl Session {
    fn queue_file(
        &self,
        room: &Room,
        name: &str,
        data: Vec<u8>,
        caption: &str,
        html: Option<String>,
    ) -> Result<String, ChatError> {
        if let Some(limit) = self.upload_limit()
            && data.len() as u64 > limit
        {
            return Err(ChatError::UploadSize { limit });
        }
        let mime = mime_guess::from_path(name).first_or_octet_stream();
        let mut config =
            attachment_config(caption, html)?.info(upload_info(mime.type_().as_str(), data.len()));
        if mime.type_() == "image" {
            config = config.thumbnail(media::thumbnail(&data).ok());
        }
        self.runtime.block_on(async {
            let handle = room
                .send_queue()
                .send_attachment(name, mime, data, config)
                .await
                .map_err(|_| ChatError::Attachment)?;
            Ok(handle.transaction_id().to_string())
        })
    }
}

#[uniffi::export]
impl Session {
    pub fn download_file(&self, id: String, event_id: String) -> Result<Vec<u8>, ChatError> {
        Transfer::new().fetch(self, id, event_id, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filenames_cannot_escape_an_export_directory() {
        assert_eq!(suggested_name("../..\\note:\u{202e}.txt"), "note.txt");
        assert_eq!(suggested_name(".."), "attachment");
        assert_eq!(suggested_name("Фото 01.jpg"), "Фото 01.jpg");
    }
    #[test]
    #[cfg(unix)]
    fn attachment_selection_never_follows_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original.txt");
        std::fs::write(&original, b"original").unwrap();
        let alias = dir.path().join("other.txt");
        std::os::unix::fs::symlink(original, &alias).unwrap();
        assert!(read_file(&alias).is_err());
    }
    #[test]
    fn preview_is_a_snapshot_and_clipboard_data_must_be_an_image() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.txt");
        std::fs::write(&path, b"first").unwrap();
        let selection = PreparedFile::from_path(&path).unwrap();
        std::fs::write(path, b"second").unwrap();
        assert_eq!(selection.data, b"first");
        assert_eq!(selection.name(), "file.txt");
        assert!(PreparedFile::from_clipboard(b"<svg>".to_vec()).is_err());
        assert!(matches!(
            PreparedFile::from_clipboard(vec![0; TRANSFER_LIMIT + 1]),
            Err(ChatError::TransferSize)
        ));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(500, 200)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        #[cfg(feature = "desktop")]
        {
            let mut tiff = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgba8(16, 12)
                .write_to(&mut tiff, image::ImageFormat::Tiff)
                .unwrap();
            let pasted = PreparedFile::from_clipboard(tiff.into_inner()).unwrap();
            assert_eq!(pasted.name(), "image.png");
            assert!(pasted.preview().is_ok());
        }
        let selection = PreparedFile::from_clipboard(png.into_inner()).unwrap();
        assert_eq!(selection.name(), "image.png");
        assert_eq!(
            image::load_from_memory(&selection.preview().unwrap())
                .unwrap()
                .width(),
            320
        );
    }

    #[test]
    fn a_single_attachment_can_use_the_batch_budget() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let size = 26 * 1024 * 1024;
        file.as_file().set_len(size).unwrap();
        assert_eq!(PreparedFile::from_path(file.path()).unwrap().size(), size);
        assert!(matches!(
            read_file(file.path()),
            Err(ChatError::AttachmentSize)
        ));
        file.as_file().set_len(100 * 1024 * 1024 + 1).unwrap();
        assert!(matches!(
            PreparedFile::from_path(file.path()),
            Err(ChatError::TransferSize)
        ));
    }

    #[test]
    fn rejects_directories_and_oversized_files() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(read_file(dir.path()), Err(ChatError::Attachment)));
        let file = tempfile::NamedTempFile::new_in(&dir).unwrap();
        file.as_file().set_len(LIMIT as u64).unwrap();
        assert_eq!(read_file(file.path()).unwrap().len(), LIMIT);
        file.as_file().set_len(LIMIT as u64 + 1).unwrap();
        assert!(matches!(
            read_file(file.path()),
            Err(ChatError::AttachmentSize)
        ));
    }
}

#[test]
fn captions_are_plain_text_and_blank_captions_are_omitted() {
    assert!(attachment_config("  ", None).unwrap().caption.is_none());
    let caption = attachment_config("  **Фото**  ", None)
        .unwrap()
        .caption
        .unwrap();
    assert_eq!(caption.body, "**Фото**");
    assert!(caption.formatted.is_none());
}

#[test]
fn rich_captions_keep_formatting_and_hide_spoilers_in_plain_text() {
    let caption = attachment_config("Фото", Some("<span data-mx-spoiler>Фото</span>".into()))
        .unwrap()
        .caption
        .unwrap();
    assert!(!caption.body.contains("Фото"));
    assert!(caption.formatted.unwrap().body.contains("Фото"));
}

#[test]
fn attachment_limits_and_metadata_match_the_selected_bytes() {
    use matrix_sdk::attachment::AttachmentInfo;
    let mib = 1024 * 1024;
    assert!(check_attachment_batch(10, 100 * mib).is_ok());
    assert!(check_attachment_batch(11, 0).is_err());
    assert!(check_attachment_batch(5, 100 * mib + 1).is_err());
    assert!(check_attachment_batch(0, 0).is_err());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Эскиз 2.pdf");
    std::fs::write(&path, b"fixture").unwrap();
    let file = PreparedFile::new(path.to_str().unwrap().into()).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(file.filename(), "Эскиз 2.pdf");
    assert_eq!(file.size(), 7);
    for kind in ["application", "image", "audio", "video"] {
        let size = match upload_info(kind, file.byte_count()) {
            AttachmentInfo::File(info) => info.size,
            AttachmentInfo::Image(info) => info.size,
            AttachmentInfo::Audio(info) => info.size,
            AttachmentInfo::Video(info) => info.size,
            _ => panic!("unexpected attachment type"),
        };
        assert_eq!(size.map(u64::from), Some(7));
    }
}
