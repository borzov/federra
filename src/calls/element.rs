//! Fetch the unmodified upstream widget separately after consent. Never extract to disk.
use axum::{
    Router,
    body::Bytes,
    extract::Request,
    http::{StatusCode, header},
    response::IntoResponse,
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{net::TcpListener, sync::OnceCell};

const URL: &str = "https://github.com/element-hq/element-call/releases/download/v0.30.2/element-call-embedded-0.30.2.tar.gz";
const SHA256: &str = "c6de817050f3f8b5fff3835ab675ae98c94d69fad599d2be49f880fd228bde31";
const SIZE: usize = 10_603_113;
type Assets = HashMap<String, Bytes>;
static ASSETS: OnceCell<Assets> = OnceCell::const_new();

fn verified(data: &[u8]) -> Option<Assets> {
    if data.len() != SIZE || format!("{:x}", Sha256::digest(data)) != SHA256 {
        return None;
    }
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(data));
    let mut files = Assets::new();
    let mut remaining = 20 * 1024 * 1024_u64;
    for entry in archive.entries().ok()? {
        let mut file = entry.ok()?;
        if !file.header().entry_type().is_file() {
            continue;
        }
        let path = file.path().ok()?;
        let name = path
            .strip_prefix("element-call-embedded-0.30.2")
            .ok()?
            .to_str()?;
        if name.ends_with(".map") {
            continue;
        }
        remaining = remaining.checked_sub(file.size())?;
        let key = format!("/{name}");
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        files.insert(key, bytes.into());
    }
    files.contains_key("/index.html").then_some(files)
}

fn cache_path() -> Option<PathBuf> {
    if cfg!(test) || !cfg!(any(target_os = "macos", target_os = "windows")) {
        return None;
    }
    Some(
        dirs::cache_dir()?
            .join("ElementNative")
            .join("ElementCall")
            .join(format!("{SHA256}.tar.gz")),
    )
}

fn cached(path: &Path) -> Option<Assets> {
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() != SIZE as u64 {
        return None;
    }
    let mut bytes = Vec::with_capacity(SIZE);
    file.take(SIZE as u64 + 1).read_to_end(&mut bytes).ok()?;
    verified(&bytes)
}

fn save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.persist(path)?;
    Ok(())
}

async fn load(
    path: Option<PathBuf>,
    fetch: impl Future<Output = Option<Vec<u8>>>,
) -> Option<Assets> {
    if let Some(cache) = path.clone()
        && let Ok(Some(files)) = tokio::task::spawn_blocking(move || cached(&cache)).await
    {
        return Some(files);
    }
    let bytes = fetch.await?;
    tokio::task::spawn_blocking(move || {
        let files = verified(&bytes)?;
        if let Some(path) = path {
            // A read-only cache must not prevent a verified call.
            let _ = save(&path, &bytes);
        }
        Some(files)
    })
    .await
    .ok()?
}

async fn download() -> Option<Vec<u8>> {
    #[cfg(test)]
    if let Some(path) = std::env::var_os("ELEMENT_CALL_ARCHIVE") {
        return std::fs::read(path).ok();
    }
    let mut response = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(180))
        .build()
        .ok()?
        .get(URL)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mut bytes = Vec::with_capacity(SIZE);
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > SIZE - bytes.len() {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

pub(super) async fn serve(listener: TcpListener, parent: String) {
    let Ok(host) = listener.local_addr() else {
        return;
    };
    let host = host.to_string();
    let policy = format!(
        "frame-ancestors {parent}; script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; worker-src 'self' blob:; base-uri 'none'; object-src 'none'"
    );
    let (failed, mut errors) = tokio::sync::mpsc::channel(1);
    let app = Router::new().fallback(move |request: Request| {
        let host = host.clone();
        let policy = policy.clone();
        let failed = failed.clone();
        async move {
            if request
                .headers()
                .get(header::HOST)
                .is_none_or(|v| v != host.as_str())
            {
                return Err(StatusCode::FORBIDDEN);
            }
            let path = match request.uri().path() {
                "/room" => "/index.html",
                path if path.starts_with("/assets/") => path,
                _ => return Err(StatusCode::NOT_FOUND),
            };
            let files = ASSETS
                .get_or_try_init(|| async { load(cache_path(), download()).await.ok_or(()) })
                .await
                .map_err(|_| {
                    let _ = failed.try_send(());
                    StatusCode::BAD_GATEWAY
                })?;
            let bytes = files.get(path).ok_or(StatusCode::NOT_FOUND)?;
            Ok((
                [
                    (
                        header::CONTENT_TYPE,
                        mime_guess::from_path(path)
                            .first_or_octet_stream()
                            .to_string(),
                    ),
                    (header::CONTENT_SECURITY_POLICY, policy),
                    (header::CACHE_CONTROL, "no-store".into()),
                    (header::REFERRER_POLICY, "no-referrer".into()),
                ],
                bytes.clone(),
            )
                .into_response())
        }
    });
    tokio::select! {
        _ = axum::serve(listener, app).into_future() => (),
        _ = errors.recv() => (),
    }
}

#[test]
fn reject_wrong_archive_before_decompression() {
    assert!(verified(&vec![0; SIZE]).is_none());
}

#[tokio::test]
#[ignore = "downloads official embedded release unless ELEMENT_CALL_ARCHIVE is set"]
async fn check_element_release() {
    let files = load(cache_path(), download())
        .await
        .expect("could not verify Element Call");
    let js = std::str::from_utf8(&files["/assets/index-Ns455TPR.js"]).unwrap();
    for marker in [
        "io.element.join",
        "io.element.device_mute",
        "m.rtc.encryption_key",
        "start_call_voice",
    ] {
        assert!(js.contains(marker), "{marker}");
    }
}

#[tokio::test]
async fn incomplete_or_modified_archive_is_never_cached() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("widget.tar.gz");
    for bytes in [vec![0; 17], vec![0; SIZE]] {
        assert!(
            load(Some(path.clone()), async { Some(bytes) })
                .await
                .is_none()
        );
        assert!(!path.exists());
    }
}

#[tokio::test]
#[ignore = "requires official embedded release archive"]
async fn cache_survives_restart_and_rechecks_bytes() {
    use std::fs;
    let verified = fs::read(std::env::var_os("ELEMENT_CALL_ARCHIVE").unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("widget.tar.gz");
    let fetch = || async { Some(verified.clone()) };
    assert!(load(Some(path.clone()), fetch()).await.is_some());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    assert!(
        load(Some(path.clone()), async {
            panic!("cache hit fetched again")
        })
        .await
        .is_some()
    );

    let mut modified = verified.clone();
    modified[SIZE - 1] ^= 1;
    for invalid in [&modified[..], &verified[..SIZE - 1]] {
        fs::write(&path, invalid).unwrap();
        assert!(load(Some(path.clone()), async { None }).await.is_none());
        assert!(load(Some(path.clone()), fetch()).await.is_some());
        assert_eq!(fs::read(&path).unwrap(), verified);
    }
    let other = dir.path().join("other-version.tar.gz");
    assert!(load(Some(other), async { None }).await.is_none());
    assert!(load(Some(path.join("unwritable")), fetch()).await.is_some());
    assert!(load(None, fetch()).await.is_some());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

    let blocked = dir.path().join("directory");
    fs::create_dir(&blocked).unwrap();
    assert!(load(Some(blocked.clone()), fetch()).await.is_some());
    assert!(blocked.is_dir());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}
