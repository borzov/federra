//! MatrixRTC membership and short-lived SFU authorization.
mod auth;
#[cfg(native_calls)]
mod desktop;
#[cfg(native_calls)]
pub(crate) mod direct;
pub(crate) mod keys;
pub(crate) mod sticky;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Format {
    #[cfg(test)]
    Legacy,
    Sticky,
}

use super::{CallPhase, MEMBERS, line::now};
use crate::Session;
use auth::{AuthError, Grant};
use matrix_sdk::{Room, deserialized_responses::RawAnySyncOrStrippedState};
use ruma::api::client::{
    delayed_events::update_delayed_event::{UpdateAction, msc4140_v1::Request},
    rtc::RtcTransport,
};
use ruma::events::rtc::notification::{CallIntent, NotificationType, RtcNotificationEventContent};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::{sleep, timeout};
use url::Url;

const LEAVE: Duration = Duration::from_secs(12);
const RENEW: Duration = Duration::from_secs(4);

fn service(transport: &Value) -> Option<Url> {
    if !matches!(transport["type"].as_str(), Some("livekit" | "m.livekit")) {
        return None;
    }
    Url::parse(transport["livekit_service_url"].as_str()?).ok()
}

// A remote member cannot nominate a new recipient for our OpenID token.
fn select_service(transports: &[RtcTransport], existing: Option<&Url>) -> Result<Url, AuthError> {
    transports
        .iter()
        .filter_map(|t| service(&serde_json::to_value(t).ok()?))
        .find(|url| existing.is_none_or(|required| required == url))
        .ok_or(AuthError::Transport)
}

async fn current_service(room: &Room) -> Result<Option<Url>, AuthError> {
    if !room.has_active_room_call() {
        return Ok(None);
    }
    let events = room
        .get_state_events(MEMBERS.into())
        .await
        .map_err(|_| AuthError::Transport)?;
    let mut active = Vec::new();
    for state in events {
        let RawAnySyncOrStrippedState::Sync(raw) = state else {
            continue;
        };
        let event: Value = raw.deserialize_as().map_err(|_| AuthError::Transport)?;
        let c = &event["content"];
        if c["application"] != "m.call" || c["scope"] != "m.room" || c["call_id"] != "" {
            continue;
        }
        let Some(device) = c["device_id"].as_str() else {
            continue;
        };
        let Some(user) = event["sender"]
            .as_str()
            .and_then(|s| ruma::UserId::parse(s).ok())
        else {
            continue;
        };
        if !room.is_device_in_active_room_call(&user, device.into()) {
            continue;
        }
        let created = c["created_ts"]
            .as_u64()
            .or_else(|| event["origin_server_ts"].as_u64())
            .ok_or(AuthError::Transport)?;
        active.push((created, service(&c["foci_preferred"][0])));
    }
    active
        .into_iter()
        .min_by_key(|row| row.0)
        .and_then(|row| row.1)
        .map(Some)
        .ok_or(AuthError::Transport)
}

struct Membership {
    room: Room,
    delay: String,
}

impl Membership {
    async fn join(room: Room, service: &Url, video: bool) -> Result<Self, AuthError> {
        let user = room.own_user_id();
        let client = room.client();
        let device = client.device_id().ok_or(AuthError::Forbidden)?;
        let key = format!("_{user}_{device}_m.call");
        let content = json!({
            "application":"m.call", "call_id":"", "scope":"m.room",
            "device_id":device, "membershipID":format!("{user}:{device}"),
            "expires": 14400000, "m.call.intent":if video {"video"} else {"audio"},
            "focus_active":{"type":"livekit","focus_selection":"multi_sfu"},
            "foci_preferred":[{"type":"livekit","livekit_alias":room.room_id(),
                "livekit_service_url":service.as_str().trim_end_matches('/')}]
        });
        let Ok(Ok(delay)) = timeout(
            RENEW,
            room.send_state_event_raw(MEMBERS, &key, json!({}))
                .into_delayed(LEAVE),
        )
        .await
        else {
            // A lost response doesn't mean the homeserver lost the delayed event.
            sleep(LEAVE).await;
            return Err(AuthError::Transport);
        };
        let joined = Self {
            room,
            delay: delay.delay_id,
        };
        if !timeout(
            RENEW,
            joined.room.send_state_event_raw(MEMBERS, &key, content),
        )
        .await
        .is_ok_and(|r| r.is_ok())
            || !joined.update(UpdateAction::Restart).await
        {
            joined.leave().await;
            return Err(AuthError::Transport);
        }
        Ok(joined)
    }

    async fn leave(&self) {
        if !self.update(UpdateAction::Send).await {
            // Keep the guard until a delayed leave can no longer clear the next membership.
            sleep(LEAVE).await;
        }
    }

    async fn update(&self, action: UpdateAction) -> bool {
        let request = Request::new(self.delay.clone(), action);
        timeout(RENEW, async { self.room.client().send(request).await })
            .await
            .is_ok_and(|r| r.is_ok())
    }
}

impl Session {
    #[cfg(test)]
    pub(crate) fn start_native_call(
        &self,
        room_id: String,
        video: bool,
        answering: Option<String>,
    ) -> Result<String, AuthError> {
        self.prepare_native_call(room_id, video, answering, Format::Legacy)
            .map(|(id, _)| id)
    }

    #[cfg(test)]
    pub(crate) fn prepare_native_call(
        &self,
        room_id: String,
        video: bool,
        answering: Option<String>,
        format: Format,
    ) -> Result<(String, Grant), AuthError> {
        let room = self.joined(&room_id).map_err(|_| AuthError::Forbidden)?;
        let feed = self.sync_feed();
        let (id, stop) = feed
            .line()
            .begin(&room_id, video, answering.as_deref(), now())
            .ok_or(AuthError::Forbidden)?;
        self.runtime
            .block_on(self.join_native(room, video, answering.is_some(), format, id, stop))
            .map(|(id, grant, _, _)| (id, grant))
    }

    async fn join_native(
        &self,
        room: Room,
        video: bool,
        answering: bool,
        format: Format,
        id: String,
        mut stop: tokio::sync::oneshot::Receiver<()>,
    ) -> Result<(String, Grant, Option<String>, Url), AuthError> {
        let feed = self.sync_feed();
        let member_id = (format == Format::Sticky).then(|| uuid::Uuid::new_v4().to_string());
        let prepare = async {
            let guard = feed.call_guard.clone().lock_owned().await;
            if format == Format::Sticky {
                self.check_call_security(&room).await
            } else {
                self.check_call_room(&room).await
            }
            .ok_or(AuthError::Forbidden)?;
            let transports = self
                .client
                .discover_rtc_transports()
                .await
                .ok()
                .flatten()
                .unwrap_or_default();
            #[cfg(native_calls)]
            if format == Format::Sticky
                && (if answering {
                    feed.line().direct.is_some()
                } else {
                    room.direct_targets_length() == 1
                        && !self
                            .client
                            .supports_sticky_events()
                            .await
                            .map_err(|_| AuthError::Transport)?
                })
            {
                let (local, service, grant) =
                    direct::prepare(&feed, &room, &id, answering, &transports).await?;
                return Ok((guard, service, grant, !answering, None, Some(local)));
            }
            let subscription = if format == Format::Sticky {
                Some(sticky::subscribe(&room).await?)
            } else {
                None
            };
            let existing = if subscription.is_some() {
                let mut members = sticky::members(&room);
                let first = members.next().map(|m| m.3);
                if members.any(|m| Some(&m.3) != first.as_ref()) {
                    return Err(AuthError::Transport);
                }
                first
            } else {
                current_service(&room).await?
            };
            if answering && existing.is_none() {
                return Err(AuthError::Transport);
            }
            let service = select_service(&transports, existing.as_ref())?;
            let grant = auth::authorize(&room, &service).await?;
            let ring = existing.is_none() && room.direct_targets_length() > 0;
            Ok((guard, service, Some(grant), ring, subscription, member_id))
        };
        let result = async {
            let (guard, service, grant, ring, subscription, member_id) = tokio::select! {
                _ = &mut stop => return Err(AuthError::Forbidden),
                result = timeout(Duration::from_secs(30),prepare) => result.unwrap_or(Err(AuthError::Transport))?,
            };
            // Finish the bounded state writes even when stop arrives during join.
            let membership = match member_id.as_deref() {
                None => Some(Membership::join(room.clone(), &service, video).await?),
                Some(member) if subscription.is_some() => Some(sticky::join(room.clone(), &service, video, member).await?),
                Some(_) => None,
            };
            if ring && !feed.line().live(&id) {
                if let Some(m) = &membership { m.leave().await; }
                return Err(AuthError::Forbidden);
            }
            if ring {
                let mut invitation = RtcNotificationEventContent::new(
                    ruma::MilliSecondsSinceUnixEpoch::now(),
                    Duration::from_secs(60),
                    NotificationType::Ring,
                );
                invitation.call_intent = Some(if video {
                    CallIntent::Video
                } else {
                    CallIntent::Audio
                });
                let content = json!(invitation);
                #[cfg(native_calls)]
                let content = {
                    let mut content = content;
                    if let Some(d) = &feed.line().direct {
                        content[direct::MEMBER] = d.offer();
                    }
                    content
                };
                match timeout(Duration::from_secs(10), room.send_raw("m.rtc.notification", content)).await {
                    Ok(Ok(event)) => {
                        let mut line = feed.line();
                        if line.live(&id) {
                            line.native_invitation = Some(event.response.event_id.to_string());
                        }
                    }
                    _ => {
                        if let Some(m) = &membership { m.leave().await; }
                        return Err(AuthError::Transport);
                    }
                }
            }
            let grant = match grant {
                Some(grant) => grant,
                #[cfg(native_calls)]
                None => {
                    let guest = tokio::select! {
                        _ = &mut stop => Err(AuthError::Forbidden),
                        result = timeout(Duration::from_secs(60), direct::guest_grant(&feed, &room, &id, &service)) =>
                            result.unwrap_or(Err(AuthError::Connection)),
                    };
                    if guest.is_err() {
                        let _ = timeout(RENEW, room.send_raw(direct::LEAVE, json!({"id":member_id}))).await;
                    }
                    guest?
                }
                #[cfg(not(native_calls))]
                None => return Err(AuthError::Transport),
            };
            if !feed.line().live(&id) {
                if let Some(m) = &membership { m.leave().await; }
                return Err(AuthError::Forbidden);
            }
            Ok((guard, membership, grant, subscription, service, member_id))
        }.await;
        let (guard, member, grant, subscription, service, member_id) =
            result.inspect_err(|error| {
                let mut line = feed.line();
                if line.live(&id) {
                    #[cfg(native_calls)]
                    {
                        line.problem = Some(desktop::auth_message(error));
                    }
                    #[cfg(not(native_calls))]
                    let _ = error;
                    line.finish(&id, CallPhase::Failed, now());
                }
            })?;
        let attempt = id.clone();
        #[cfg(native_calls)]
        let local = member_id.clone();
        self.runtime.spawn(async move {
            let _guard = guard;
            let Some(member) = member else {
                #[cfg(native_calls)]
                if let Some(local) = local {
                    let phase = tokio::select! {
                        _ = &mut stop => CallPhase::Ended,
                        phase = direct::watch(feed.clone(), &room, &attempt, &local) => phase,
                    };
                    {
                        let mut line = feed.line();
                        if phase == CallPhase::Failed && line.live(&attempt) {
                            line.problem = Some(crate::tr::native_call_keys().to_owned());
                        }
                        line.finish(&attempt, phase, now());
                    }
                    let _ = timeout(RENEW, room.send_raw(direct::LEAVE, json!({"id":local}))).await;
                }
                return;
            };
            let watch = async {
                if let Some(sync) = subscription {
                    while sync.sync_once().await.is_ok() {}
                } else {
                    std::future::pending::<()>().await;
                }
            };
            tokio::pin!(watch);
            let phase = loop {
                tokio::select! {
                    _ = &mut stop => break CallPhase::Ended,
                    _ = &mut watch => break CallPhase::Failed,
                    _ = sleep(RENEW) => if !member.update(UpdateAction::Restart).await {
                        break CallPhase::Failed;
                    }
                }
            };
            feed.line().finish(&attempt, phase, now());
            member.leave().await;
        });
        Ok((id, grant, member_id, service))
    }
}

#[test]
fn existing_focus_must_be_announced_locally() {
    let offered = |url: &str| {
        serde_json::from_value(json!({"type":"livekit","livekit_service_url":url})).unwrap()
    };
    let list = [offered("https://one.test"), offered("https://two.test")];
    let second = Url::parse("https://two.test").unwrap();
    assert_eq!(select_service(&list, Some(&second)).unwrap(), second);
    assert!(select_service(&list, Some(&Url::parse("https://foreign.test").unwrap())).is_err());
    assert!(select_service(&[], None).is_err());
}
