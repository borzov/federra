// Standalone process for LiveKit's global manual audio mode. The main queue must run.
use std::ffi::{CString, c_char};
use std::io::{self, BufRead, Read};

#[link(name = "AudioProbe")]
unsafe extern "C" {
    fn rtc_start(
        id: u64,
        url: *const c_char,
        jwt: *const c_char,
        room: *const c_char,
        local: *const c_char,
        remote: *const c_char,
        peer: i32,
    ) -> i32;
    fn rtc_key(id: u64, local: i32, index: i32, bytes: *const u8, count: i32) -> i32;
    fn rtc_publish(id: u64) -> i32;
    fn rtc_share(id: u64, enabled: i32) -> i32;
    fn rtc_window(id: u64) -> i32;
    fn rtc_reconnect(id: u64, end: i32) -> i32;
    fn rtc_screen(id: u64) -> i32;
    fn rtc_changes(id: u64) -> i32;
    fn rtc_heard(id: u64) -> i32;
    fn rtc_stop(id: u64) -> i32;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRunLoopRunInMode(mode: *const (), seconds: f64, once: u8) -> i32;
    static kCFRunLoopDefaultMode: *const ();
}

fn run() -> Option<()> {
    let mut input = io::stdin().lock();
    let mut id = 0;
    loop {
        let mut line = String::new();
        (&mut input).take(70000).read_line(&mut line).ok()?;
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        // SAFETY: All strings live through the call. rtc_key copies the checked byte count.
        let result = unsafe {
            match fields.as_slice() {
                ["start", url, token, room, local, remote, peer @ ("0" | "1")]
                    if *url == "ws://localhost:18710" =>
                {
                    id += 1;
                    let [url, jwt, room, local, remote] =
                        [url, token, room, local, remote].map(|s| CString::new(*s).ok());
                    rtc_start(
                        id,
                        url?.as_ptr(),
                        jwt?.as_ptr(),
                        room?.as_ptr(),
                        local?.as_ptr(),
                        remote?.as_ptr(),
                        i32::from(*peer == "1"),
                    )
                }
                [kind @ ("local" | "remote"), index, len @ ("16" | "32")] => {
                    let mut bytes = vec![0; len.parse().ok()?];
                    input.read_exact(&mut bytes).ok()?;
                    rtc_key(
                        id,
                        i32::from(*kind == "local"),
                        index.parse::<u8>().ok()?.into(),
                        bytes.as_ptr(),
                        bytes.len() as i32,
                    )
                }
                ["publish"] => rtc_publish(id),
                ["share"] => rtc_share(id, 1),
                ["unshare"] => rtc_share(id, 0),
                ["window"] => rtc_window(id),
                ["reconnect"] => rtc_reconnect(id, 0),
                ["cancel"] => rtc_reconnect(id, 1),
                ["screen"] => rtc_screen(id),
                ["changes"] => rtc_changes(id),
                ["heard"] => rtc_heard(id),
                ["stop"] => rtc_stop(id),
                ["quit"] => return Some(()),
                _ => return None,
            }
        };
        println!("rtc {result}");
    }
}

fn main() {
    std::thread::spawn(|| std::process::exit(i32::from(run().is_none())));
    // SAFETY: CoreFoundation exports the default mode for the process lifetime.
    loop {
        unsafe {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1.0, 0);
        }
    }
}
