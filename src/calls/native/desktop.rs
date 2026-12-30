//! macOS desktop route. No widget, loopback server or browser on this path.
use super::{
    AuthError, Format, Grant,
    keys::{Inbox, Key},
    sticky,
};
use crate::{
    ChatError, Session, SyncFeed,
    calls::{CallPhase, line::now},
    tr,
};
use federra_macos_calls::{Call, Event};
use matrix_sdk::{Room, RoomState};
use std::{
    sync::{Arc, Weak},
    time::Duration,
};
use tokio::{
    sync::mpsc::UnboundedReceiver,
    time::{Instant, interval, timeout},
};
use url::Url;

pub(super) fn auth_message(error: AuthError) -> &'static str {
    match error {
        AuthError::OpenId => tr::native_call_auth(),
        AuthError::Forbidden => tr::native_call_denied(),
        AuthError::Transport => tr::native_call_transport(),
        AuthError::Sfu => tr::native_call_media(),
    }
}

impl Session {
    pub fn call_problem(&self, id: &str) -> Option<&'static str> {
        let feed = self.feed.get()?;
        let mut line = feed.line();
        let info = line.info(now())?;
        (info.id == id && matches!(info.phase, CallPhase::Failed | CallPhase::Active))
            .then_some(line.problem)
            .flatten()
    }

    // Reserve on the UI thread so a lock, logout or second click can cancel even before network I/O.
    pub fn start_macos_call(
        self: &Arc<Self>,
        room_id: String,
        title: String,
        video: bool,
        answer: Option<String>,
    ) -> Result<(), ChatError> {
        let room = self.joined(&room_id)?;
        let feed = self.sync_feed();
        let (media, events) = Call::reserve().ok_or(ChatError::Call)?;
        let (id, stop, caller) = {
            let mut line = feed.line();
            let (id, stop) = line
                .begin(&room_id, video, answer.as_deref(), now())
                .ok_or(ChatError::Call)?;
            line.media = Some(media);
            (id, stop, answer.map(|_| line.caller.clone()))
        };
        let session = self.clone();
        let runtime = self.runtime.clone();
        self.runtime.spawn_blocking(move || {
            runtime.block_on(async move {
                let Ok((id, grant, Some(member), service)) = session
                    .join_native(
                        room.clone(),
                        video,
                        caller.is_some(),
                        Format::Sticky,
                        id,
                        stop,
                    )
                    .await
                else {
                    return;
                };
                let call = Desktop {
                    session: Arc::downgrade(&session),
                    feed,
                    room,
                    id,
                    member,
                    service,
                };
                drop(session);
                let result = call.run(title, video, caller, grant, events).await;
                let mut line = call.feed.line();
                if line.live(&call.id) {
                    let phase = match result {
                        Ok(phase) => phase,
                        Err(message) => {
                            line.problem = Some(message);
                            CallPhase::Failed
                        }
                    };
                    line.finish(&call.id, phase, now());
                }
            })
        });
        Ok(())
    }
}

struct Desktop {
    session: Weak<Session>,
    feed: Arc<SyncFeed>,
    room: Room,
    id: String,
    member: String,
    service: Url,
}

impl Desktop {
    async fn run(
        &self,
        title: String,
        video: bool,
        caller: Option<String>,
        grant: Grant,
        mut events: UnboundedReceiver<Event>,
    ) -> Result<CallPhase, &'static str> {
        let room = &self.room;
        let client = room.client();
        let own = client.device_id().ok_or_else(tr::native_call_denied)?;
        let local = format!("{}:{own}", room.own_user_id());
        let config = serde_json::json!({
            "title":title,"video":video,"url":grant.url,"room":sticky::room_name(room),"participant":local,
            "stopShare":tr::stop_screen_share(),"shareFailed":tr::native_call_share_failed(),"cancel":tr::cancel(),
            "devices":tr::devices(),"output":tr::call_audio_output(),"system":tr::default(),
            "connecting":tr::call_connecting(),"reconnecting":tr::call_reconnecting(),
            "microphone":tr::call_mic(),"camera":tr::call_camera(),"share":tr::native_call_share(),"end":tr::end_call()
        });
        self.media(|call| call.connect(config.to_string().as_bytes(), &grant.jwt))?;
        drop(grant);
        // Keep hangup responsive while the SDK is establishing an Olm session.
        let connected = std::cell::Cell::new(false);
        let exchange = self.exchange(&connected, &local, caller);
        tokio::pin!(exchange);
        loop {
            let event = tokio::select! {
                biased;
                event = events.recv() => event,
                result = &mut exchange => return result,
            };
            let mut line = self.feed.line();
            if !line.live(&self.id) {
                return Ok(CallPhase::Ended);
            }
            match event {
                None | Some(Event::Hangup) => return Ok(CallPhase::Ended),
                Some(Event::Failed) => return Err(tr::native_call_media()),
                Some(Event::Connected) => connected.set(true),
                Some(Event::Muted) => line.report_microphone(&self.id, false),
                Some(Event::Speaking) => {
                    line.report_microphone(&self.id, true);
                    line.transition(&self.id, CallPhase::Active, now());
                }
                Some(Event::MicrophoneDenied) => {
                    return Err(tr::allow_microphone_access_in_settings());
                }
                Some(Event::Camera(enabled)) => line.report_camera(&self.id, enabled),
                Some(Event::CameraDenied) => {
                    line.report_camera(&self.id, false);
                    line.problem = Some(tr::native_call_camera());
                }
                Some(Event::Reconnecting) => {
                    line.transition(&self.id, CallPhase::Reconnecting, now())
                }
                Some(Event::Restored) => {
                    let phase = if line.microphone(&self.id).is_some() {
                        CallPhase::Active
                    } else {
                        CallPhase::Connecting
                    };
                    line.transition(&self.id, phase, now());
                }
            }
        }
    }

    async fn exchange(
        &self,
        connected: &std::cell::Cell<bool>,
        local: &str,
        caller: Option<String>,
    ) -> Result<CallPhase, &'static str> {
        let room = &self.room;
        let client = room.client();
        let own = client.device_id().ok_or_else(tr::native_call_denied)?;
        let mut tick = interval(Duration::from_millis(100));
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut peer: Option<(String, std::sync::mpsc::Receiver<u8>, String)> = None;
        let mut material = Key::new(vec![0; 32]);
        getrandom::fill(&mut material).map_err(|_| tr::native_call_media())?;
        let mut local_key = Some(material);
        loop {
            tick.tick().await;
            if !self.feed.line().live(&self.id) {
                return Ok(CallPhase::Ended);
            }
            if local_key.is_some() && Instant::now() > deadline {
                return if peer.is_some() || !connected.get() {
                    Err(tr::native_call_media())
                } else {
                    Ok(CallPhase::Missed)
                };
            }
            if room.state() != RoomState::Joined
                || !room.encryption_state().is_encrypted()
                || room.has_active_room_call()
            {
                return Err(tr::native_call_denied());
            }
            let mut members = sticky::members(room)
                .filter(|(u, d, _, _)| u != room.own_user_id().as_str() || d != own.as_str());
            let remote = members.next();
            if members.next().is_some() {
                return Err(tr::native_call_multiple());
            }
            if remote.as_ref().is_some_and(|m| m.3 != self.service) {
                return Err(tr::native_call_transport());
            }
            if let Some((identity, rx, user)) = &peer {
                if !self
                    .feed
                    .line()
                    .native_inbox
                    .as_ref()
                    .is_some_and(Inbox::active)
                {
                    return Ok(CallPhase::Ended);
                }
                if !connected.get() {
                    continue;
                }
                let session = self.session.upgrade().ok_or_else(tr::native_call_denied)?;
                while let Ok(index) = rx.try_recv() {
                    let key = session
                        .take_media_key(&self.id, index)
                        .ok_or_else(tr::native_call_denied)?;
                    self.media(|m| m.key(identity, index, &key))?;
                    if let Some(key) = local_key.take() {
                        self.media(|m| {
                            m.key(local, 0, &key);
                            m.publish(user);
                        })?;
                    }
                }
                continue;
            }
            let Some((user, device, _, _)) = remote else {
                continue;
            };
            if user == room.own_user_id().as_str() || caller.as_ref().is_some_and(|u| u != &user) {
                return Err(tr::native_call_denied());
            }
            if sticky::active(room, room.own_user_id(), own).as_ref() != Some(&self.member) {
                continue;
            }
            let user = ruma::UserId::parse(user).map_err(|_| tr::native_call_denied())?;
            let device: ruma::OwnedDeviceId = device.into();
            let identity =
                sticky::identity(room, &user, &device).ok_or_else(tr::native_call_denied)?;
            let (inbox, rx) = Inbox::open(room.clone(), user.clone(), device.clone())
                .ok_or_else(tr::native_call_denied)?;
            {
                let mut line = self.feed.line();
                if !line.live(&self.id) {
                    return Ok(CallPhase::Ended);
                }
                line.native_inbox = Some(inbox);
                line.transition(&self.id, CallPhase::Connecting, now());
            }
            let session = self.session.upgrade().ok_or_else(tr::native_call_denied)?;
            // Give the other client time to observe our sticky membership before the first delivery.
            tokio::time::sleep(Duration::from_millis(500)).await;
            timeout(
                Duration::from_secs(10),
                session.send_media_key(
                    &self.id,
                    room,
                    &user,
                    &device,
                    0,
                    local_key.as_ref().ok_or_else(tr::native_call_denied)?,
                ),
            )
            .await
            .map_err(|_| tr::native_call_media())?
            .ok_or_else(tr::native_call_denied)?;
            peer = Some((identity, rx, user.to_string()));
        }
    }

    fn media(&self, action: impl FnOnce(&Call)) -> Result<(), &'static str> {
        let line = self.feed.line();
        if !line.live(&self.id)
            || line
                .native_inbox
                .as_ref()
                .is_some_and(|inbox| !inbox.active())
        {
            return Err(tr::native_call_denied());
        }
        action(line.media.as_ref().ok_or_else(tr::native_call_denied)?);
        Ok(())
    }
}
