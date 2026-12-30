//! In-process commands only. Swift copies borrowed buffers before returning.
#![cfg(target_os = "macos")]

use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

#[link(name = "CallMedia")]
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
}

static NEXT: AtomicU64 = AtomicU64::new(1);
static ACTIVE: Mutex<Option<(u64, UnboundedSender<Event>)>> = Mutex::new(None);

extern "C" fn notify(id: u64, code: i32) {
    let event = match code {
        1 => Event::Connected,
        12 => Event::Roster,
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
    if let Ok(active) = ACTIVE.lock()
        && let Some((attempt, sender)) = active.as_ref()
        && *attempt == id
    {
        let _ = sender.send(event);
    }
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
        *active = Some((id, tx));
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
    pub fn focus(&self) {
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
        assert!(rx.try_recv().is_err());
        notify(new.0, 2);
        assert_eq!(rx.try_recv(), Ok(Event::Muted));
    }
}

#[cfg(debug_assertions)]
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
