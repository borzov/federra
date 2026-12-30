use crate::{Session, SyncFeed};
use matrix_sdk::Room;
use ruma::events::{
    AnySyncMessageLikeEvent,
    rtc::notification::{CallIntent, NotificationType},
};
use std::collections::VecDeque;
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, PartialEq)]
pub(super) enum Control {
    Focus,
    Microphone(bool),
}

pub(super) fn now() -> u64 {
    ruma::MilliSecondsSinceUnixEpoch::now().get().into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CallPhase {
    Incoming,
    Outgoing,
    Connecting,
    Active,
    Reconnecting,
    Ended,
    Missed,
    Declined,
    Failed,
    Untrusted,
}

impl CallPhase {
    fn terminal(self) -> bool {
        matches!(
            self,
            Self::Ended | Self::Missed | Self::Declined | Self::Failed | Self::Untrusted
        )
    }
}

#[derive(Clone, uniffi::Record)]
pub struct CallInfo {
    pub id: String,
    pub room: String,
    pub phase: CallPhase,
    pub video: bool,
    pub seconds: u64,
}

#[derive(Default)]
pub(crate) struct Line {
    pub(crate) background: bool,
    current: Option<CallInfo>,
    pub(super) caller: String,
    #[cfg(native_calls)]
    pub(super) direct: Option<super::native::direct::Direct>,
    #[cfg(native_calls)]
    pub(super) media: Option<federra_macos_calls::Call>,
    #[cfg(native_calls)]
    pub(super) problem: Option<&'static str>,
    #[cfg(native_calls)]
    pub(super) sharing: bool,
    #[cfg(native_calls)]
    pub(super) remote_video: bool,
    #[cfg(any(native_calls, all(test, target_os = "macos")))]
    pub(super) native_invitation: Option<String>,
    #[cfg(any(native_calls, all(test, target_os = "macos")))]
    pub(crate) native_inboxes: Vec<super::native::keys::Inbox>,
    #[cfg(native_calls)]
    pub(super) early_keys: VecDeque<super::native::keys::EarlyKey>,
    seen_caller: bool,
    answering: bool,
    recent: VecDeque<String>,
    until: u64,
    started: Option<u64>,
    stop: Option<oneshot::Sender<()>>,
    controls: Option<mpsc::Sender<Control>>,
    microphone: Option<bool>,
}

impl Line {
    #[cfg(any(native_calls, all(test, target_os = "macos")))]
    pub(crate) fn receive_key(
        &mut self,
        event: &matrix_sdk::deserialized_responses::ProcessedToDeviceEvent,
    ) {
        #[cfg(native_calls)]
        if self.media.is_some()
            && let Some(d) = &mut self.direct
        {
            d.receive(event);
        }
        if self
            .native_inboxes
            .iter_mut()
            .any(|entry| entry.receive(event))
        {
            return;
        }
        #[cfg(native_calls)]
        if self.media.is_some()
            && let Some(call) = &self.current
            && let Some(packet) = super::native::keys::EarlyKey::parse(event, &call.room)
        {
            if self.early_keys.len() == 32 {
                self.early_keys.pop_front();
            }
            self.early_keys.push_back(packet);
        }
    }

    pub(super) fn live(&self, id: &str) -> bool {
        self.current
            .as_ref()
            .is_some_and(|c| c.id == id && !c.phase.terminal())
    }

    pub(super) fn attach_controls(&mut self, id: &str) -> mpsc::Receiver<Control> {
        let (tx, rx) = mpsc::channel(4);
        if self.live(id) {
            self.controls = Some(tx);
        }
        rx
    }

    fn control(&self, id: &str, command: Control) {
        #[cfg(native_calls)]
        if self.live(id)
            && let Some(media) = &self.media
        {
            match command {
                Control::Focus => media.focus(),
                Control::Microphone(enabled) => media.microphone(enabled),
            }
            return;
        }
        if self.live(id)
            && let Some(tx) = &self.controls
        {
            let _ = tx.try_send(command);
        }
    }

    pub(super) fn report_microphone(&mut self, id: &str, enabled: bool) {
        if self.live(id) {
            self.microphone = Some(enabled);
        }
    }

    #[cfg(native_calls)]
    pub(super) fn report_camera(&mut self, id: &str, enabled: bool) {
        if let Some(call) = &mut self.current
            && call.id == id
            && !call.phase.terminal()
        {
            call.video = enabled;
            self.problem = None;
        }
    }

    #[cfg(native_calls)]
    fn sharing(&self, id: &str) -> bool {
        self.sharing && self.live(id)
    }

    pub(super) fn microphone(&self, id: &str) -> Option<bool> {
        self.live(id).then_some(self.microphone).flatten()
    }

    pub(crate) fn new(background: bool) -> Self {
        Self {
            background,
            ..Self::default()
        }
    }

    pub(crate) fn busy(&mut self) -> bool {
        self.info(now()).is_some_and(|c| !c.phase.terminal())
    }

    pub(super) fn info(&mut self, at: u64) -> Option<CallInfo> {
        let current = self.current.as_mut()?;
        if current.phase.terminal() && at >= self.until {
            return None;
        }
        if current.phase == CallPhase::Incoming && at >= self.until {
            current.phase = CallPhase::Missed;
            self.until = at + 5000;
        }
        if let Some(start) = self.started {
            current.seconds = at.saturating_sub(start) / 1000;
        }
        Some(current.clone())
    }

    fn ring(&mut self, call: CallInfo, caller: String, expires: u64, at: u64) -> bool {
        if self.background || expires <= at || self.recent.contains(&call.id) {
            return false;
        }
        self.remember(call.id.clone());
        if self.info(at).is_some_and(|c| !c.phase.terminal()) {
            return false;
        }
        #[cfg(native_calls)]
        {
            self.problem = None;
        }
        self.caller = caller;
        self.seen_caller = false;
        self.answering = false;
        self.current = Some(call);
        self.until = expires.min(at + 60000);
        self.started = None;
        true
    }

    fn remember(&mut self, id: String) {
        if self.recent.len() == 64 {
            self.recent.pop_front();
        }
        self.recent.push_back(id);
    }

    pub(super) fn begin(
        &mut self,
        room: &str,
        video: bool,
        answering: Option<&str>,
        at: u64,
    ) -> Option<(String, oneshot::Receiver<()>)> {
        if self.background {
            return None;
        }
        let current = self.info(at);
        let id = if let Some(event) = answering {
            let incoming = current?;
            if incoming.phase != CallPhase::Incoming
                || incoming.room != room
                || incoming.id != event
            {
                return None;
            }
            incoming.id
        } else {
            if current.is_some_and(|c| !c.phase.terminal()) {
                return None;
            }
            uuid::Uuid::new_v4().to_string()
        };
        let (tx, rx) = oneshot::channel();
        #[cfg(any(native_calls, all(test, target_os = "macos")))]
        {
            self.native_invitation = None;
        }
        #[cfg(native_calls)]
        {
            self.problem = None;
        }
        #[cfg(native_calls)]
        if answering.is_none() {
            self.direct = None;
        }
        self.stop = Some(tx);
        self.started = None;
        self.answering = answering.is_some();
        let phase = if answering.is_some() {
            CallPhase::Connecting
        } else {
            CallPhase::Outgoing
        };
        self.current = Some(CallInfo {
            id: id.clone(),
            room: room.into(),
            video,
            phase,
            seconds: 0,
        });
        Some((id, rx))
    }

    pub(super) fn transition(&mut self, id: &str, phase: CallPhase, at: u64) {
        if let Some(call) = &mut self.current
            && call.id == id
            && !call.phase.terminal()
        {
            if phase == CallPhase::Active {
                self.started.get_or_insert(at);
            }
            call.phase = phase;
        }
    }

    pub(super) fn finish(&mut self, id: &str, phase: CallPhase, at: u64) -> bool {
        if !self.live(id) {
            return false;
        }
        self.transition(id, phase, at);
        self.info(at);
        self.started = None;
        self.until = at + 5000;
        self.controls = None;
        self.microphone = None;
        #[cfg(any(native_calls, all(test, target_os = "macos")))]
        {
            self.native_inboxes.clear();
            #[cfg(native_calls)]
            {
                self.direct = None;
                self.early_keys.clear();
                self.media = None;
                self.sharing = false;
                self.remote_video = false;
            }
        }
        self.stop.take();
        true
    }

    pub(crate) fn shutdown(&mut self) {
        self.controls = None;
        self.microphone = None;
        #[cfg(any(native_calls, all(test, target_os = "macos")))]
        {
            self.native_inboxes.clear();
            #[cfg(native_calls)]
            {
                self.direct = None;
                self.early_keys.clear();
                self.media = None;
                self.sharing = false;
                self.remote_video = false;
            }
        }
        self.stop.take();
        self.current = None;
    }

    pub(crate) fn observe(
        &mut self,
        room: &Room,
        event: &AnySyncMessageLikeEvent,
        _item: &matrix_sdk::deserialized_responses::TimelineEvent,
    ) {
        let me = room.own_user_id();
        let at = now();
        match event {
            AnySyncMessageLikeEvent::RtcNotification(event)
                if let Some(ev) = event.as_original() =>
            {
                if ev.sender == me
                    || ev.content.notification_type != NotificationType::Ring
                    || !room.encryption_state().is_encrypted()
                    || crate::organize::blocked_users(&room.client()).contains(&ev.sender)
                {
                    return;
                }
                if let Some(mentions) = &ev.content.mentions
                    && !mentions.room
                    && !mentions.user_ids.is_empty()
                    && !mentions.user_ids.contains(me)
                {
                    return;
                }
                let expires = ev
                    .content
                    .expiration_ts(ev.origin_server_ts, None)
                    .get()
                    .into();
                if self.ring(
                    CallInfo {
                        id: ev.event_id.to_string(),
                        room: room.room_id().to_string(),
                        phase: CallPhase::Incoming,
                        video: ev.content.call_intent == Some(CallIntent::Video),
                        seconds: 0,
                    },
                    ev.sender.to_string(),
                    expires,
                    at,
                ) {
                    #[cfg(native_calls)]
                    {
                        self.direct = super::native::direct::Direct::incoming(room, _item);
                    }
                }
            }
            #[cfg(any(native_calls, all(test, target_os = "macos")))]
            AnySyncMessageLikeEvent::RtcDecline(event)
                if let Some(ev) = event.as_original()
                    && ev.sender != me
                    && self.native_invitation.as_deref()
                        == Some(ev.content.relates_to.event_id.as_str())
                    && let Some(call) = self.info(at)
                    && call.room == room.room_id().as_str()
                    && call.phase == CallPhase::Outgoing =>
            {
                self.finish(&call.id, CallPhase::Declined, at);
            }
            AnySyncMessageLikeEvent::RtcDecline(event)
                if let Some(ev) = event.as_original()
                    && ev.sender == me =>
            {
                self.remember(ev.content.relates_to.event_id.to_string());
                self.finish(
                    ev.content.relates_to.event_id.as_str(),
                    CallPhase::Declined,
                    at,
                );
            }
            _ => {}
        }
    }

    pub(crate) fn reconcile(&mut self, room: &Room) {
        let Some(call) = self.info(now()) else { return };
        if call.room != room.room_id().as_str()
            || !(call.phase == CallPhase::Incoming
                || (self.answering && call.phase == CallPhase::Connecting))
        {
            return;
        }
        let members = room.active_room_call_participants();
        let me = room.own_user_id();
        let local = room
            .client()
            .device_id()
            .is_some_and(|device| room.is_device_in_active_room_call(me, device));
        self.check_caller(
            &call,
            local,
            members.iter().any(|m| m == me),
            members.iter().any(|m| m.as_str() == self.caller),
            now(),
        );
    }

    fn check_caller(&mut self, call: &CallInfo, local: bool, own: bool, caller: bool, at: u64) {
        if self.seen_caller && !caller {
            self.finish(&call.id, CallPhase::Missed, at);
        } else if self.answering && local {
            self.answering = false;
        } else if own {
            self.finish(&call.id, CallPhase::Ended, at);
        } else if caller {
            self.seen_caller = true;
        }
    }
}

impl SyncFeed {
    pub(crate) fn line(&self) -> std::sync::MutexGuard<'_, Line> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(native_calls)]
impl Session {
    pub fn call_sharing(&self, id: &str) -> bool {
        self.feed.get().is_some_and(|feed| feed.line().sharing(id))
    }

    pub fn call_remote_video(&self, id: &str) -> bool {
        self.feed.get().is_some_and(|feed| {
            let line = feed.line();
            line.live(id) && line.remote_video
        })
    }

    pub fn stop_call_share(&self, id: &str) {
        if let Some(feed) = self.feed.get() {
            let line = feed.line();
            if line.sharing(id)
                && let Some(media) = &line.media
            {
                media.stop_share();
            }
        }
    }

    pub fn take_call_chat(&self) -> Option<(String, String)> {
        let feed = self.feed.get()?;
        let line = feed.line();
        let call = line.current.as_ref()?;
        (!call.phase.terminal() && line.media.as_ref()?.take_chat())
            .then(|| (call.id.clone(), call.room.clone()))
    }

    pub fn minimize_call(&self, id: &str) {
        if let Some(feed) = self.feed.get() {
            let line = feed.line();
            if line.live(id)
                && let Some(media) = &line.media
            {
                media.minimize();
            }
        }
    }
}

impl Session {
    pub fn call_microphone(&self, id: &str) -> Option<bool> {
        self.feed.get()?.line().microphone(id)
    }

    pub fn set_call_microphone(&self, id: &str, enabled: bool) {
        if let Some(feed) = self.feed.get() {
            feed.line().control(id, Control::Microphone(enabled));
        }
    }

    pub fn focus_call(&self, id: &str) {
        if let Some(feed) = self.feed.get() {
            feed.line().control(id, Control::Focus);
        }
    }
}

#[uniffi::export]
impl Session {
    pub fn switch_blocked(&self) -> bool {
        self.call_info().is_some_and(|c| !c.phase.terminal())
    }

    pub fn call_info(&self) -> Option<CallInfo> {
        self.feed.get()?.line().info(now())
    }

    pub fn end_call(&self, id: String) {
        let Some(feed) = self.feed.get() else { return };
        let Some(call) = self.call_info().filter(|c| c.id == id) else {
            return;
        };
        let reject = call.phase == CallPhase::Incoming;
        #[cfg(native_calls)]
        let reject = reject
            || (call.phase == CallPhase::Connecting
                && self.call_service_request(id.clone()).is_some());
        let phase = if reject {
            CallPhase::Declined
        } else {
            CallPhase::Ended
        };
        if feed.line().finish(&id, phase, now())
            && reject
            && let Ok(room) = self.joined(&call.room)
            && let Ok(event) = ruma::EventId::parse(id)
        {
            self.runtime.spawn(async move {
                if let Ok(decline) = room.make_decline_call_event(&event).await {
                    let _ = room.send(decline).await;
                }
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn ring(line: &mut Line, id: &str, now: u64) -> bool {
        line.ring(
            CallInfo {
                id: id.into(),
                room: "!r:x".into(),
                phase: CallPhase::Incoming,
                video: false,
                seconds: 0,
            },
            "@b:x".into(),
            30000,
            now,
        )
    }

    #[test]
    fn controls_cannot_reach_a_later_call() {
        let mut line = Line::default();
        let (first, _stop) = line.begin("!r:x", false, None, 1).unwrap();
        let mut controls = line.attach_controls(&first);
        line.report_microphone(&first, true);
        assert_eq!(line.microphone(&first), Some(true));
        line.control(&first, Control::Microphone(false));
        assert_eq!(controls.try_recv().unwrap(), Control::Microphone(false));
        line.finish(&first, CallPhase::Ended, 2);
        let (next, _stop) = line.begin("!r:x", true, None, 3).unwrap();
        let mut controls = line.attach_controls(&next);
        line.report_microphone(&first, true);
        line.control(&first, Control::Focus);
        assert!(controls.try_recv().is_err());
        assert_eq!(line.microphone(&next), None);
        #[cfg(native_calls)]
        {
            line.report_camera(&first, false);
            assert!(line.info(4).unwrap().video);
            line.report_camera(&next, false);
            assert!(!line.info(5).unwrap().video);
        }
    }

    #[cfg(native_calls)]
    #[test]
    fn sharing_and_remote_video_belong_to_the_live_call() {
        let mut line = Line::default();
        let (first, _stop) = line.begin("!r:x", false, None, 1).unwrap();
        assert!(!line.sharing);
        line.sharing = true;
        line.remote_video = true;
        line.report_camera(&first, false);
        assert!(!line.info(1).unwrap().video);
        assert!(line.remote_video);
        line.finish(&first, CallPhase::Ended, 2);
        let (next, _stop) = line.begin("!other:x", true, None, 3).unwrap();
        assert!(!line.sharing);
        assert!(!line.remote_video);
        line.sharing = true;
        assert!(!line.sharing(&first));
        assert!(line.sharing(&next));
    }

    #[test]
    fn background_line_rejects_ring_and_late_start() {
        let mut line = Line::new(true);
        assert!(!ring(&mut line, "old", 10));
        assert!(line.begin("!r:x", false, None, 11).is_none());
        line.background = false;
        assert!(line.begin("!r:x", false, None, 12).is_some());
        assert!(line.busy());
    }

    #[test]
    fn cancel_answer_if_caller_leaves_or_another_device_answers_before_join() {
        for (local, own, caller, expected) in [
            (false, false, false, CallPhase::Missed),
            (false, true, true, CallPhase::Ended),
            (true, true, false, CallPhase::Missed),
            (true, true, true, CallPhase::Connecting),
        ] {
            let mut line = Line::default();
            assert!(ring(&mut line, "one", 10));
            let incoming = line.info(10).unwrap();
            line.check_caller(&incoming, false, false, true, 11);
            let (_, mut stop) = line.begin("!r:x", false, Some("one"), 12).unwrap();
            line.check_caller(&incoming, local, own, caller, 13);
            assert_eq!(line.info(13).unwrap().phase, expected);
            assert_eq!(
                stop.try_recv(),
                Err(if !expected.terminal() {
                    oneshot::error::TryRecvError::Empty
                } else {
                    oneshot::error::TryRecvError::Closed
                })
            );
        }
    }

    #[test]
    fn stale_duplicate_busy_and_late_answer() {
        let mut line = Line::default();
        assert!(!ring(&mut line, "expired", 30001));
        assert!(ring(&mut line, "one", 10));
        assert!(!ring(&mut line, "two", 15));
        assert!(line.finish("one", CallPhase::Ended, 20));
        assert!(!ring(&mut line, "one", 21));
        assert!(line.begin("!r:x", false, Some("one"), 22).is_none());
        assert!(ring(&mut line, "three", 24));
        assert!(!line.finish("one", CallPhase::Ended, 25));
        assert!(line.begin("!other:x", false, Some("three"), 26).is_none());
        let (id, mut stop) = line.begin("!r:x", true, Some("three"), 27).unwrap();
        let info = line.info(27).unwrap();
        assert_eq!(id, "three");
        assert_eq!(info.id, id);
        assert_eq!(info.room, "!r:x");
        assert_eq!(info.phase, CallPhase::Connecting);
        assert!(info.video);
        assert!(line.begin("!r:x", false, None, 28).is_none());
        line.shutdown();
        assert_eq!(stop.try_recv(), Err(oneshot::error::TryRecvError::Closed));
        assert!(line.info(29).is_none());
    }

    #[test]
    fn unanswered_expires_and_late_connect_cannot_revive_call() {
        let mut line = Line::default();
        assert!(ring(&mut line, "one", 10));
        assert_eq!(line.info(30001).unwrap().phase, CallPhase::Missed);
        let (id, _rx) = line.begin("!r:x", true, None, 31000).unwrap();
        assert!(line.finish(&id, CallPhase::Ended, 32000));
        line.transition(&id, CallPhase::Active, 35000);
        assert_eq!(line.info(35000).unwrap().phase, CallPhase::Ended);
    }
}
