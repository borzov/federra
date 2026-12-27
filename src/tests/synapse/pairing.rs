use super::*;

#[track_caller]
pub(super) fn until(mut condition: impl FnMut() -> bool) {
    for _ in 0..150 {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("verification timed out");
}

fn next(s: &Session, check: &DeviceCheck) -> CheckState {
    s.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(15), check.next())
            .await
            .unwrap()
            .unwrap()
    })
}

pub(super) fn verify_pair(a: &Session, b: &Session) {
    let from = a.client.device_id().unwrap().to_string();
    let to = b.client.device_id().unwrap().to_string();
    let trusted = || {
        a.runtime.block_on(async {
            a.client
                .encryption()
                .get_device(a.client.user_id().unwrap(), b.client.device_id().unwrap())
                .await
                .unwrap()
                .map(|d| d.is_verified())
        })
    };
    until(|| trusted().is_some());
    for answer in [
        CheckAnswer::Cancel,
        CheckAnswer::Mismatch,
        CheckAnswer::Match,
    ] {
        assert_eq!(trusted(), Some(false));
        let left = a.verify_device(to.clone(), CheckMode::Emoji).unwrap();
        assert!(!left.answer(CheckAnswer::Match));
        until(|| b.sync_feed().pending_device().as_ref() == Some(&from));
        let right = b.verify_device(from.clone(), CheckMode::Emoji).unwrap();
        if answer != CheckAnswer::Cancel {
            let CheckState::Compare { symbols, .. } = next(a, &left) else {
                panic!("no challenge")
            };
            assert_eq!(symbols.len(), 7);
            assert!(
                matches!(next(b,&right),CheckState::Compare{symbols:remote, ..} if symbols==remote)
            );
        }
        assert!(left.answer(answer));
        if answer == CheckAnswer::Match {
            assert!(matches!(next(a, &left), CheckState::Confirmed));
            assert!(right.answer(answer));
            assert!(matches!(next(a, &left), CheckState::Done));
            let mut state = next(b, &right);
            if matches!(state, CheckState::Confirmed) {
                state = next(b, &right);
            }
            assert!(matches!(state, CheckState::Done));
            assert_eq!(trusted(), Some(true));
        } else {
            assert!(matches!(next(a, &left), CheckState::Cancelled));
            assert!(matches!(next(b, &right), CheckState::Cancelled));
        }
    }
}

pub(super) fn verify_qr(a: &Session, b: &Session) {
    let from = a.client.device_id().unwrap().to_string();
    let to = b.client.device_id().unwrap().to_string();
    let trusted = || {
        a.devices()
            .unwrap()
            .iter()
            .any(|d| d.id == to && d.verified)
    };
    until(|| {
        a.runtime.block_on(async {
            a.client
                .encryption()
                .get_device(a.client.user_id().unwrap(), b.client.device_id().unwrap())
                .await
                .unwrap()
                .is_some()
        })
    });
    assert!(!trusted());
    let mut previous = None;
    for cancel in [true, false] {
        let display = a.verify_device(to.clone(), CheckMode::ShowQr).unwrap();
        assert!(!display.answer(CheckAnswer::Match));
        until(|| b.sync_feed().pending_device().as_ref() == Some(&from));
        let request = b.sync_feed().pending().unwrap();
        assert!(b.sync_feed().check_modes(from.clone()) == [CheckMode::ScanQr]);
        assert!(b.verify_device(from.clone(), CheckMode::Emoji).is_err());
        let scan = b.verify_device(from.clone(), CheckMode::ScanQr).unwrap();
        assert!(matches!(next(b, &scan), CheckState::Scan));
        let CheckState::Qr { width, modules } = next(a, &display) else {
            panic!("no QR code")
        };
        assert_eq!(modules.len(), (width * width) as usize);
        assert!(!display.answer(CheckAnswer::Match));
        let flow = a.runtime.block_on(async {
            a.client
                .encryption()
                .get_verification(a.client.user_id().unwrap(), request.flow_id())
                .await
                .unwrap()
                .qr()
                .unwrap()
        });
        let payload = flow.to_bytes().unwrap();
        #[cfg(target_os = "macos")]
        let scanned = read_grid(&modules);
        #[cfg(not(target_os = "macos"))]
        let scanned = payload.clone();
        if let Some(stale) = previous.take() {
            assert!(!scan.scan(stale));
        }
        if cancel {
            previous = Some(payload.clone());
        }
        assert!(!scan.scan(b"not a verification".to_vec()));
        assert!(!display.scan(payload.clone()));
        assert!(scan.scan(scanned), "scanner did not accept displayed code");
        assert!(!scan.scan(payload));
        assert!(matches!(next(a, &display), CheckState::Scanned));
        assert!(!trusted());
        if cancel {
            assert!(display.answer(CheckAnswer::Cancel));
            assert!(matches!(next(a, &display), CheckState::Cancelled));
            let mut state = next(b, &scan);
            if matches!(state, CheckState::Confirmed) {
                state = next(b, &scan);
            }
            assert!(matches!(state, CheckState::Cancelled));
            assert!(!trusted());
            continue;
        }
        assert!(display.answer(CheckAnswer::Match));
        for (client, check) in [(a, display), (b, scan)] {
            let mut state = next(client, &check);
            if matches!(state, CheckState::Confirmed) {
                state = next(client, &check);
            }
            assert!(matches!(state, CheckState::Done));
        }
        until(trusted);
    }
}

// Exercise the same binary payload API used by the iPhone scanner, without taking a photo.
#[cfg(target_os = "macos")]
fn read_grid(modules: &[u8]) -> Vec<u8> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let mut child = Command::new("swift")
        .arg("scripts/decode-test-qr.swift")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(modules).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "Vision failed to decode test QR");
    result.stdout
}
