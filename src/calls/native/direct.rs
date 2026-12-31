// Encrypted Federra DMs on homeservers without sticky events. The notification
// authenticates the caller. Only a live Olm exchange can admit a media peer.
use super::{AuthError, auth, select_service};
use crate::{
    Session, SyncFeed,
    calls::{CallPhase, Line, line::now},
};
use matrix_sdk::{
    Room, RoomState,
    deserialized_responses::{ProcessedToDeviceEvent, TimelineEvent, TimelineEventKind},
};
use ruma::{OwnedDeviceId, OwnedUserId, serde::Raw};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::oneshot,
    time::{Instant, timeout},
};
use url::Url;
use uuid::Uuid;

pub(super) const MEMBER: &str = "org.federra.rtc.member";
pub(crate) const LEAVE: &str = "org.federra.rtc.leave";

#[derive(Clone, PartialEq)]
pub(super) struct Peer {
    pub user: OwnedUserId,
    pub device: OwnedDeviceId,
    pub member: String,
}

pub(in crate::calls) struct Direct {
    room: String,
    local: String,
    service: Url,
    peer: Option<Peer>,
    seen: Option<Instant>,
    expected: OwnedUserId,
    remote_host: bool,
    approval: Option<oneshot::Sender<()>>,
}

impl Direct {
    fn new(room: &Room, service: Url, expected: OwnedUserId) -> Self {
        Self {
            room: room.room_id().to_string(),
            local: Uuid::new_v4().to_string(),
            service,
            peer: None,
            seen: None,
            expected,
            remote_host: false,
            approval: None,
        }
    }

    // Called only after Line::ring accepted this specific encrypted invitation.
    pub(in crate::calls) fn incoming(room: &Room, item: &TimelineEvent) -> Option<Self> {
        let TimelineEventKind::Decrypted(event) = &item.kind else {
            return None;
        };
        let info = &event.encryption_info;
        let raw: Value = item.raw().deserialize_as().ok()?;
        let offer = &raw["content"][MEMBER];
        if raw["sender"] != info.sender.as_str() || !super::keys::trusted(&info.verification_state)
        {
            return None;
        }
        let mut direct = Self::new(room, super::service(offer)?, info.sender.clone());
        direct.peer = Some(Peer {
            user: info.sender.clone(),
            device: info.sender_device.clone()?,
            member: generation(offer)?,
        });
        Some(direct)
    }

    pub(super) fn remote_publisher(&self) -> Option<&ruma::ServerName> {
        self.remote_host.then(|| self.expected.server_name())
    }

    pub(super) fn offer(&self) -> Value {
        json!({"type":"m.livekit","livekit_service_url":self.service,"id":self.local})
    }

    pub(super) fn participant(&self) -> Option<&Peer> {
        self.seen?;
        self.peer.as_ref()
    }

    pub(in crate::calls) fn receive(&mut self, event: &ProcessedToDeviceEvent) {
        let ProcessedToDeviceEvent::Decrypted {
            raw,
            encryption_info: info,
        } = event
        else {
            return;
        };
        if !super::keys::trusted(&info.verification_state) {
            return;
        }
        let Some(device) = &info.sender_device else {
            return;
        };
        if raw.get_field::<&str>("type").ok().flatten() != Some(MEMBER) {
            return;
        }
        let Ok(packet) = raw.deserialize_as::<Value>() else {
            return;
        };
        if packet["sender"] != info.sender.as_str() {
            return;
        }
        self.accept(&packet["content"], &info.sender, device);
    }

    fn accept(&mut self, content: &Value, user: &OwnedUserId, device: &OwnedDeviceId) {
        if *user != self.expected
            || content["room_id"] != self.room
            || content["recipient"] != self.local
        {
            return;
        }
        let Some(member) = generation(content) else {
            return;
        };
        let peer = Peer {
            user: user.clone(),
            device: device.clone(),
            member,
        };
        if self.peer.as_ref().is_some_and(|p| p != &peer) {
            return;
        }
        self.peer = Some(peer);
        self.seen = Some(Instant::now());
    }
}

fn generation(value: &Value) -> Option<String> {
    let id = Uuid::parse_str(value["id"].as_str()?).ok()?;
    (id.get_version_num() == 4).then(|| id.to_string())
}

impl Line {
    pub(crate) fn direct_leave(&mut self, room: &Room, item: &TimelineEvent) {
        let TimelineEventKind::Decrypted(ev) = &item.kind else {
            return;
        };
        let info = &ev.encryption_info;
        let Some(call) = self.info(now()) else { return };
        let Some(peer) = self.direct.as_ref().and_then(|d| d.peer.as_ref()) else {
            return;
        };
        if call.room == room.room_id().as_str()
            && info.sender == peer.user
            && info.sender_device.as_ref() == Some(&peer.device)
            && super::keys::trusted(&info.verification_state)
            && let Ok(packet) = item.raw().deserialize_as::<Value>()
            && packet["content"]["id"] == peer.member
        {
            self.finish(
                &call.id,
                if call.phase == CallPhase::Incoming {
                    CallPhase::Missed
                } else {
                    CallPhase::Ended
                },
                now(),
            );
        }
    }
}

// A remote service requires a user decision on this exact attempt. Never
// forward OpenID to an arbitrary URL provided by a room participant.
#[uniffi::export]
impl Session {
    pub fn call_service_request(&self, id: String) -> Option<String> {
        let feed = self.feed.get()?;
        let line = feed.line();
        let direct = line.direct.as_ref()?;
        (line.live(&id) && direct.approval.is_some()).then(|| direct.service.to_string())
    }

    pub fn approve_call_service(&self, id: String, service: String) {
        if let Some(feed) = self.feed.get() {
            let mut line = feed.line();
            if line.live(&id)
                && let Some(direct) = &mut line.direct
                && direct.service.as_str() == service
                && let Some(tx) = direct.approval.take()
            {
                let _ = tx.send(());
            }
        }
    }
}

pub(super) async fn prepare(
    feed: &SyncFeed,
    room: &Room,
    id: &str,
    answering: bool,
    transports: &[ruma::api::client::rtc::RtcTransport],
) -> Result<(String, Url, Option<auth::Grant>), AuthError> {
    if room.has_active_room_call() {
        return Err(AuthError::Transport);
    }
    // Stable discovery can return only a WebSocket URL. /sfu/get needs the
    // JWT service independently advertised in the homeserver's well-known.
    let fallback;
    let transports = if !answering && select_service(transports, None).is_err() {
        fallback = auth::advertised(room.own_user_id().server_name()).await?;
        &fallback
    } else {
        transports
    };
    let expected = other_member(room).await?;
    let (local, service, peer) = {
        let mut line = feed.line();
        if !line.live(id) {
            return Err(AuthError::Forbidden);
        }
        if !answering {
            line.direct = Some(Direct::new(
                room,
                select_service(transports, None)?,
                expected.clone(),
            ));
        }
        let d = line.direct.as_ref().ok_or(AuthError::Transport)?;
        (d.local.clone(), d.service.clone(), d.peer.clone())
    };
    if let Some(peer) = peer {
        if peer.user != expected {
            return Err(AuthError::Forbidden);
        }
        if select_service(transports, Some(&service)).is_err()
            && auth::verify_federated(room.own_user_id().server_name(), &service)
                .await
                .is_err()
        {
            auth::verify_federated(peer.user.server_name(), &service).await?;
            approve(feed, id, &service).await?;
        }
    }
    match auth::authorize(room, &service).await {
        Ok(grant) => Ok((local, service, Some(grant))),
        Err(AuthError::Sfu)
            if !answering && expected.server_name() != room.own_user_id().server_name() =>
        {
            // Only the other joined user's independently advertised focus is eligible.
            let server = expected.server_name();
            let advertised = auth::advertised(server).await.map_err(|_| AuthError::Sfu)?;
            let remote = select_service(&advertised, None).map_err(|_| AuthError::Sfu)?;
            if remote == service || auth::validate_domain(server, &remote).is_err() {
                return Err(AuthError::Sfu);
            }
            approve(feed, id, &remote).await?;
            if other_member(room).await? != expected {
                return Err(AuthError::Forbidden);
            }
            Ok((local, remote, None))
        }
        Err(error) => Err(error),
    }
}

async fn approve(feed: &SyncFeed, id: &str, service: &Url) -> Result<(), AuthError> {
    let (tx, rx) = oneshot::channel();
    {
        let mut line = feed.line();
        if !line.live(id) {
            return Err(AuthError::Forbidden);
        }
        let direct = line.direct.as_mut().ok_or(AuthError::Forbidden)?;
        direct.remote_host = true;
        direct.service = service.clone();
        direct.approval = Some(tx);
    }
    rx.await.map_err(|_| AuthError::Forbidden)
}

// The host may only create LiveKit rooms for its local users. Wait for the
// callee's authenticated response before requesting a guest grant.
pub(super) async fn guest_grant(
    feed: &SyncFeed,
    room: &Room,
    id: &str,
    service: &Url,
) -> Result<auth::Grant, AuthError> {
    loop {
        let peer = {
            let line = feed.line();
            if !line.live(id) {
                return Err(AuthError::Forbidden);
            }
            line.direct.as_ref().and_then(|d| d.participant()).cloned()
        };
        if let Some(peer) = peer {
            if other_member(room).await? != peer.user
                || room.state() != RoomState::Joined
                || !room.encryption_state().is_encrypted()
                || room.has_active_room_call()
            {
                return Err(AuthError::Forbidden);
            }
            return auth::authorize(room, service).await;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

// A normal /sync can omit the summary count even when both members have joined.
pub(super) async fn other_member(room: &Room) -> Result<OwnedUserId, AuthError> {
    let members = room
        .members(matrix_sdk::RoomMemberships::JOIN)
        .await
        .map_err(|_| AuthError::Forbidden)?;
    let mut others = members
        .iter()
        .map(|m| m.user_id())
        .filter(|user| *user != room.own_user_id());
    let expected = others.next().ok_or(AuthError::Forbidden)?;
    if others.next().is_some() || crate::organize::blocked_users(&room.client()).contains(expected)
    {
        return Err(AuthError::Forbidden);
    }
    Ok(expected.to_owned())
}

pub(super) async fn watch(feed: Arc<SyncFeed>, room: &Room, id: &str, local: &str) -> CallPhase {
    let mut sent = None;
    loop {
        let peer = {
            let line = feed.line();
            let Some(d) = &line.direct else {
                return CallPhase::Ended;
            };
            if !line.live(id) || d.local != local {
                return CallPhase::Ended;
            }
            if d.seen
                .is_some_and(|at| at.elapsed() > Duration::from_secs(40))
                || room.state() != RoomState::Joined
                || !room.encryption_state().is_encrypted()
                || room.has_active_room_call()
                || room.joined_members_count() > 2
            {
                return CallPhase::Failed;
            }
            d.peer.clone()
        };
        if let Some(peer) = peer
            && sent.is_none_or(|at: Instant| at.elapsed() >= Duration::from_secs(12))
        {
            if other_member(room).await.as_ref() != Ok(&peer.user) {
                return CallPhase::Ended;
            }
            let body = json!({"room_id":room.room_id(),"id":local,"recipient":peer.member});
            let recipients =
                std::collections::BTreeMap::from([(peer.user, vec![peer.device.into()])]);
            let client = room.client();
            let result = timeout(
                Duration::from_secs(10),
                client.send_encrypted_to_device(
                    &MEMBER.into(),
                    recipients,
                    Raw::from_json(serde_json::value::to_raw_value(&body).unwrap()),
                ),
            )
            .await;
            if !matches!(result,Ok(Ok(failures)) if failures.is_empty()) {
                return CallPhase::Failed;
            }
            sent = Some(Instant::now());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[test]
fn only_the_other_member_can_confirm_this_attempt_and_first_device_wins() {
    let user = ruma::user_id!("@peer:other.example").to_owned();
    let device: OwnedDeviceId = "phone".into();
    let mut direct = Direct {
        room: "!room:example.org".into(),
        local: Uuid::new_v4().to_string(),
        service: Url::parse("https://rtc.example.org/").unwrap(),
        expected: user.clone(),
        remote_host: false,
        peer: None,
        seen: None,
        approval: None,
    };
    let remote = Uuid::new_v4().to_string();
    let packet = json!({"room_id":direct.room,"recipient":direct.local,"id":remote});
    for (field, bad) in [
        ("room_id", "!other:example.org"),
        ("recipient", &Uuid::new_v4().to_string()),
        ("id", ""),
    ] {
        let mut stale = packet.clone();
        stale[field] = json!(bad);
        direct.accept(&stale, &user, &device);
    }
    direct.accept(
        &packet,
        &ruma::user_id!("@other:example.org").to_owned(),
        &device,
    );
    assert!(direct.participant().is_none());
    direct.accept(&packet, &user, &device);
    direct.accept(&packet, &user, &"other".into());
    let mut next = packet.clone();
    next["id"] = json!(Uuid::new_v4().to_string());
    direct.accept(&next, &user, &device);
    let peer = direct.participant().unwrap();
    assert_eq!(peer.device, device);
    assert_eq!(peer.member, remote);
}
