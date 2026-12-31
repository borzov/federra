//! Local clients with a GPUI test window and a real AppKit call window.
use super::*;
use element_native::CallPhase;
use federra_macos_calls::lab::window;
use gpui_kit::test::TestWindowExt;
use std::{
    io::{self, BufRead},
    time::{Duration, Instant},
};

fn until(mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(32));
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub(super) fn run() {
    let federated = std::env::args().nth(2).as_deref() == Some("--native-federated");
    let user = std::env::args().next_back().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut password = zeroize::Zeroizing::new(String::new());
    io::stdin().read_line(&mut password).unwrap();
    let (s, mut room) =
        element_native::call_lab_session(&user, federated, dir.path(), password.trim_end());
    drop(password);
    let call = || {
        let info = s.call_info().unwrap();
        if info.phase == CallPhase::Failed {
            let problem = s.call_problem(&info.id);
            let reason = [
                ("auth", tr::native_call_auth()),
                ("grant", tr::native_call_grant()),
                ("microphone", tr::allow_microphone_access_in_settings()),
                ("binding", tr::native_call_binding()),
                ("connection", tr::native_call_connection()),
                ("access", tr::native_call_denied()),
                ("transport", tr::native_call_transport()),
                ("keys", tr::native_call_keys()),
                ("media", tr::native_call_media()),
            ]
            .into_iter()
            .find(|(_, msg)| Some(*msg) == problem.as_deref())
            .map_or("other", |(label, _)| label);
            println!("failure {reason}");
        }
        info
    };
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (view, cx) = app.add_window_view(|w, cx| {
        let mut v = Messenger::new(w, cx);
        v.session = Some(s.clone());
        v.preview = true;
        v.restored = true;
        v.panel = Panel::Chats;
        v
    });
    macro_rules! click {
        ($name:expr) => {
            cx.update(|w, cx| {
                let name = $name;
                w.render_frame(cx);
                assert!(w.try_find(name).is_some());
                w.click(name, cx);
            })
        };
    }
    println!("lab ready");
    for line in io::stdin().lock().lines() {
        let command = line.unwrap();
        match command.as_str() {
            "group" => {
                room = s
                    .start_chat(
                        "@peer:localhost:8448 @third:localhost:8448".into(),
                        Some("Lab".into()),
                    )
                    .unwrap()
            }
            "create" => {
                let peer = if federated {
                    "@peer:bob.test"
                } else {
                    "@peer:localhost:8448"
                };
                room = s.start_chat(peer.into(), None).unwrap();
            }
            "join" => {
                until(|| s.cached_chats().unwrap().iter().any(|c| c.invited));
                room = s
                    .cached_chats()
                    .unwrap()
                    .into_iter()
                    .find(|c| c.invited)
                    .unwrap()
                    .id;
                s.respond_to_invite(room.clone(), true).unwrap();
                until(|| {
                    s.cached_chats()
                        .unwrap()
                        .iter()
                        .any(|c| c.id == room && !c.invited && c.encrypted)
                });
            }
            "dial" | "dial-video" | "answer" | "answer-audio" | "abort" | "denied" | "openid" => {
                if command.starts_with("answer") {
                    until(|| {
                        s.call_info()
                            .is_some_and(|c| c.phase == CallPhase::Incoming)
                    });
                } else {
                    until(|| s.call_info().is_none());
                }
                cx.update(|w, cx| {
                    view.update(cx, |v, cx| {
                        v.rooms = s.cached_chats().unwrap();
                        v.current = Some(v.rooms.iter().find(|c| c.id == room).unwrap().clone());
                        v.rooms_only = false;
                        v.draft.update(cx, |f, cx| f.set_value("draft 👋", w, cx));
                        cx.notify();
                    })
                });
                if command == "denied" {
                    cx.update(|w, cx| {
                        w.render_frame(cx);
                        assert!(w.try_find("voice-call").is_none());
                        view.update(cx, |v, cx| v.offer_call(false, None, w, cx));
                    });
                    until(|| s.call_info().unwrap().phase == CallPhase::Failed);
                    assert_eq!(
                        s.call_problem(&s.call_info().unwrap().id).as_deref(),
                        Some(tr::native_call_denied())
                    );
                    assert_eq!(window(0), 0);
                    println!("lab ok");
                    continue;
                }
                click!(match command.as_str() {
                    "answer" => "accept-call",
                    "answer-audio" => "accept-audio",
                    "dial-video" => "video-call",
                    _ => "voice-call",
                });
                let fallback = std::env::var("FEDERRA_TEST_SFU_FAILURE").as_deref() == Ok("1");
                if federated
                    && (if fallback {
                        user == "peer"
                    } else {
                        command.starts_with("answer")
                    })
                {
                    until(|| s.call_service_request(call().id).is_some());
                    let expected = if user == "peer" { 18709 } else { 18719 };
                    assert_eq!(
                        s.call_service_request(call().id),
                        Some(format!("http://localhost:{expected}/"))
                    );
                    click!("approve-service");
                }
                if command == "openid" {
                    until(|| s.call_info().unwrap().phase == CallPhase::Failed);
                    assert_eq!(
                        s.call_problem(&s.call_info().unwrap().id).as_deref(),
                        Some(tr::native_call_auth())
                    );
                    assert_eq!(window(0), 0);
                    assert_eq!(window(18), 0);
                    println!("lab ok");
                    continue;
                }
                assert!(s.switch_blocked());
                cx.update(|_, cx| view.update(cx, |v, _| assert!(!v.can_record())));
                if command == "abort" {
                    click!("end-call");
                    assert!(!s.switch_blocked());
                    println!("lab ok");
                    continue;
                }
                assert!(
                    s.start_macos_call(room.clone(), String::new(), None, false, None)
                        .is_err()
                );
            }
            "active" => until(|| {
                let c = call();
                assert_ne!(c.phase, CallPhase::Failed);
                c.phase == CallPhase::Active
                    && s.call_microphone(&c.id) == Some(true)
                    && window(0) == 1
            }),
            "restore" => {
                let id = call().id;
                window(1);
                // The GPUI test clock doesn't advance the desktop timer.
                cx.update(|w, cx| view.update(cx, |v, cx| v.follow_call_chat(w, cx)));
                until(|| window(0) == 2);
                cx.update(|w, cx| {
                    view.update(cx, |v, cx| {
                        let mut other = v.current.clone().unwrap();
                        other.id = "!draft:localhost".into();
                        v.switch_draft(&other.id, w, cx);
                        v.current = Some(other);
                        cx.notify();
                    })
                });
                click!("call-tab");
                click!("call-chat");
                cx.update(|_, cx| {
                    view.update(cx, |v, cx| {
                        assert!(v.current.as_ref().is_some_and(|c| c.id == room));
                        assert_eq!(v.draft.read(cx).value().as_ref(), "draft 👋");
                    })
                });
                until(|| window(0) == 1);
                assert!(call().id == id && call().phase == CallPhase::Active);
            }
            "mute" | "unmute" => {
                let enabled = command == "unmute";
                let id = call().id;
                click!("call-mic");
                until(|| s.call_microphone(&id) == Some(enabled));
            }
            "share-wait" => {
                assert_eq!(window(20), 0);
                until(|| window(21) == 1);
                std::thread::sleep(Duration::from_millis(300));
            }
            "share-resume" => {
                assert_eq!(window(22), 0);
                until(|| window(12) == 1);
            }
            "revoke" | "unpublish" => {
                assert_eq!(window(if command == "revoke" { 19 } else { 23 }), 0);
                until(|| window(12) == -2);
            }
            "share" | "stop-share" | "close-source" => {
                let starting = command == "share";
                if starting {
                    assert!(matches!(window(12), 0 | -2));
                } else {
                    assert_eq!(window(12), 1);
                }
                if command == "stop-share" {
                    until(|| s.call_sharing(&call().id));
                    click!("stop-share");
                } else {
                    assert_eq!(window(if command == "close-source" { 17 } else { 11 }), 0);
                }
                until(|| {
                    let state = window(12);
                    assert!(state >= 0);
                    state == i32::from(starting) && s.call_sharing(&call().id) == starting
                });
            }
            "shared" => {
                let (frames, changes) = (window(13), window(14));
                until(|| {
                    assert_eq!(window(15), 0);
                    window(13) >= frames + 8 && window(14) >= changes + 4 && window(16) == 1
                });
                println!(
                    "share {} {} {}",
                    window(13) - frames,
                    window(14) - changes,
                    window(15)
                );
                continue;
            }
            "no-share" => {
                until(|| window(16) == 0);
                let frames = window(13);
                std::thread::sleep(Duration::from_millis(650));
                assert_eq!(window(13), frames);
                assert_eq!(window(15), 0);
            }
            "camera-wait" => {
                assert_eq!(window(10), 0);
                until(|| window(8) == 1);
                // Let LiveKit enter publication and wait for the first frame.
                std::thread::sleep(Duration::from_millis(300));
            }
            "camera-resume" => {
                assert_eq!(window(9), 0);
                until(|| call().video);
            }
            "camera" => {
                let before = call().video;
                assert_eq!(window(3), 0);
                until(|| call().video != before);
            }
            "remote-only" => {
                let initial = window(4);
                until(|| {
                    window(4) >= initial + 10
                        && window(7) == 3
                        && !call().video
                        && s.call_remote_video(&call().id)
                });
            }
            "reconnect" | "end-reconnecting" => {
                let end = command == "end-reconnecting";
                assert_eq!(window(if end { 27 } else { 26 }), 0);
                if end {
                    until(|| window(29) == 1);
                } else {
                    until(|| window(28) == 1 && call().phase == CallPhase::Active);
                }
            }
            "pair" | "trio" => {
                let count = if command == "trio" { 2 } else { 1 };
                until(|| window(24) == count && call().phase == CallPhase::Active);
                println!("roster {count} {}", window(25));
                continue;
            }
            "from-native" | "from-peer" | "from-third" => {
                let base = match command.as_str() {
                    "from-native" => 30,
                    "from-peer" => 33,
                    _ => 36,
                };
                // A reconnect can replace both tracks while sampling. Restart the interval on replacement.
                let mut start = None;
                let mut delta = (0, 0, 0);
                until(|| {
                    let version = window(39);
                    let (a, b, c) = (window(base), window(base + 1), window(base + 2));
                    if a < 0 || b < 0 || c < 0 || window(39) != version {
                        start = None;
                        return false;
                    }
                    let (v, x, y, z) = *start.get_or_insert((version, a, b, c));
                    if version != v {
                        start = None;
                        return false;
                    }
                    delta = (a - x, b - y, c - z);
                    delta.0 >= 10 && delta.1 >= 3 && delta.2 >= 20
                });
                println!("media {} {} {}", delta.0, delta.1, delta.2);
                continue;
            }
            "video" => {
                let (frames, changes, heard) = (window(4), window(5), window(6));
                until(|| {
                    window(4) >= frames + 10
                        && window(5) >= changes + 3
                        && window(6) > heard + 15
                        && window(7) == 1
                });
                println!(
                    "media {} {} {}",
                    window(4) - frames,
                    window(5) - changes,
                    window(6) - heard
                );
                continue;
            }
            "audio" => {
                let heard = window(6);
                until(|| window(6) >= heard + 20);
            }
            "silence" => {
                std::thread::sleep(Duration::from_millis(900));
                let heard = window(6);
                assert!(heard >= 20);
                std::thread::sleep(Duration::from_millis(900));
                assert_eq!(window(6), heard);
            }
            "no-video" => {
                until(|| window(7) == 0);
                let frames = window(4);
                std::thread::sleep(Duration::from_millis(450));
                assert_eq!(window(4), frames);
            }
            "cancel-switch" => {
                let id = call().id;
                cx.update(|w, cx| view.update(cx, |v, cx| v.request_profile(None, false, w, cx)));
                assert!(cx.has_pending_prompt());
                cx.simulate_prompt_answer(tr::cancel());
                cx.run_until_parked();
                assert!(call().id == id && s.switch_blocked() && window(0) == 1);
            }
            "logout" => cx.update(|w, cx| {
                view.update(cx, |v, cx| {
                    v.sign_out(false, w, cx);
                    assert!(!s.switch_blocked() && v.busy);
                })
            }),
            "close" => {
                window(2);
            }
            "end" => {
                click!("end-call");
            }
            "lock" => cx.update(|w, cx| {
                view.update(cx, |v, cx| {
                    v.privacy.enabled = true;
                    v.lock_screen(w, cx);
                    assert!(v.privacy.locked);
                })
            }),
            "ended" => until(|| !s.switch_blocked() && window(0) == 0 && window(18) == 0),
            "quit" => return,
            _ => panic!(),
        }
        println!("lab ok");
    }
}
