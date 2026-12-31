// The normal /sync remains the sole consumer of to-device messages.
use super::{AuthError, LEAVE, Membership, RENEW, service};
use matrix_sdk::{Room, SlidingSync, sliding_sync::Version};
use ruma::api::client::sync::sync_events::msc4186::request::{RoomSubscription, StickyEvents};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::timeout;
use url::Url;

const TYPE: &str = "m.rtc.member";
const SLOT: &str = "m.call#ROOM";
const TTL: Duration = Duration::from_secs(3600);

pub(super) async fn subscribe(room: &Room) -> Result<SlidingSync, AuthError> {
    let client = room.client();
    if !client.supports_sticky_events().await.unwrap_or(false) || room.has_active_room_call() {
        return Err(AuthError::Transport);
    }
    if !room
        .power_levels()
        .await
        .map_err(|_| AuthError::Forbidden)?
        .user_can_send_message(room.own_user_id(), TYPE.into())
    {
        return Err(AuthError::Forbidden);
    }
    let mut extension = StickyEvents::default();
    extension.enabled = Some(true);
    let sync = client
        .sliding_sync("rtc")
        .map_err(|_| AuthError::Transport)?
        .version(Version::Unstable)
        .with_sticky_events_extension(extension)
        .build()
        .await
        .map_err(|_| AuthError::Transport)?;
    let mut sub = RoomSubscription::default();
    sub.required_state
        .push((ruma::events::StateEventType::RoomEncryption, String::new()));
    sub.timeline_limit = 10u32.into();
    sync.add_room_subscriptions(&[room.room_id()], Some(sub), false);
    sync.sync_once().await.map_err(|_| AuthError::Transport)?;
    Ok(sync)
}

pub(super) fn members(room: &Room) -> impl Iterator<Item = (String, String, String, Url)> {
    room.sticky_events().live().into_iter().filter_map(|item| {
        if item.key.event_type.to_string() != TYPE {
            return None;
        }
        let info = item.encryption_info()?;
        let ev: Value = item.raw().deserialize_as().ok()?;
        let c = &ev["content"];
        let m = &c["member"];
        let device = info.sender_device.as_ref()?;
        if !super::keys::trusted(&info.verification_state)
            || item.key.sender != info.sender
            || c["slot_id"] != SLOT
            || c["application"]["type"] != "m.call"
            || m["membership"] != "join"
            || m["user_id"] != info.sender.as_str()
            || m["device_id"] != device.as_str()
            || m["id"] != item.key.sticky_key
            || item.key.sticky_key.is_empty()
        {
            return None;
        }
        Some((
            info.sender.to_string(),
            device.to_string(),
            item.key.sticky_key,
            service(&c["transports"]["published"][0])?,
        ))
    })
}

pub(crate) fn active(room: &Room, user: &ruma::UserId, device: &ruma::DeviceId) -> Option<String> {
    let mut ids = members(room).filter(|(u, d, _, _)| u == user.as_str() && d == device.as_str());
    let id = ids.next()?.2;
    ids.next().is_none().then_some(id)
}

pub(super) async fn join(
    room: Room,
    service: &Url,
    video: bool,
    id: &str,
) -> Result<Membership, AuthError> {
    let client = room.client();
    let device = client.device_id().ok_or(AuthError::Forbidden)?;
    if room.has_active_room_call() || active(&room, room.own_user_id(), device).is_some() {
        return Err(AuthError::Forbidden);
    }
    let leave =
        json!({"slot_id":SLOT,"msc4354_sticky_key":id,"member":{"membership":"leave","id":id}});
    let content = json!({
        "slot_id":SLOT,"msc4354_sticky_key":id,
        "application":{"type":"m.call","intent":if video {"video"} else {"audio"}},
        "member":{"id":id,"membership":"join","user_id":room.own_user_id(),"device_id":device},
        "transports":{"published":[{"type":"m.livekit","livekit_service_url":service.as_str().trim_end_matches('/')}],"can_subscribe":["m.livekit"]}
    });
    let delay = timeout(
        RENEW,
        room.send_raw(TYPE, leave)
            .with_sticky_duration(TTL)
            .into_delayed(LEAVE),
    )
    .await
    .map_err(|_| AuthError::Transport)?
    .map_err(|_| AuthError::Transport)?
    .delay_id;
    let joined = Membership { room, delay };
    if !timeout(
        RENEW,
        joined
            .room
            .send_raw(TYPE, content)
            .with_sticky_duration(TTL),
    )
    .await
    .is_ok_and(|r| r.is_ok())
        || !joined.update(super::UpdateAction::Restart).await
    {
        joined.leave().await;
        return Err(AuthError::Transport);
    }
    Ok(joined)
}

fn alias(input: impl AsRef<[u8]>) -> String {
    use sha2::{Digest, Sha256};
    ruma::serde::Base64::<ruma::serde::base64::Standard>::new(Sha256::digest(input).to_vec())
        .encode()
}

#[cfg(test)]
pub(crate) fn room_name(room: &Room) -> String {
    alias(format!("{}|{SLOT}", room.room_id()))
}

// /sfu/get has used the room ID, a delimited hash and JSON tuple hashes.
// The JWT only selects a locally derived alias. LiveKit validates the token and
// MediaSession checks the actual name and identity on connect and reconnect.
pub(super) fn granted_room(jwt: &str, room: &str, local: &str, publisher: &str) -> Option<String> {
    use ruma::serde::{Base64, base64::UrlSafe};
    #[derive(serde::Deserialize)]
    struct Claims<'a> {
        sub: &'a str,
        #[serde(borrow)]
        video: Video<'a>,
    }
    #[derive(serde::Deserialize)]
    struct Video<'a> {
        room: &'a str,
        #[serde(rename = "roomJoin")]
        join: bool,
    }
    let (header, tail) = jwt.split_once('.')?;
    let (body, signature) = tail.split_once('.')?;
    if header.is_empty() || signature.is_empty() || signature.contains('.') {
        return None;
    }
    let raw = zeroize::Zeroizing::new(Base64::<UrlSafe>::parse(body).ok()?.into_inner());
    let claims: Claims<'_> = serde_json::from_slice(&raw).ok()?;
    if claims.sub != local || !claims.video.join {
        return None;
    }
    let name = claims.video.room;
    let stable = "m.call#room";
    (name == room
        || name == alias(format!("{room}|{SLOT}"))
        || name == alias(serde_json::to_vec(&[room, SLOT]).ok()?)
        || name == alias(serde_json::to_vec(&[room, stable]).ok()?)
        || name == alias(serde_json::to_vec(&[room, stable, publisher]).ok()?))
    .then(|| name.to_owned())
}

// A livekit_service_url publisher uses user:device even in Matrix 2.0.
// The UUID in the authenticated membership binds the key to this specific join.
pub(crate) fn identity(
    room: &Room,
    user: &ruma::UserId,
    device: &ruma::DeviceId,
) -> Option<String> {
    active(room, user, device)?;
    Some(format!("{user}:{device}"))
}

#[test]
fn grant_is_bound_to_the_expected_room_publisher_and_local_device() {
    use ruma::serde::{Base64, base64::UrlSafe};
    let local = "@alice:one.test:PHONE";
    let select = |room: &str, sub: &str, server: &str| {
        let payload = json!({"sub":sub,"video":{"room":room,"roomJoin":true}});
        let body = Base64::<UrlSafe>::new(payload.to_string().into_bytes()).encode();
        granted_room(
            &format!("header.{body}.signature"),
            "!r:one.test",
            local,
            server,
        )
    };
    let scoped = "HLcpUo6+h56XqmUg4U3Z3zJkTP7i0oQ3bgBeciex61M";
    for room in [
        "!r:one.test",
        "s/xRfx4MCzD7zTDjvpiiOaBS/0f+8ggoq674cqnZdGU",
        "N2YuEmA2UZmeaJEiKPM80o5NxhizTJwBU/0x2slFBxQ",
        "Clvr8cZN54ocFtIY/3Z6prpoXuBVql2D54uYHtVvPH8",
        scoped,
    ] {
        assert_eq!(select(room, local, "two.test").as_deref(), Some(room));
        assert!(select(room, "@alice:one.test:MAC", "two.test").is_none());
    }
    assert!(select("!other:one.test", local, "two.test").is_none());
    assert!(select(scoped, local, "one.test").is_none());
    assert!(granted_room("invalid", "!r:one.test", local, "two.test").is_none());
}
