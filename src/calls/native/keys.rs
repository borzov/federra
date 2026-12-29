// Test-only legacy MatrixRTC key transport. The SDK owns Olm and device trust.
use matrix_sdk::{
    Room,
    deserialized_responses::{ProcessedToDeviceEvent, VerificationLevel, VerificationState},
};
use ruma::{
    OwnedDeviceId, OwnedUserId,
    serde::{Base64, Raw},
};
use serde_json::{Value, json};
use std::sync::mpsc::SyncSender;
use zeroize::Zeroizing;

const LEGACY: &str = "io.element.call.encryption_keys";
pub(crate) type Key = Zeroizing<[u8; 16]>;

fn decode(event: &Value, room: &str, user: &str, device: &str) -> Option<(u8, Key)> {
    let c = &event["content"];
    let member = &c["member"];
    let identity = format!("{user}:{device}");
    if event["type"] != LEGACY
        || event["sender"] != user
        || c["room_id"] != room
        || member["claimed_device_id"] != device
        || c["session"]["application"] != "m.call"
        || c["session"]["scope"] != "m.room"
        || c["session"]["call_id"] != ""
        || c.get("member_id").is_some_and(|id| id != &identity)
        || c.get("media_key").is_some_and(|key| key != &c["keys"])
    {
        return None;
    }
    // Same compatibility exception as driver::legacy_key, after checking the Olm sender.
    if member["id"] != identity
        && (c.get("member_id").is_some()
            || c.get("media_key").is_some()
            || uuid::Uuid::parse_str(member["id"].as_str()?)
                .ok()?
                .get_version_num()
                != 4)
    {
        return None;
    }
    let index = u8::try_from(c["keys"]["index"].as_u64()?).ok()?;
    let bytes: Base64 = Base64::parse(c["keys"]["key"].as_str()?).ok()?;
    Some((index, Zeroizing::new(bytes.as_bytes().try_into().ok()?)))
}

pub(crate) struct Inbox {
    pub room: Room,
    pub user: OwnedUserId,
    pub device: OwnedDeviceId,
    pub keys: SyncSender<(u8, Key)>,
}

impl Inbox {
    pub(crate) fn receive(&self, event: &ProcessedToDeviceEvent) {
        let ProcessedToDeviceEvent::Decrypted {
            raw,
            encryption_info: info,
        } = event
        else {
            return;
        };
        if info.sender != self.user
            || info.sender_device.as_ref() != Some(&self.device)
            || !matches!(
                info.verification_state,
                VerificationState::Verified
                    | VerificationState::Unverified(VerificationLevel::UnverifiedIdentity)
            )
            || !self
                .room
                .is_device_in_active_room_call(&self.user, &self.device)
        {
            return;
        }
        if let Ok(event) = raw.deserialize_as::<Value>()
            && let Some(key) = decode(
                &event,
                self.room.room_id().as_str(),
                self.user.as_str(),
                self.device.as_str(),
            )
        {
            let _ = self.keys.try_send(key);
        }
    }
}

impl crate::Session {
    pub(crate) async fn send_media_key(
        &self,
        room: &Room,
        user: &ruma::UserId,
        device: &ruma::DeviceId,
        index: u8,
        key: &Key,
    ) -> Option<()> {
        self.check_call_room(room).await?;
        let own = self.client.device_id()?;
        let id = format!("{}:{own}", room.own_user_id());
        let media = json!({"index":index,"key":Base64::<ruma::serde::base64::Standard>::new(key.to_vec()).encode()});
        let body = json!({"room_id":room.room_id(),"member":{"id":id,"claimed_device_id":own},
            "session":{"application":"m.call","scope":"m.room","call_id":""},
            "keys":media, "media_key":media, "member_id":id});
        let packet = json!({"messages":{user.as_str():{device.as_str():body}}});
        if !super::super::driver::trusted_recipients(&packet, room, true).await
            || !room.is_device_in_active_room_call(room.own_user_id(), own)
        {
            return None;
        }
        let recipients =
            std::collections::BTreeMap::from([(user.to_owned(), vec![device.to_owned().into()])]);
        let failures = self
            .client
            .send_encrypted_to_device(
                &LEGACY.into(),
                recipients,
                Raw::from_json(serde_json::value::to_raw_value(&body).ok()?),
            )
            .await
            .ok()?;
        failures.is_empty().then_some(())
    }
}

#[test]
fn legacy_event_is_bound_to_the_expected_device_and_room() {
    let mut event = json!({"type":LEGACY,"sender":"@peer:lab","content":{
        "room_id":"!test:lab","member":{"claimed_device_id":"B","id":uuid::Uuid::new_v4()},
        "session":{"application":"m.call","scope":"m.room","call_id":""},
        "keys":{"index":255,"key":Base64::<ruma::serde::base64::Standard>::new(vec![42;16]).encode()}
    }});
    let parse = |e: &Value| decode(e, "!test:lab", "@peer:lab", "B");
    let (index, key) = parse(&event).unwrap();
    assert_eq!(index, 255);
    assert!(key.as_slice() == [42; 16]);
    for (path, value) in [
        ("/content/room_id", json!("!other:lab")),
        ("/content/session/call_id", json!("old")),
        ("/content/member/claimed_device_id", json!("C")),
        ("/content/member/id", json!("@peer:lab:C")),
        ("/content/keys/index", json!(256)),
        ("/content/keys/key", json!("AA")),
        ("/sender", json!("@other:lab")),
        ("/type", json!("m.rtc.encryption_key")),
    ] {
        let mut bad = event.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(parse(&bad).is_none());
    }
    event["content"]["member"]["id"] = json!("@peer:lab:B");
    event["content"]["member_id"] = json!("@peer:lab:B");
    event["content"]["media_key"] = event["content"]["keys"].clone();
    assert!(parse(&event).is_some());
    event["content"]["media_key"]["index"] = json!(0);
    assert!(parse(&event).is_none());
    event["content"]["media_key"]["index"] = json!(255);
    event["content"]["member_id"] = json!("@peer:lab:C");
    assert!(parse(&event).is_none());
}
