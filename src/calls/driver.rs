use super::{
    CallPhase, Line, Permissions,
    bridge::Bridge,
    element,
    line::{Control, now},
    settings,
};
use crate::{ChatError, Session, TrustShield, tr};
use axum::extract::ws::{Message, WebSocket};
use matrix_sdk::{
    Room, RoomState,
    widget::{ClientProperties, WidgetDriver, WidgetDriverHandle, WidgetSettings},
};
use matrix_sdk_crypto::{IdentityState, RoomIdentityProvider};
use ruma::api::client::rtc::RtcTransport;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tokio::{
    sync::oneshot,
    time::{Instant, interval, timeout},
};

#[derive(uniffi::Record)]
pub struct CallLaunch {
    pub id: String,
    pub url: String,
    pub widget_port: u16,
}

#[uniffi::export]
impl Session {
    pub fn start_call(
        &self,
        room_id: String,
        video: bool,
        answering: Option<String>,
    ) -> Result<CallLaunch, ChatError> {
        let room = self.joined(&room_id)?;
        let feed = self.sync_feed();
        let (id, mut stop) = feed
            .line()
            .begin(&room_id, video, answering.as_deref(), now())
            .ok_or(ChatError::Call)?;
        let prepared = self.runtime.block_on(async {
            tokio::select! {
                _ = &mut stop => None,
                result = timeout(Duration::from_secs(20), async {
                    let guard = feed.call_guard.clone().lock_owned().await;
                    let (bridge, call) = self.prepare_call(&room, video, answering.is_some()).await?;
                    Some((bridge, call, guard))
                }) => result.ok().flatten(),
            }
        });
        let Some((bridge, call, guard)) = prepared else {
            feed.line().finish(&id, CallPhase::Failed, now());
            return Err(ChatError::Call);
        };
        let launch = CallLaunch {
            id: id.clone(),
            url: bridge.url(),
            widget_port: call.url.port().ok_or(ChatError::Call)?,
        };
        let calls = feed.calls.clone();
        self.runtime.spawn(async move {
            let _guard = guard;
            let phase = tokio::select! {
                _ = &mut stop => CallPhase::Ended,
                result = timeout(Duration::from_secs(45), bridge.connect(call.url.origin().ascii_serialization())) => match result {
                    Ok(Some(socket)) => call.run(socket, &calls, &id, stop).await,
                    _ => CallPhase::Failed,
                }
            };
            calls.lock().unwrap_or_else(|e| e.into_inner()).finish(&id, phase, now());
        });
        Ok(launch)
    }
}

impl Session {
    pub(crate) async fn check_call_room(&self, room: &Room) -> Option<()> {
        if !room.power_levels().await.ok()?.user_can_send_state(
            room.own_user_id(),
            ruma::events::StateEventType::from(super::MEMBERS),
        ) {
            return None;
        }
        self.check_call_security(room).await
    }

    pub(crate) async fn check_call_security(&self, room: &Room) -> Option<()> {
        if room.is_space()
            || !room.latest_encryption_state().await.ok()?.is_encrypted()
            || matches!(
                crate::security::inspect_room_trust(self, room).await.shield,
                TrustShield::PinChanged | TrustShield::IdentityChanged
            )
        {
            return None;
        }
        Some(())
    }

    async fn prepare_call(&self, room: &Room, video: bool, answer: bool) -> Option<(Bridge, Call)> {
        self.check_call_room(room).await?;
        let ongoing = room.has_active_room_call() || answer;
        let transports = self
            .client
            .discover_rtc_transports()
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        if !ongoing
            && !transports
                .iter()
                .any(|t| matches!(t.transport_type(), "livekit" | "m.livekit"))
        {
            return None;
        }
        let bridge = Bridge::bind().await.ok()?;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.ok()?;
        let origin = format!("http://{}", listener.local_addr().ok()?);
        let settings = settings(
            bridge.origin(),
            &origin,
            room.direct_targets_length() > 0,
            ongoing,
            video,
        )
        .ok()?;
        let props = ClientProperties::new(
            "io.federra",
            crate::desktop_language().parse().ok(),
            Some("dark".into()),
        );
        let url = settings.generate_webview_url(room, props).await.ok()?;
        let device = self.client.device_id()?.to_owned();
        let parent = bridge.origin().into();
        Some((
            bridge,
            Call {
                parent,
                listener,
                room: room.clone(),
                device,
                settings,
                url,
                transports,
                strict: !self.active_security_settings().allow_unverified_devices,
            },
        ))
    }
}

struct Call {
    listener: tokio::net::TcpListener,
    parent: String,
    room: Room,
    device: ruma::OwnedDeviceId,
    settings: WidgetSettings,
    url: url::Url,
    transports: Vec<RtcTransport>,
    strict: bool,
}

pub(super) fn trusted_identity(identity: Option<IdentityState>, strict: bool) -> bool {
    match identity {
        Some(IdentityState::PinViolation | IdentityState::VerificationViolation) => false,
        None => !strict,
        _ => true,
    }
}

pub(super) async fn trusted_recipients(body: &Value, room: &Room, strict: bool) -> bool {
    let Some(users) = body["messages"].as_object() else {
        return false;
    };
    let client = room.client();
    let encryption = client.encryption();
    for (user, devices) in users {
        let Ok(user) = ruma::UserId::parse(user) else {
            return false;
        };
        let identity = room
            .user_identity(&user)
            .await
            .map(|identity| room.state_of(&identity));
        if !trusted_identity(identity, strict) {
            return false;
        }
        let Some(devices) = devices.as_object() else {
            return false;
        };
        for (device, content) in devices {
            let id: &ruma::DeviceId = device.as_str().into();
            if device == "*"
                || !room.is_device_in_active_room_call(&user, id)
                || content["room_id"] != room.room_id().as_str()
            {
                return false;
            }
            if strict
                && !encryption
                    .get_device(&user, id)
                    .await
                    .ok()
                    .flatten()
                    .is_some_and(|d| d.is_cross_signed_by_owner())
            {
                return false;
            }
        }
    }
    true
}

fn for_widget(data: &Value, room: &str) -> bool {
    data["api"] != "toWidget"
        || data["action"] != "send_to_device"
        || (data["data"]["encrypted"] == true && data["data"]["content"]["room_id"] == room)
}

// Element Web 1.12.24 publishes a legacy membershipID of user:device but
// sends its local UUID in member.id. Element Call 0.30.2 matches all three
// identifiers before installing a key. Leave modern and sticky keys intact.
fn legacy_key(
    packet: &Value,
    room: &str,
    active: impl FnOnce(&ruma::UserId, &ruma::DeviceId) -> bool,
) -> Option<Value> {
    let event = &packet["data"];
    let content = &event["content"];
    let member = &content["member"];
    if packet["api"] != "toWidget"
        || packet["action"] != "send_to_device"
        || !for_widget(packet, room)
        || event["type"] != "io.element.call.encryption_keys"
        || content.get("member_id").is_some()
        || content.get("media_key").is_some()
        || !content["keys"].is_object()
        || content["session"]["application"] != "m.call"
        || content["session"]["scope"] != "m.room"
        || content["session"]["call_id"] != ""
        || uuid::Uuid::parse_str(member["id"].as_str()?)
            .ok()?
            .get_version_num()
            != 4
    {
        return None;
    }
    let sender = ruma::UserId::parse(event["sender"].as_str()?).ok()?;
    let device = member["claimed_device_id"].as_str()?;
    if !active(&sender, device.into()) {
        return None;
    }
    let mut adjusted = packet.clone();
    adjusted["data"]["content"]["member"]["id"] = json!(format!("{sender}:{device}"));
    Some(adjusted)
}

fn permitted(data: &Value, room: &Room, transports: &[RtcTransport], delay: Option<&str>) -> bool {
    let body = &data["data"];
    if matches!(
        data["action"].as_str(),
        Some(
            "org.matrix.msc4157.update_delayed_event"
                | "org.matrix.msc4533.rtc_livekit_delegate_delayed_leave"
        )
    ) && (delay.is_none() || body["delay_id"].as_str() != delay)
    {
        return false;
    }
    match data["action"].as_str() {
        Some(
            "org.matrix.msc4533.rtc_livekit_get_token"
            | "org.matrix.msc4533.rtc_livekit_delegate_delayed_leave",
        ) => {
            body["room_id"] == room.room_id().as_str()
                && transports.iter().any(|t| {
                    matches!(t.transport_type(), "livekit" | "m.livekit")
                        && body["url"]
                            .as_str()
                            .is_some_and(|url| url.starts_with("wss://") && t.data()["url"] == url)
                })
        }
        _ => true,
    }
}

async fn write(socket: &mut WebSocket, message: String) -> Result<(), ()> {
    timeout(
        Duration::from_secs(3),
        socket.send(Message::Text(message.into())),
    )
    .await
    .map_err(|_| ())?
    .map_err(|_| ())
}

#[derive(Default)]
struct Progress {
    joined: bool,
    lost: Option<Instant>,
}

// Element Call owns the media connection. We observe its join signal and both memberships.
impl Progress {
    fn phase(
        &mut self,
        request: Option<Instant>,
        local: bool,
        peer: bool,
        direct: bool,
        at: Instant,
    ) -> CallPhase {
        let Some(start) = request else {
            return CallPhase::Connecting;
        };
        if local && peer {
            self.joined = true;
            self.lost = None;
            CallPhase::Active
        } else if self.joined {
            if at.duration_since(*self.lost.get_or_insert(at)) >= Duration::from_secs(45) {
                CallPhase::Failed
            } else {
                CallPhase::Reconnecting
            }
        } else if !local && at.duration_since(start) >= Duration::from_secs(45) {
            CallPhase::Failed
        } else if direct && at.duration_since(start) >= Duration::from_secs(65) {
            CallPhase::Missed
        } else {
            CallPhase::Connecting
        }
    }
}

impl Call {
    async fn run(
        self,
        mut socket: WebSocket,
        calls: &Arc<Mutex<Line>>,
        id: &str,
        stop: oneshot::Receiver<()>,
    ) -> CallPhase {
        let widget = self.settings.widget_id().to_owned();
        let ready = json!({"id":widget,"url":self.url.as_str(),"ended":tr::call_ended(),"unsupported":tr::call_unavailable()});
        if write(&mut socket, ready.to_string()).await.is_err() {
            return CallPhase::Failed;
        }
        let permissions = Permissions(format!("{}_{}", self.room.own_user_id(), self.device));
        let (driver, handle) = WidgetDriver::new(self.settings);
        let mut tick = interval(Duration::from_secs(1));
        let mut progress = Progress::default();
        let channel = Channel {
            room: &self.room,
            transports: &self.transports,
            strict: self.strict,
            widget: &widget,
            handle: &handle,
            request: OnceLock::new(),
        };
        let relay = channel.relay(socket, stop, calls, id);
        let driver = driver.run(self.room.clone(), permissions);
        let assets = element::serve(self.listener, self.parent);
        tokio::pin!(relay, driver, assets);
        loop {
            tokio::select! {
                _ = &mut assets => return CallPhase::Failed,
                _ = &mut driver => return CallPhase::Failed,
                result = &mut relay => return result.unwrap_or(CallPhase::Failed),
                _ = tick.tick() => {
                    if self.room.state() != RoomState::Joined || !self.room.encryption_state().is_encrypted() {
                        return CallPhase::Failed;
                    }
                    let present = self.room.is_device_in_active_room_call(self.room.own_user_id(), &self.device);
                    let peer = self.room.active_room_call_participants().iter().any(|m| m != self.room.own_user_id());
                    let phase = progress.phase(
                        channel.request.get().copied(), present, peer,
                        self.room.direct_targets_length() > 0, Instant::now(),
                    );
                    if matches!(phase, CallPhase::Failed | CallPhase::Missed) { return phase; }
                    calls.lock().unwrap_or_else(|e| e.into_inner()).transition(id, phase, now());
                }
            }
        }
    }
}

struct Channel<'a> {
    room: &'a Room,
    transports: &'a [RtcTransport],
    strict: bool,
    widget: &'a str,
    handle: &'a WidgetDriverHandle,
    request: OnceLock<Instant>,
}

impl Channel<'_> {
    async fn relay(
        &self,
        mut socket: WebSocket,
        mut stop: oneshot::Receiver<()>,
        calls: &Mutex<Line>,
        id: &str,
    ) -> Result<CallPhase, ()> {
        let Self {
            room,
            transports,
            strict,
            widget,
            handle,
            request,
        } = self;
        let mut controls = calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .attach_controls(id);
        let mut ending = false;
        let grace = Duration::from_secs(3);
        let mut deadline = Instant::now() + Duration::from_secs(210);
        let mut delay = None;

        loop {
            tokio::select! {
                _ = tokio::time::sleep_until(deadline), if ending || request.get().is_none() => {
                    return if ending { Ok(CallPhase::Ended) } else { Err(()) };
                }
                _ = &mut stop, if !ending => {
                    ending = true;
                    deadline = Instant::now() + grace;
                    let hangup = json!({"api":"toWidget","widgetId":widget,"action":"im.vector.hangup","requestId":uuid::Uuid::new_v4().to_string(),"data":{}});
                    write(&mut socket, hangup.to_string()).await?;
                }
                Some(control) = controls.recv(), if !ending => {
                    let packet = match control {
                        Control::Focus => json!({"focus":true}),
                        Control::Microphone(enabled) => json!({
                            "api":"toWidget","widgetId":widget,"action":"io.element.device_mute",
                            "requestId":uuid::Uuid::new_v4().to_string(),"data":{"audio_enabled":enabled}
                        }),
                    };
                    write(&mut socket, packet.to_string()).await?;
                }
                message = handle.recv() => {
                    let raw = message.ok_or(())?;
                    let packet: Value = serde_json::from_str(&raw).map_err(|_|())?;
                    if !for_widget(&packet, room.room_id().as_str()) {continue;}
                    if packet["action"] == "send_event" && let Some(id) = packet["response"]["delay_id"].as_str() {
                        delay = Some(id.to_owned());
                    }
                    let adjusted = legacy_key(&packet, room.room_id().as_str(), |user, device| {
                        room.is_device_in_active_room_call(user, device)
                    });
                    write(&mut socket, adjusted.map_or(raw, |p| p.to_string())).await?;
                }
                message = socket.recv() => {
                    let Some(Ok(Message::Text(raw))) = message else {return Err(())};
                    let mut packet: Value = serde_json::from_str(raw.as_str()).map_err(|_|())?;
                    if packet["widgetId"] != *widget {return Err(())}
                    if packet["action"] == "io.element.device_mute" {
                        let state = if packet["api"] == "fromWidget" { &packet["data"] } else { &packet["response"] };
                        if let Some(enabled) = state["audio_enabled"].as_bool() {
                            calls.lock().unwrap_or_else(|e| e.into_inner()).report_microphone(id, enabled);
                        }
                        if packet["api"] == "toWidget" { continue; }
                    }
                    if packet["api"] == "fromWidget" {
                        if packet["action"] == "send_to_device" && !timeout(
                            Duration::from_secs(3), trusted_recipients(&packet["data"], room, *strict)
                        ).await.unwrap_or(false) {
                            return Ok(CallPhase::Untrusted);
                        }
                        if !permitted(&packet, room, transports, delay.as_deref()) {
                            packet["response"] = json!({"error":{"message":"Forbidden"}});
                            write(&mut socket, packet.to_string()).await?;
                            continue;
                        }
                        let action = packet["action"].as_str().unwrap_or_default();
                        if action == "content_loaded" && !ending {
                            deadline = Instant::now() + Duration::from_secs(180);
                        }
                        if action == "io.element.join" {request.get_or_init(Instant::now);}
                        if matches!(action, "im.vector.hangup" | "io.element.close" | "io.element.device_mute" | "io.element.join") {
                            if matches!(action, "im.vector.hangup" | "io.element.close") && !ending {
                                ending = true;
                                deadline = Instant::now() + grace;
                            }
                            packet["response"] = json!({});
                            write(&mut socket, packet.to_string()).await?;
                            continue;
                        }
                    }
                    if !handle.send(raw.to_string()){return Err(())}
                }
            }
        }
    }
}

#[test]
fn joining_needs_widget_and_memberships_and_expires_on_disconnect() {
    let start = Instant::now();
    let later = start + Duration::from_secs(46);
    let mut progress = Progress::default();
    assert_eq!(
        progress.phase(None, true, true, true, start),
        CallPhase::Connecting
    );
    assert_eq!(
        progress.phase(Some(start), false, true, true, later),
        CallPhase::Failed
    );
    assert_eq!(
        progress.phase(Some(start), true, true, true, start),
        CallPhase::Active
    );
    assert_eq!(
        progress.phase(Some(start), true, false, true, start),
        CallPhase::Reconnecting
    );
    assert_eq!(
        progress.phase(Some(start), true, false, true, later),
        CallPhase::Failed
    );
}

#[test]
fn changed_identity_never_receives_new_call_keys() {
    for strict in [true, false] {
        assert!(!trusted_identity(Some(IdentityState::PinViolation), strict));
        assert!(!trusted_identity(
            Some(IdentityState::VerificationViolation),
            strict
        ));
        assert!(trusted_identity(Some(IdentityState::Verified), strict));
    }
    assert!(!trusted_identity(None, true));
}

#[test]
fn only_forward_encrypted_keys_for_this_room() {
    let mut packet = json!({"api":"toWidget","action":"send_to_device","data":{"encrypted":true,"content":{"room_id":"!r:a"}}});
    assert!(for_widget(&packet, "!r:a"));
    assert!(!for_widget(&packet, "!other:a"));
    packet["data"]["encrypted"] = json!(false);
    assert!(!for_widget(&packet, "!r:a"));
}

#[test]
fn legacy_key_requires_encrypted_room_session_and_active_sender_device() {
    let room = "!room:example.org";
    let packet = json!({
        "api":"toWidget", "action":"send_to_device",
        "data":{"encrypted":true,"sender":"@peer:example.org","type":"io.element.call.encryption_keys",
            "content":{"room_id":room,"member":{"id":uuid::Uuid::new_v4(),"claimed_device_id":"PHONE"},
                "session":{"application":"m.call","scope":"m.room","call_id":""},
                "keys":{"key":"fixture","index":1}}}
    });
    let active = |user: &ruma::UserId, device: &ruma::DeviceId| {
        user.as_str() == "@peer:example.org" && device.as_str() == "PHONE"
    };
    let mut expected = packet.clone();
    expected["data"]["content"]["member"]["id"] = json!("@peer:example.org:PHONE");
    assert_eq!(legacy_key(&packet, room, active), Some(expected.clone()));
    assert_eq!(legacy_key(&expected, room, active), None);
    assert_eq!(legacy_key(&packet, "!other:example.org", active), None);
    assert_eq!(legacy_key(&packet, room, |_, _| false), None);
    for (pointer, value) in [
        ("/api", json!("fromWidget")),
        ("/action", json!("send_event")),
        ("/data/type", json!("m.rtc.encryption_key")),
        ("/data/encrypted", json!(false)),
        ("/data/sender", json!("@other:example.org")),
        ("/data/content/session/call_id", json!("different")),
        ("/data/content/member/claimed_device_id", json!("OTHER")),
        ("/data/content/member/id", json!("not-a-uuid")),
    ] {
        let mut other = packet.clone();
        *other.pointer_mut(pointer).unwrap() = value;
        assert_eq!(legacy_key(&other, room, active), None);
    }
    for field in ["member_id", "media_key"] {
        let mut modern = packet.clone();
        modern["data"]["content"][field] = json!("preserve");
        assert_eq!(legacy_key(&modern, room, active), None);
    }
}
