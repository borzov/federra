//! Native Apple media route. No widget, loopback server or browser on this path.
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

pub(super) fn auth_message(error: &AuthError) -> String {
    match error {
        AuthError::OpenId => tr::native_call_auth(),
        AuthError::Forbidden => tr::native_call_denied(),
        AuthError::Certificate {
            host,
            expired: true,
        } => return tr::native_call_expired_certificate(host),
        AuthError::Certificate {
            host,
            expired: false,
        } => return tr::native_call_certificate(host),
        AuthError::Connection => tr::native_call_connection(),
        AuthError::Transport => tr::native_call_transport(),
        AuthError::Sfu => tr::native_call_grant(),
    }
    .to_owned()
}

#[cfg(target_os = "ios")]
#[uniffi::export]
impl Session {
    pub fn ios_call_problem(&self, id: String) -> Option<String> {
        self.call_problem(&id)
    }

    pub fn start_ios_call(
        self: Arc<Self>,
        room_id: String,
        title: String,
        video: bool,
        answer: Option<String>,
    ) -> Result<(), ChatError> {
        self.start_apple_call(room_id, title, video, answer)
    }
}

impl Session {
    pub fn call_problem(&self, id: &str) -> Option<String> {
        let feed = self.feed.get()?;
        let mut line = feed.line();
        let info = line.info(now())?;
        (info.id == id && matches!(info.phase, CallPhase::Failed | CallPhase::Active))
            .then(|| line.problem.clone())
            .flatten()
    }

    #[cfg(target_os = "macos")]
    pub fn start_macos_call(
        self: &Arc<Self>,
        room_id: String,
        title: String,
        avatar: Option<String>,
        video: bool,
        answer: Option<String>,
    ) -> Result<(), ChatError> {
        self.start_apple_call(room_id, title, avatar, video, answer)
    }

    // Reserve on the UI thread so a lock, logout or second click can cancel even before network I/O.
    fn start_apple_call(
        self: &Arc<Self>,
        room_id: String,
        title: String,
        #[cfg(target_os = "macos")] avatar: Option<String>,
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
                    #[cfg(target_os = "macos")]
                    avatar,
                };
                drop(session);
                let result = call.run(title, video, caller, grant, events).await;
                let mut line = call.feed.line();
                if line.live(&call.id) {
                    let phase = match result {
                        Ok(phase) => phase,
                        Err(message) => {
                            line.problem = Some(message.to_owned());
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
    #[cfg(target_os = "macos")]
    avatar: Option<String>,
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
        let remote = if self.feed.line().direct.is_some() {
            caller
                .as_deref()
                .map(ruma::UserId::parse)
                .transpose()
                .map_err(|_| tr::native_call_denied())?
        } else {
            None
        };
        let publisher = remote
            .as_deref()
            .unwrap_or(room.own_user_id())
            .server_name();
        let name = sticky::granted_room(
            &grant.jwt,
            room.room_id().as_str(),
            &local,
            publisher.as_str(),
        )
        .ok_or_else(tr::native_call_binding)?;
        let group = room.joined_members_count() > 2 || room.direct_targets_length() != 1;
        #[cfg(target_os = "ios")]
        let config = serde_json::json!({
            "callId":self.id,"roomId":room.room_id(),"group":group,
            "title":title,"video":video,"url":grant.url,"room":name,"participant":local,
        });
        #[cfg(target_os = "macos")]
        let config = serde_json::json!({
            "avatar":self.avatar,"group":group,
            "focus":{
                "me":tr::focus_me(),"chat":tr::focus_chat(),"people":tr::focus_people(),
                "share":tr::focus_share(),"stop":tr::focus_stop(),"sharing":tr::focus_sharing(),
                "retry":tr::focus_retry(),"pin":tr::focus_pin(),"unpin":tr::focus_unpin(),
                "expand":tr::focus_expand(),"collapse":tr::focus_collapse(),"move":tr::focus_move(),
                "end":tr::focus_end(),"muted":tr::focus_muted(),"showing":tr::focus_showing(),
                "info":tr::focus_info(),"count":tr::focus_count(),"finish":tr::stop()
            },
            "title":title,"video":video,"url":grant.url,"room":name,"participant":local,
            "stopShare":tr::stop_screen_share(),"shareFailed":tr::native_call_share_failed(),"cancel":tr::cancel(),
            "devices":tr::devices(),"output":tr::call_audio_output(),"system":tr::default(),
            "connecting":tr::call_connecting(),"reconnecting":tr::call_reconnecting(),
            "microphone":tr::call_mic(),"camera":tr::call_camera(),"share":tr::native_call_share(),"end":tr::end_call()
        });
        self.media(|call| call.connect(config.to_string().as_bytes(), &grant.jwt))?;
        drop(grant);
        // Keep hangup responsive while the SDK is establishing an Olm session.
        let connected = std::cell::Cell::new(false);
        let displayed = std::cell::Cell::new(0);
        let exchange = self.exchange(&connected, &displayed, &local, caller);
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
                Some(Event::Failed) if !connected.get() => return Err(tr::native_call_connection()),
                Some(Event::Failed) => return Err(tr::native_call_media()),
                Some(Event::Connected) => connected.set(true),
                Some(Event::Roster) => displayed.set(displayed.get() + 1),
                Some(Event::Sharing(enabled)) => line.sharing = enabled,
                Some(Event::RemoteVideo(enabled)) => line.remote_video = enabled,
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
                    line.problem = Some(tr::native_call_camera().to_owned());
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
        displayed: &std::cell::Cell<u64>,
        local: &str,
        caller: Option<String>,
    ) -> Result<CallPhase, &'static str> {
        let room = &self.room;
        let client = room.client();
        let own = client.device_id().ok_or_else(tr::native_call_denied)?;
        let mut tick = interval(Duration::from_millis(100));
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut peers = std::collections::BTreeMap::<String, _>::new();
        let mut index = 0u8;
        let mut published = false;
        let direct = self.feed.line().direct.is_some();
        let mut seen_local = false;
        let mut announced = 0;
        let mut interrupted = false;
        'poll: loop {
            tick.tick().await;
            if !self.feed.line().live(&self.id) {
                return Ok(CallPhase::Ended);
            }
            if !published && Instant::now() > deadline {
                return if !connected.get() {
                    Err(tr::native_call_connection())
                } else if !peers.is_empty() || caller.is_some() {
                    Err(tr::native_call_keys())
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
            if direct && room.joined_members_count() > 2 {
                return Err(tr::native_call_denied());
            }
            if !direct
                && sticky::active(room, room.own_user_id(), own).as_ref() != Some(&self.member)
            {
                if seen_local {
                    return Err(tr::native_call_denied());
                }
                continue;
            }
            seen_local = true;
            if !connected.get() {
                continue;
            }
            let mut members = std::collections::BTreeMap::new();
            if direct {
                let line = self.feed.line();
                let Some(peer) = line.direct.as_ref().and_then(|d| d.participant()) else {
                    continue;
                };
                if peer.user == room.own_user_id() {
                    return Err(tr::native_call_denied());
                }
                members.insert(
                    format!("{}:{}", peer.user, peer.device),
                    (peer.user.clone(), peer.device.clone(), peer.member.clone()),
                );
            } else {
                for (user, device, generation, service) in sticky::members(room) {
                    if user == room.own_user_id().as_str() && device == own.as_str() {
                        continue;
                    }
                    if service != self.service {
                        return Err(tr::native_call_transport());
                    }
                    let user = ruma::UserId::parse(user).map_err(|_| tr::native_call_denied())?;
                    let device: ruma::OwnedDeviceId = device.into();
                    let identity = sticky::identity(room, &user, &device)
                        .ok_or_else(tr::native_call_denied)?;
                    if identity == local
                        || members
                            .insert(identity, (user, device, generation))
                            .is_some()
                    {
                        return Err(tr::native_call_denied());
                    }
                }
            }
            if members.is_empty() {
                if !peers.is_empty() {
                    return Ok(CallPhase::Ended);
                }
                continue;
            }
            if !published
                && caller.as_ref().is_some_and(|expected| {
                    !members
                        .values()
                        .any(|(user, _, _)| user.as_str() == expected)
                })
            {
                return Err(tr::native_call_denied());
            }
            let changed = interrupted
                || members.len() != peers.len()
                || members.iter().any(|(id, (_, _, generation))| {
                    peers.get(id).is_none_or(|(old, _)| old != generation)
                });
            if changed {
                // Switch away from the old sender key before any network wait on a departure.
                let mut material = Key::new(vec![0; 32]);
                getrandom::fill(&mut material).map_err(|_| tr::native_call_media())?;
                if !peers.is_empty() {
                    index = index.wrapping_add(1);
                }
                {
                    let mut line = self.feed.line();
                    if !line.live(&self.id) {
                        return Ok(CallPhase::Ended);
                    }
                    let media = line.media.as_ref().ok_or_else(tr::native_call_denied)?;
                    if published {
                        media.key(local, index, &material);
                    }
                    peers.retain(|id, (old, _)| {
                        let keep = members
                            .get(id)
                            .is_some_and(|(_, _, current)| current == old);
                        if !keep {
                            media.remove_peer(id);
                        }
                        keep
                    });
                    line.native_inboxes
                        .retain(|entry| peers.contains_key(&entry.identity()));
                    for (id, (user, device, generation)) in &members {
                        if peers.contains_key(id) {
                            continue;
                        }
                        let (mut inbox, rx) = if direct {
                            Inbox::direct(
                                room.clone(),
                                user.clone(),
                                device.clone(),
                                self.member.clone(),
                                generation.clone(),
                            )
                        } else {
                            Inbox::open(room.clone(), user.clone(), device.clone())
                                .ok_or_else(tr::native_call_denied)?
                        };
                        inbox.adopt(&mut line.early_keys);
                        line.native_inboxes.push(inbox);
                        peers.insert(id.clone(), (generation.clone(), rx));
                    }
                    if !published {
                        line.transition(&self.id, CallPhase::Connecting, now());
                    }
                }
                let stale = || {
                    (!direct && sticky::members(room).count() != members.len() + 1)
                        || self
                            .feed
                            .line()
                            .native_inboxes
                            .iter()
                            .any(|inbox| !inbox.active())
                };
                {
                    // The previous sender key is retired. Only consult cached Matrix profiles.
                    let mut names = std::collections::BTreeMap::new();
                    let lookup = async {
                        for (id, (user, _, _)) in &members {
                            if let Ok(Some(member)) = room.get_member_no_sync(user).await
                                && !member.name_ambiguous()
                                && let Some(name) = member.display_name()
                            {
                                let name = crate::security::sanitize_display_text(name);
                                if !name.trim().is_empty() {
                                    names.insert(id, name);
                                }
                            }
                        }
                    };
                    let _ = timeout(Duration::from_millis(75), lookup).await;
                    for (id, (user, _, _)) in &members {
                        names.entry(id).or_insert_with(|| user.to_string());
                    }
                    let data = serde_json::to_vec(&names).map_err(|_| tr::native_call_media())?;
                    if stale() {
                        interrupted = true;
                        continue 'poll;
                    }
                    announced += 1;
                    self.media(|media| media.roster(&data))?;
                    let distribute = async {
                        // Wait for the UI to list every listener, including a receive-only client.
                        while displayed.get() != announced {
                            tokio::time::sleep(Duration::from_millis(20)).await;
                        }
                        // Allow peers to observe our join before to-device delivery.
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        let session = self.session.upgrade().ok_or_else(tr::native_call_denied)?;
                        for (user, device, _) in members.values() {
                            session
                                .send_media_key(&self.id, room, user, device, index, &material)
                                .await
                                .ok_or_else(tr::native_call_denied)?;
                        }
                        Ok::<_, &'static str>(())
                    };
                    let delivery = timeout(Duration::from_secs(15), distribute);
                    tokio::pin!(delivery);
                    loop {
                        tokio::select! {
                            result = &mut delivery => {
                                if stale() { interrupted = true; continue 'poll; }
                                result.map_err(|_| tr::native_call_keys())??;
                                interrupted = false;
                                break;
                            }
                            _ = tick.tick() => {
                                if !self.feed.line().live(&self.id) { return Ok(CallPhase::Ended); }
                                if stale() { interrupted = true; continue 'poll; }
                            }
                        }
                    }
                }
                if !published {
                    self.media(|m| m.key(local, index, &material))?;
                }
            }
            let mut line = self.feed.line();
            if !line.live(&self.id) {
                return Ok(CallPhase::Ended);
            }
            for (identity, (_, rx)) in &peers {
                while let Ok(slot) = rx.try_recv() {
                    let Some(key) = line
                        .native_inboxes
                        .iter_mut()
                        .find(|entry| entry.identity() == *identity)
                        .and_then(|entry| entry.take(slot))
                    else {
                        continue;
                    };
                    let media = line.media.as_ref().ok_or_else(tr::native_call_denied)?;
                    media.key(identity, slot, &key);
                    if !published {
                        media.publish();
                        published = true;
                    }
                }
            }
        }
    }

    fn media(&self, action: impl FnOnce(&Call)) -> Result<(), &'static str> {
        let line = self.feed.line();
        if !line.live(&self.id) || line.native_inboxes.iter().any(|inbox| !inbox.active()) {
            return Err(tr::native_call_denied());
        }
        action(line.media.as_ref().ok_or_else(tr::native_call_denied)?);
        Ok(())
    }
}
