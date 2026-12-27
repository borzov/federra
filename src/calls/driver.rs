use super::{CallPhase, ELEMENT, Line, Permissions, bridge::Bridge, line::now, settings};
use crate::{ChatError, Session, TrustShield, tr};
use axum::extract::ws::{Message, WebSocket};
use matrix_sdk::{
    Room, RoomState,
    widget::{ClientProperties, WidgetDriver, WidgetDriverHandle, WidgetSettings},
};
use ruma::api::client::rtc::RtcTransport;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::oneshot,
    time::{Instant, interval, timeout},
};

#[uniffi::export]
impl Session {
    pub fn start_call(
        &self,
        room_id: String,
        video: bool,
        answering: Option<String>,
    ) -> Result<String, ChatError> {
        let room = self.joined(&room_id)?;
        let feed = self.sync_feed();
        let (id, mut stop) = feed
            .line()
            .begin(&room_id, video, answering.as_deref(), now())
            .ok_or(ChatError::Call)?;
        let prepared = self.runtime.block_on(async {
            tokio::select! {
                _ = &mut stop => None,
                result = timeout(Duration::from_secs(20), self.prepare_call(&room,video,answering.is_some())) => result.ok().flatten(),
            }
        });
        let Some((bridge, call)) = prepared else {
            feed.line().finish(&id, CallPhase::Failed, now());
            return Err(ChatError::Call);
        };
        let url = bridge.url();
        let calls = feed.calls.clone();
        self.runtime.spawn(async move {
            let phase = tokio::select! {
                _ = &mut stop => CallPhase::Ended,
                result = timeout(Duration::from_secs(45),bridge.connect(ELEMENT.into())) => match result {
                    Ok(Some(socket)) => call.run(socket,&calls,&id,stop).await,
                    _ => CallPhase::Failed,
                }
            };
            calls.lock().unwrap_or_else(|e|e.into_inner()).finish(&id,phase,now());
        });
        Ok(url)
    }
}

impl Session {
    async fn prepare_call(&self, room: &Room, video: bool, answer: bool) -> Option<(Bridge, Call)> {
        if room.is_space()
            || !room.latest_encryption_state().await.ok()?.is_encrypted()
            || matches!(
                crate::security::inspect_room_trust(self, room).await.shield,
                TrustShield::PinChanged | TrustShield::IdentityChanged
            )
        {
            return None;
        }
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
        let settings = settings(
            bridge.origin(),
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
        Some((
            bridge,
            Call {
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
    room: Room,
    device: ruma::OwnedDeviceId,
    settings: WidgetSettings,
    url: url::Url,
    transports: Vec<RtcTransport>,
    strict: bool,
}

async fn trusted_recipients(body: &Value, room: &Room, strict: bool) -> bool {
    let Some(users) = body["messages"].as_object() else {
        return false;
    };
    let client = room.client();
    let encryption = client.encryption();
    for (user, devices) in users {
        let Ok(user) = ruma::UserId::parse(user) else {
            return false;
        };
        let Some(devices) = devices.as_object() else {
            return false;
        };
        for (device, content) in devices {
            let id: &ruma::DeviceId = device.as_str().into();
            if device == "*"
                || !room.is_device_in_active_room_call(&user, id)
                || content
                    .get("room_id")
                    .is_some_and(|r| r != room.room_id().as_str())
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

fn permitted(data: &Value, room: &Room, transports: &[RtcTransport]) -> bool {
    let body = &data["data"];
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
        let mut joined = false;
        let relay = relay(
            &self.room,
            &self.transports,
            self.strict,
            &widget,
            &handle,
            socket,
            stop,
        );
        let driver = driver.run(self.room.clone(), permissions);
        tokio::pin!(relay, driver);
        loop {
            tokio::select! {
                _ = &mut driver => return CallPhase::Failed,
                result = &mut relay =>return match result {Ok(phase)=>phase, Err(())=>CallPhase::Failed},
                _ = tick.tick() => {
                    if self.room.state()!=RoomState::Joined || !self.room.encryption_state().is_encrypted() {return CallPhase::Failed;}
                    let present=self.room.is_device_in_active_room_call(self.room.own_user_id(),&self.device);
                    // Membership is observable here. Media connection and quality belong to Element Call.
                    let phase=if present {joined=true;CallPhase::Active} else if joined {CallPhase::Reconnecting} else {CallPhase::Connecting};
                    calls.lock().unwrap_or_else(|e|e.into_inner()).transition(id,phase,now());
                }
            }
        }
    }
}

async fn relay(
    room: &Room,
    transports: &[RtcTransport],
    strict: bool,
    widget: &str,
    handle: &WidgetDriverHandle,
    mut socket: WebSocket,
    mut stop: oneshot::Receiver<()>,
) -> Result<CallPhase, ()> {
    let mut ending = false;
    let grace = Duration::from_secs(3);
    let mut deadline = Instant::now() + Duration::from_secs(90);
    let mut loaded = false;
    loop {
        tokio::select! {
            _=tokio::time::sleep_until(deadline), if ending || !loaded =>return if ending {Ok(CallPhase::Ended)} else {Err(())},
            _=&mut stop, if !ending=>{
                ending=true;
                deadline=Instant::now()+grace;
                let hangup=json!({"api":"toWidget","widgetId":widget,"action":"im.vector.hangup","requestId":uuid::Uuid::new_v4().to_string(),"data":{}});
                write(&mut socket,hangup.to_string()).await?;
            }
            message=handle.recv()=>write(&mut socket,message.ok_or(())?).await?,
            message=socket.recv()=>{
                let Some(Ok(Message::Text(raw)))=message else {return Err(())};
                let mut packet:Value=serde_json::from_str(raw.as_str()).map_err(|_|())?;
                if packet["widgetId"]!=widget {return Err(())}
                if packet["api"]=="fromWidget" {
                    if packet["action"]=="send_to_device" && !timeout(Duration::from_secs(3),trusted_recipients(&packet["data"],room,strict)).await.unwrap_or(false) {
                        return Ok(CallPhase::Untrusted);
                    }
                    if !permitted(&packet,room,transports) {
                        packet["response"]=json!({"error":{"message":"Forbidden"}});
                        write(&mut socket,packet.to_string()).await?;
                        continue;
                    }
                    let action=packet["action"].as_str().unwrap_or_default();
                    if action=="content_loaded" {loaded=true;}
                    if matches!(action,"im.vector.hangup"|"io.element.close"|"io.element.device_mute"){
                        if action!="io.element.device_mute" && !ending {ending=true;deadline=Instant::now()+grace;}
                        packet["response"]=json!({});
                        write(&mut socket,packet.to_string()).await?;
                        continue;
                    }
                }
                if !handle.send(raw.to_string()){return Err(())}
            }
        }
    }
}
