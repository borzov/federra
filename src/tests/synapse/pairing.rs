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
        compare(a, b, &left, &right, answer);
        assert_eq!(trusted(), Some(answer == CheckAnswer::Match));
    }
}

#[test]
#[ignore = "requires an isolated local Synapse"]
fn contact_verification() {
    let dir = tempfile::tempdir().unwrap();
    let port = std::env::var("ELEMENT_TEST_PORT").unwrap().parse().unwrap();
    let login = |name: &str| {
        device(
            port,
            name,
            &dir.path().join(name),
            &uuid::Uuid::new_v4().to_string(),
            None,
        )
    };
    let a = login("dana");
    let b = login("erin");
    wait(&a);
    wait(&b);
    let from = a.client.user_id().unwrap().to_string();
    let to = b.client.user_id().unwrap().to_string();
    let room = a.start_chat(to.clone(), None).unwrap();
    until(|| {
        b.cached_chats()
            .unwrap()
            .iter()
            .any(|r| r.id == room && r.invited)
    });
    b.respond_to_invite(room.clone(), true).unwrap();
    b.enqueue_message(room.clone(), "hello".into(), None)
        .unwrap();
    until(|| {
        a.history(room.clone())
            .unwrap()
            .iter()
            .any(|p| p.body == "hello")
    });
    let trusted = |expected| {
        a.user_verified(to.clone()) == Some(expected)
            && b.user_verified(from.clone()) == Some(expected)
    };
    until(|| trusted(false));
    assert!(a.verify_user(from.clone()).is_err());
    for answer in [
        CheckAnswer::Cancel,
        CheckAnswer::Mismatch,
        CheckAnswer::Match,
    ] {
        // Exercise the same stack budget as an iOS worker calling through UniFFI.
        let left = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(512 * 1024)
                .spawn_scoped(scope, || a.verify_user(to.clone()).unwrap())
                .unwrap()
                .join()
                .unwrap()
        });
        assert!(!left.answer(CheckAnswer::Match));
        until(|| !b.pending_contacts().is_empty());
        let request = b.pending_contacts().pop().unwrap();
        assert_eq!(request.user_id, from);
        until(|| {
            b.history(room.clone())
                .unwrap()
                .iter()
                .any(|p| p.id == request.flow_id && p.body == tr::emoji_verification())
        });
        let mut stale = request.clone();
        stale.flow_id.push('!');
        assert!(b.accept_contact(stale).is_err());
        if answer == CheckAnswer::Cancel {
            assert!(left.answer(answer));
            assert!(matches!(next(&a, &left), CheckState::Cancelled));
            until(|| b.pending_contacts().is_empty());
            assert!(b.accept_contact(request).is_err());
        } else {
            let right = b.accept_contact(request).unwrap();
            assert!(b.pending_contacts().is_empty());
            compare(&a, &b, &left, &right, answer);
        }
        until(|| trusted(answer == CheckAnswer::Match));
    }

    // The same physical phone receives pushes for two accounts on this server.
    let pushers = |s: &Session| {
        s.runtime
            .block_on(async {
                s.client
                    .send(ruma::api::client::push::get_pushers::v3::Request::new())
                    .await
            })
            .unwrap()
            .pushers
            .len()
    };
    for s in [&a, &b] {
        let settings = s.set_delivery(Delivery::Hidden).unwrap();
        s.register_apns(
            "https://127.0.0.1:1/_matrix/push/v1/notify".into(),
            "org.example.test".into(),
            "dGVzdA==".into(),
            settings.tag,
        )
        .unwrap();
    }
    assert_eq!((pushers(&a), pushers(&b)), (1, 1));
    let tag = b.notice_settings().unwrap().tag;
    assert!(
        b.check_notice_target(a.notice_settings().unwrap().tag, room.clone())
            .is_err()
    );
    assert!(
        b.check_notice_target(tag.clone(), "!absent:localhost".into())
            .is_err()
    );
    b.check_notice_target(tag.clone(), room.clone()).unwrap();
    assert!(
        b.apply_notice(&tag, room, "$absent".into(), NoticeAction::Mute)
            .is_err()
    );
    a.logout().unwrap();
    let other = device(
        port,
        "dana",
        &dir.path().join("other"),
        &uuid::Uuid::new_v4().to_string(),
        None,
    );
    assert_eq!((pushers(&other), pushers(&b)), (0, 1));
    b.set_delivery(Delivery::Off).unwrap();
    assert_eq!(pushers(&b), 0);
}

fn compare(a: &Session, b: &Session, left: &DeviceCheck, right: &DeviceCheck, answer: CheckAnswer) {
    if answer != CheckAnswer::Cancel {
        let CheckState::Compare { symbols, .. } = next(a, left) else {
            panic!("no challenge")
        };
        assert_eq!(symbols.len(), 7);
        assert!(matches!(next(b,right),CheckState::Compare{symbols:remote, ..} if symbols==remote));
    }
    assert!(left.answer(answer));
    if answer == CheckAnswer::Match {
        assert!(matches!(next(a, left), CheckState::Confirmed));
        assert!(right.answer(answer));
        assert!(matches!(next(a, left), CheckState::Done));
        let mut state = next(b, right);
        if matches!(state, CheckState::Confirmed) {
            state = next(b, right);
        }
        assert!(matches!(state, CheckState::Done));
    } else {
        assert!(matches!(next(a, left), CheckState::Cancelled));
        assert!(matches!(next(b, right), CheckState::Cancelled));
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
