//! Attachments go through the SDK queue and media decryption.
use super::*;
use matrix_sdk::{attachment::AttachmentConfig, ruma::events::room::message::MessageType};
use std::{
    io::{Read, Seek},
    path::Path,
    sync::Mutex,
};

// Spill larger snapshots to an anonymous temporary file until confirmation.
pub(super) const SPOOL_THRESHOLD: usize = 1024 * 1024;
pub(super) const LIMIT: usize = 25 * 1024 * 1024;

pub fn save_download(path: &Path, bytes: &[u8]) -> Result<std::path::PathBuf, ChatError> {
    use std::io::{ErrorKind, Write};
    // Never truncate a file that appeared while the attachment was downloading.
    let mut target = path.to_owned();
    for n in 1..=1000 {
        match std::fs::File::create_new(&target) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
                    eprintln!("Attachment write: {:?}", error.kind());
                    drop(file);
                    let _ = std::fs::remove_file(target);
                    return Err(ChatError::SaveFile);
                }
                return Ok(target);
            }
            Err(error)
                if error.kind() == ErrorKind::AlreadyExists
                    && !target.is_symlink()
                    && target.is_file() =>
            {
                let mut name = path.file_stem().ok_or(ChatError::SaveFile)?.to_owned();
                name.push(format!(" ({n})"));
                if let Some(ext) = path.extension() {
                    name.push(".");
                    name.push(ext);
                }
                target = path.with_file_name(name);
            }
            Err(error) => {
                eprintln!("Attachment create: {:?}", error.kind());
                return Err(ChatError::SaveFile);
            }
        }
    }
    Err(ChatError::SaveFile)
}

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

fn open_file(path: &Path) -> Result<std::fs::File, ChatError> {
    if path.is_symlink() || !path.is_file() {
        return Err(ChatError::Attachment);
    }
    std::fs::File::open(path).map_err(|_| ChatError::Attachment)
}

pub(super) fn read_file(path: &Path) -> Result<Vec<u8>, ChatError> {
    let file = open_file(path)?;
    let limit = LIMIT;
    let size = file.metadata().map_err(|_| ChatError::Attachment)?.len();
    if size > limit as u64 {
        return Err(ChatError::AttachmentSize);
    }
    let mut data = Vec::with_capacity(size as usize);
    // The file can grow between the metadata check and the read.
    file.take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| ChatError::Attachment)?;
    if data.len() > limit {
        return Err(ChatError::AttachmentSize);
    }
    Ok(data)
}

#[uniffi::export]
impl Session {
    pub fn enqueue_file(&self, id: String, path: String) -> Result<String, ChatError> {
        let room = self.joined(&id)?;
        let file = open_file(Path::new(&path))?;
        let size = file.metadata().map_err(|_| ChatError::Attachment)?.len();
        self.check_upload(size)?;
        PreparedFile::snapshot(Path::new(&path), file)?.enqueue_in(self, &room, "", None)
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
        self.check_upload(data.len() as u64)?;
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
pub fn check_attachment_batch(count: u64) -> Result<(), ChatError> {
    if count == 0 {
        return Err(ChatError::Attachment);
    }
    if count > 10 {
        return Err(ChatError::AttachmentBatch);
    }
    Ok(())
}

/// Keep the exact bytes selected by the user until confirmation.
#[derive(uniffi::Object)]
pub struct PreparedFile {
    name: String,
    data: Mutex<tempfile::SpooledTempFile>,
    size: u64,
}

impl PreparedFile {
    pub fn from_path(path: &Path) -> Result<Self, ChatError> {
        Self::snapshot(path, open_file(path)?)
    }

    fn snapshot(path: &Path, mut file: std::fs::File) -> Result<Self, ChatError> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(ChatError::Attachment)?;
        let mut data = tempfile::spooled_tempfile(SPOOL_THRESHOLD);
        let size = std::io::copy(&mut file, &mut data).map_err(|_| ChatError::Storage)?;
        Ok(Self {
            name: suggested_name(name),
            data: Mutex::new(data),
            size,
        })
    }

    fn bytes(&self) -> Result<Vec<u8>, ChatError> {
        let mut data = self.data.lock().map_err(|_| ChatError::Storage)?;
        data.rewind().map_err(|_| ChatError::Storage)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(self.byte_count())
            .map_err(|_| ChatError::Storage)?;
        data.read_to_end(&mut bytes)
            .map_err(|_| ChatError::Storage)?;
        Ok(bytes)
    }

    pub fn from_clipboard(data: Vec<u8>) -> Result<Self, ChatError> {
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
        let mut snapshot = tempfile::spooled_tempfile(SPOOL_THRESHOLD);
        std::io::Write::write_all(&mut snapshot, &data).map_err(|_| ChatError::Storage)?;
        Ok(Self {
            name: format!("image.{ext}"),
            data: Mutex::new(snapshot),
            size: data.len() as u64,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn byte_count(&self) -> usize {
        self.size as usize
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
        self.enqueue_in(session, &session.joined(id)?, caption, html)
    }

    fn enqueue_in(
        &self,
        session: &Session,
        room: &Room,
        caption: &str,
        html: Option<String>,
    ) -> Result<String, ChatError> {
        session.check_upload(self.size)?;
        session.queue_file(room, &self.name, self.bytes()?, caption, html)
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
        self.size
    }

    pub fn preview(&self) -> Result<Vec<u8>, ChatError> {
        if self.size > LIMIT as u64 {
            return Err(ChatError::AttachmentSize);
        }
        Ok(media::thumbnail(&self.bytes()?)?.data)
    }
}

fn upload_info(kind: &str, bytes: usize) -> matrix_sdk::attachment::AttachmentInfo {
    use matrix_sdk::attachment::{
        AttachmentInfo, BaseAudioInfo, BaseFileInfo, BaseImageInfo, BaseVideoInfo,
    };
    let size = ruma::UInt::try_from(bytes as u64).ok();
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
    fn check_upload(&self, size: u64) -> Result<(), ChatError> {
        if let Some(limit) = self.upload_limit()
            && size > limit
        {
            return Err(ChatError::UploadSize { limit });
        }
        Ok(())
    }

    fn queue_file(
        &self,
        room: &Room,
        name: &str,
        data: Vec<u8>,
        caption: &str,
        html: Option<String>,
    ) -> Result<String, ChatError> {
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
    fn downloads_keep_existing_files_and_return_the_actual_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Federra-0.1.10-39-x64.exe");
        let first = save_download(&path, b"original").unwrap();
        assert_eq!(first, path);
        let copy = save_download(&path, b"second").unwrap();
        assert_eq!(copy, dir.path().join("Federra-0.1.10-39-x64 (1).exe"));
        assert_eq!(std::fs::read(&copy).unwrap(), b"second");
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        assert!(save_download(&path.join("invalid"), b"data").is_err());
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(save_download(&link, b"data").is_err());
            assert_eq!(std::fs::read(path).unwrap(), b"original");
        }
    }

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
        assert_eq!(selection.bytes().unwrap(), b"first");
        assert_eq!(selection.name(), "file.txt");
        assert!(PreparedFile::from_clipboard(b"<svg>".to_vec()).is_err());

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
    fn server_can_allow_more_than_100_mib() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let size = 101 * 1024 * 1024;
        file.as_file().set_len(size).unwrap();
        let selected = PreparedFile::from_path(file.path()).unwrap();
        assert_eq!(selected.size(), size);
        assert!(selected.data.lock().unwrap().is_rolled());
        assert!(matches!(
            read_file(file.path()),
            Err(ChatError::AttachmentSize)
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
    assert!(check_attachment_batch(10).is_ok());
    assert!(check_attachment_batch(11).is_err());
    assert!(check_attachment_batch(0).is_err());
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
