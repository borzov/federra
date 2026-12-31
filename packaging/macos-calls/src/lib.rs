//! In-process commands only. Swift copies borrowed buffers before returning.
#![cfg(any(target_os = "macos", target_os = "ios"))]

use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

#[cfg_attr(target_os = "macos", link(name = "CallMedia"))]
unsafe extern "C" {
    fn federra_call_command(
        id: u64,
        command: i32,
        data: *const u8,
        length: usize,
        secret: *const u8,
        size: usize,
        callback: extern "C" fn(u64, i32),
    );
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    Connected,
    Roster,
    Muted,
    Speaking,
    Hangup,
    Failed,
    CameraDenied,
    Camera(bool),
    MicrophoneDenied,
    Reconnecting,
    Restored,
    Sharing(bool),
    RemoteVideo(bool),
}

static NEXT: AtomicU64 = AtomicU64::new(1);
struct Active {
    id: u64,
    sender: UnboundedSender<Event>,
    chat: bool,
}
static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);

extern "C" fn notify(id: u64, code: i32) {
    let Ok(mut active) = ACTIVE.lock() else {
        return;
    };
    let Some(call) = active.as_mut().filter(|call| call.id == id) else {
        return;
    };
    let event = match code {
        1 => Event::Connected,
        12 => Event::Roster,
        13 | 14 => Event::Sharing(code == 13),
        15 => {
            call.chat = true;
            return;
        }
        16 | 17 => Event::RemoteVideo(code == 16),
        2 => Event::Muted,
        3 => Event::Speaking,
        4 => Event::Hangup,
        6 => Event::CameraDenied,
        7 => Event::Reconnecting,
        8 => Event::Restored,
        9 => Event::MicrophoneDenied,
        10 | 11 => Event::Camera(code == 10),
        _ => Event::Failed,
    };
    let _ = call.sender.send(event);
}

pub struct Call(u64);

impl Call {
    pub fn reserve() -> Option<(Self, UnboundedReceiver<Event>)> {
        let mut active = ACTIVE.lock().ok()?;
        if active.is_some() {
            return None;
        }
        let (tx, rx) = unbounded_channel();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        *active = Some(Active {
            id,
            sender: tx,
            chat: false,
        });
        Some((Self(id), rx))
    }

    fn command(&self, code: i32, data: &[u8], secret: &[u8]) {
        // SAFETY: Swift takes a synchronous copy. The callback has static lifetime.
        unsafe {
            federra_call_command(
                self.0,
                code,
                data.as_ptr(),
                data.len(),
                secret.as_ptr(),
                secret.len(),
                notify,
            )
        }
    }

    pub fn connect(&self, config: &[u8], token: &str) {
        self.command(1, config, token.as_bytes());
    }
    pub fn key(&self, user: &str, index: u8, key: &[u8]) {
        self.command(256 + i32::from(index), user.as_bytes(), key);
    }
    pub fn publish(&self) {
        self.command(2, &[], &[]);
    }
    pub fn roster(&self, participants: &[u8]) {
        self.command(7, participants, &[]);
    }
    pub fn remove_peer(&self, identity: &str) {
        self.command(6, identity.as_bytes(), &[]);
    }
    pub fn stop_share(&self) {
        self.command(8, &[], &[]);
    }
    pub fn take_chat(&self) -> bool {
        ACTIVE.lock().is_ok_and(|mut active| {
            active
                .as_mut()
                .is_some_and(|call| call.id == self.0 && std::mem::take(&mut call.chat))
        })
    }
    pub fn minimize(&self) {
        self.command(9, &[], &[]);
    }
    pub fn focus(&self) {
        self.take_chat();
        self.command(3, &[], &[]);
    }
    pub fn microphone(&self, on: bool) {
        self.command(if on { 5 } else { 4 }, &[], &[]);
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        if let Ok(mut active) = ACTIVE.lock() {
            *active = None;
        }
        self.command(0, &[], &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_profile_cannot_end_or_unmute_new_attempt() {
        let (old, _) = Call::reserve().unwrap();
        assert!(Call::reserve().is_none());
        let id = old.0;
        drop(old);
        let (new, mut rx) = Call::reserve().unwrap();
        notify(id, 3);
        notify(id, 4);
        notify(id, 13);
        notify(id, 14);
        notify(id, 15);
        assert!(!new.take_chat());
        assert!(rx.try_recv().is_err());
        notify(new.0, 2);
        assert_eq!(rx.try_recv(), Ok(Event::Muted));
        notify(new.0, 13);
        assert_eq!(rx.try_recv(), Ok(Event::Sharing(true)));
        new.stop_share();
        new.stop_share();
        notify(new.0, 14);
        notify(new.0, 15);
        assert_eq!(rx.try_recv(), Ok(Event::Sharing(false)));
        assert!(new.take_chat());
        assert!(!new.take_chat());
        notify(new.0, 15);
        new.focus();
        assert!(!new.take_chat());
        notify(new.0, 16);
        notify(new.0, 17);
        assert_eq!(rx.try_recv(), Ok(Event::RemoteVideo(true)));
        assert_eq!(rx.try_recv(), Ok(Event::RemoteVideo(false)));
    }
}

#[cfg(all(target_os = "macos", debug_assertions))]
pub mod lab {
    #[link(name = "CallMedia")]
    unsafe extern "C" {
        fn federra_lab_init() -> i32;
        fn federra_lab_window(command: i32) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRunLoopRunInMode(mode: *const (), seconds: f64, once: u8) -> i32;
        static kCFRunLoopDefaultMode: *const ();
    }

    pub fn window(command: i32) -> i32 {
        // SAFETY: A worker thread synchronously queries the AppKit main queue.
        unsafe { federra_lab_window(command) }
    }

    pub fn start(run: fn()) {
        // SAFETY: Initialize manual rendering on the process main thread, before starting Rust.
        assert_eq!(unsafe { federra_lab_init() }, 0);
        std::thread::spawn(move || {
            std::process::exit(i32::from(std::panic::catch_unwind(run).is_err()))
        });
        loop {
            // SAFETY: The CoreFoundation run loop mode has static lifetime.
            unsafe {
                CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1.0, 0);
            }
        }
    }
}
