// A separate main loop for each LiveKit instance. Only anonymous pipes carry test credentials.
use crate::calls::native::keys::Key;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

pub(super) struct Probe {
    child: Child,
    pipe: ChildStdin,
    stream: std::io::Lines<BufReader<ChildStdout>>,
}

impl Probe {
    pub(super) fn new() -> Self {
        let mut child = Command::new(std::env::var_os("FEDERRA_AUDIO_PROBE").unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env_remove("ELEMENT_TEST_PASSWORD")
            .spawn()
            .unwrap();
        let pipe = child.stdin.take().unwrap();
        let stream = BufReader::new(child.stdout.take().unwrap()).lines();
        Self {
            child,
            pipe,
            stream,
        }
    }
    pub(super) fn connect(
        &mut self,
        url: &str,
        jwt: &str,
        room: &matrix_sdk::Room,
        local: &str,
        remote: &str,
    ) {
        assert!(
            [url, jwt, local, remote]
                .iter()
                .all(|s| !s.chars().any(|c| c.is_control() || c.is_whitespace()))
        );
        let name = crate::calls::native::sticky::room_name(room);
        let peer = u8::from(room.own_user_id().localpart() == "peer");
        writeln!(
            self.pipe,
            "start {url} {jwt} {name} {local} {remote} {peer}"
        )
        .unwrap();
        assert_eq!(self.result("start"), 0);
    }
    fn result(&mut self, action: &str) -> i32 {
        let value = self
            .stream
            .by_ref()
            .find_map(|r| r.ok()?.strip_prefix("rtc ")?.parse::<i32>().ok())
            .unwrap();
        println!("audio {action} {value}");
        value
    }
    pub(super) fn command(&mut self, action: &str) -> i32 {
        writeln!(self.pipe, "{action}").unwrap();
        self.result(action)
    }
    pub(super) fn install(&mut self, action: &str, index: u8, bytes: &Key) {
        writeln!(self.pipe, "{action} {index} {}", bytes.len()).unwrap();
        self.pipe.write_all(bytes.as_slice()).unwrap();
        assert_eq!(self.result(action), 0);
    }
    pub(super) fn quit(mut self) {
        writeln!(self.pipe, "quit").unwrap();
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
