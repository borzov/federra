//! Windows starts another process for a protocol link. Forward only navigation,
//! never a notification tag, reply or other action, to the running window.
use super::{Request, Sender, link};
use std::{
    fs, io,
    net::{Ipv4Addr, UdpSocket},
    path::Path,
};

const MAX_URL: usize = 4096;

pub(crate) fn forward(dir: &Path, tx: Sender<Request>, arg: Option<&str>) -> io::Result<bool> {
    element_native::private_dir(dir)?;
    let guard = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("window.lock"))?;
    let endpoint = dir.join("window.endpoint");
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    match guard.try_lock() {
        Ok(()) => {
            let nonce = uuid::Uuid::new_v4();
            fs::write(endpoint, format!("{} {nonce}", socket.local_addr()?.port()))?;
            std::thread::spawn(move || {
                let _guard = guard;
                let mut buf = [0; MAX_URL + 17];
                while let Ok((len, _)) = socket.recv_from(&mut buf) {
                    if len == buf.len() {
                        continue;
                    }
                    let Some(data) = buf[..len].strip_prefix(nonce.as_bytes()) else {
                        continue;
                    };
                    if tx.is_closed() {
                        break;
                    }
                    if data.is_empty() {
                        let _ = tx.try_send(Request::Activate);
                    } else if let Ok(url) = std::str::from_utf8(data) {
                        link(&tx, url.into());
                    }
                }
            });
            Ok(false)
        }
        Err(fs::TryLockError::WouldBlock) => {
            let data = fs::read_to_string(endpoint)?;
            let invalid = || io::Error::from(io::ErrorKind::InvalidData);
            let (port, token) = data.split_once(' ').ok_or_else(invalid)?;
            let port = port.parse::<u16>().map_err(|_| invalid())?;
            let mut packet = uuid::Uuid::parse_str(token)
                .map_err(|_| invalid())?
                .as_bytes()
                .to_vec();
            if let Some(url) = arg
                && url.len() <= MAX_URL
                && (element_native::linked_target(url).is_some()
                    || element_native::Manage::preview_link(url).is_some())
            {
                packet.extend_from_slice(url.as_bytes());
            }
            socket.send_to(&packet, (Ipv4Addr::LOCALHOST, port))?;
            Ok(true)
        }
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

#[test]
fn second_launch_only_forwards_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    assert!(!forward(dir.path(), tx.clone(), None).unwrap());
    assert!(
        forward(
            dir.path(),
            tx.clone(),
            Some("matrix:roomid/abc:server/e/event")
        )
        .unwrap()
    );
    assert!(
        forward(
            dir.path(),
            tx.clone(),
            Some("matrix:roomid/abc:server?action=join&via=example.org")
        )
        .unwrap()
    );
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(3),async {
            assert!(matches!(rx.recv().await, Some(Request::Open(t)) if t.room == "!abc:server" && t.event.as_deref()==Some("$event") && t.tag.is_none()));
            assert!(matches!(rx.recv().await, Some(Request::Preview(element_native::Manage::PreviewSpace{address,via})) if address=="!abc:server" && via==["example.org"]));
        }).await.unwrap()
    });
    drop(rx);
    assert!(forward(dir.path(), tx, None).unwrap());
}
