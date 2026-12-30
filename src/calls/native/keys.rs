// MatrixRTC key transport. The SDK owns Olm and device trust.
use matrix_sdk::{
    Room,
    deserialized_responses::{ProcessedToDeviceEvent, VerificationLevel, VerificationState},
};
use matrix_sdk_crypto::RoomIdentityProvider;
use ruma::{
    OwnedDeviceId, OwnedUserId,
    serde::{Base64, Raw},
};
use serde_json::{Value, json};
use std::sync::mpsc::SyncSender;
use zeroize::Zeroizing;

const STABLE: &str = "m.rtc.encryption_key";
const LEGACY: &str = "io.element.call.encryption_keys";
pub(crate) type Key = Zeroizing<Vec<u8>>;

fn decode(
    event: &Value,
    room: &str,
    user: &str,
    device: &str,
    generation: Option<&str>,
) -> Option<(u8, Key)> {
    let c = &event["content"];
    let member = &c["member"];
    if event["sender"] != user || c["room_id"] != room || member["claimed_device_id"] != device {
        return None;
    }
    if let Some(id) = generation {
        if event["type"] != STABLE
            || id.is_empty()
            || c["member_id"] != id
            || c.get("keys").is_some()
        {
            return None;
        }
        return material(&c["media_key"], 32);
    }
    let identity = format!("{user}:{device}");
    if event["type"] != LEGACY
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
    material(&c["keys"], 16)
}

fn material(key: &Value, length: usize) -> Option<(u8, Key)> {
    let index = u8::try_from(key["index"].as_u64()?).ok()?;
    let bytes: Base64 = Base64::parse(key["key"].as_str()?).ok()?;
    (bytes.as_bytes().len() == length).then(|| (index, Zeroizing::new(bytes.as_bytes().to_vec())))
}

pub(super) fn trusted(state: &VerificationState) -> bool {
    matches!(
        state,
        VerificationState::Verified
            | VerificationState::Unverified(VerificationLevel::UnverifiedIdentity)
    )
}

#[derive(Clone, PartialEq)]
struct Binding {
    #[cfg(native_calls)]
    direct: bool,
    local: String,
    remote: String,
}

// Sync can deliver an encrypted key before its sticky membership reaches the roster.
#[cfg(native_calls)]
pub(crate) struct EarlyKey {
    user: OwnedUserId,
    device: OwnedDeviceId,
    generation: String,
    index: u8,
    key: Key,
}

#[cfg(native_calls)]
impl EarlyKey {
    pub(crate) fn parse(event: &ProcessedToDeviceEvent, room: &str) -> Option<Self> {
        let ProcessedToDeviceEvent::Decrypted {
            raw,
            encryption_info: info,
        } = event
        else {
            return None;
        };
        if !trusted(&info.verification_state) {
            return None;
        }
        let device = info.sender_device.as_ref()?;
        let event = raw.deserialize_as::<Value>().ok()?;
        let generation = event["content"]["member_id"].as_str()?;
        let (index, key) = decode(
            &event,
            room,
            info.sender.as_str(),
            device.as_str(),
            Some(generation),
        )?;
        Some(Self {
            user: info.sender.clone(),
            device: device.clone(),
            generation: generation.to_owned(),
            index,
            key,
        })
    }
}

pub(crate) struct Inbox {
    generation: Option<Binding>,
    recent: std::collections::VecDeque<u8>,
    room: Room,
    user: OwnedUserId,
    device: OwnedDeviceId,
    // Queued notifications never own keys. Dropping the inbox erases pending bytes.
    keys: SyncSender<u8>,
    pending: std::collections::BTreeMap<u8, Key>,
}

impl Inbox {
    pub(crate) fn open(
        room: Room,
        user: OwnedUserId,
        device: OwnedDeviceId,
    ) -> Option<(Self, std::sync::mpsc::Receiver<u8>)> {
        if room.has_active_room_call() {
            return None;
        }
        let generation = Binding {
            #[cfg(native_calls)]
            direct: false,
            local: super::sticky::active(&room, room.own_user_id(), room.client().device_id()?)?,
            remote: super::sticky::active(&room, &user, &device)?,
        };
        Some(Self::channel(room, user, device, Some(generation)))
    }

    // The line owns both DM generations. Hangup drops the entire inbox.
    #[cfg(native_calls)]
    pub(super) fn direct(
        room: Room,
        user: OwnedUserId,
        device: OwnedDeviceId,
        local: String,
        remote: String,
    ) -> (Self, std::sync::mpsc::Receiver<u8>) {
        Self::channel(
            room,
            user,
            device,
            Some(Binding {
                direct: true,
                local,
                remote,
            }),
        )
    }

    // Web 1.12.24 does not publish the UUID from its key packets in room state.
    // Measure media interoperability only on the isolated Synapse fixture.
    #[cfg(test)]
    pub(crate) fn element_web_probe(
        room: Room,
        user: OwnedUserId,
        device: OwnedDeviceId,
    ) -> Option<(Self, std::sync::mpsc::Receiver<u8>)> {
        (room.client().homeserver().as_str() == "http://127.0.0.1:18708/"
            && user.as_str() == "@erin:localhost:8448")
            .then(|| Self::channel(room, user, device, None))
    }

    fn channel(
        room: Room,
        user: OwnedUserId,
        device: OwnedDeviceId,
        generation: Option<Binding>,
    ) -> (Self, std::sync::mpsc::Receiver<u8>) {
        let (keys, rx) = std::sync::mpsc::sync_channel(8);
        (
            Self {
                generation,
                room,
                user,
                device,
                keys,
                recent: Default::default(),
                pending: Default::default(),
            },
            rx,
        )
    }

    #[cfg(native_calls)]
    pub(super) fn identity(&self) -> String {
        format!("{}:{}", self.user, self.device)
    }

    pub(super) fn take(&mut self, index: u8) -> Option<Key> {
        let key = self.pending.remove(&index)?;
        self.active().then_some(key)
    }

    pub(super) fn active(&self) -> bool {
        match &self.generation {
            #[cfg(native_calls)]
            Some(id) if id.direct => {
                self.room.state() == matrix_sdk::RoomState::Joined
                    && self.room.encryption_state().is_encrypted()
                    && self.room.joined_members_count() <= 2
                    && !self.room.has_active_room_call()
            }
            Some(id) => {
                !self.room.has_active_room_call()
                    && super::sticky::active(&self.room, &self.user, &self.device).as_ref()
                        == Some(&id.remote)
                    && self.room.client().device_id().is_some_and(|device| {
                        super::sticky::active(&self.room, self.room.own_user_id(), device).as_ref()
                            == Some(&id.local)
                    })
            }
            None => self
                .room
                .is_device_in_active_room_call(&self.user, &self.device),
        }
    }

    #[cfg(native_calls)]
    pub(super) fn adopt(&mut self, early: &mut std::collections::VecDeque<EarlyKey>) {
        for _ in 0..early.len() {
            let Some(packet) = early.pop_front() else {
                break;
            };
            if packet.user != self.user || packet.device != self.device {
                early.push_back(packet);
                continue;
            }
            if self
                .generation
                .as_ref()
                .is_some_and(|id| id.remote == packet.generation)
                && self.active()
            {
                self.enqueue(packet.index, packet.key);
            }
        }
    }

    pub(crate) fn receive(&mut self, event: &ProcessedToDeviceEvent) -> bool {
        let ProcessedToDeviceEvent::Decrypted {
            raw,
            encryption_info: info,
        } = event
        else {
            return false;
        };
        if info.sender != self.user
            || info.sender_device.as_ref() != Some(&self.device)
            || !trusted(&info.verification_state)
            || !self.active()
        {
            return false;
        }
        if let Ok(event) = raw.deserialize_as::<Value>()
            && let Some((index, key)) = decode(
                &event,
                self.room.room_id().as_str(),
                self.user.as_str(),
                self.device.as_str(),
                self.generation.as_ref().map(|id| id.remote.as_str()),
            )
        {
            self.enqueue(index, key);
            return true;
        }
        false
    }

    fn enqueue(&mut self, index: u8, key: Key) {
        if !self.recent.contains(&index)
            && self.pending.len() < 8
            && self.keys.try_send(index).is_ok()
        {
            if self.recent.len() == 32 {
                self.recent.pop_front();
            }
            self.recent.push_back(index);
            self.pending.insert(index, key);
        }
    }
}

impl crate::Session {
    #[cfg(test)]
    pub(crate) fn take_media_key(&self, attempt: &str, index: u8) -> Option<Key> {
        let feed = self.sync_feed();
        let mut line = feed.line();
        if !line.live(attempt) {
            return None;
        }
        let [inbox] = line.native_inboxes.as_mut_slice() else {
            return None;
        };
        inbox.take(index)
    }

    fn current_binding(
        &self,
        attempt: &str,
        room: &Room,
        user: &ruma::UserId,
        device: &ruma::DeviceId,
    ) -> Option<Option<Binding>> {
        let feed = self.sync_feed();
        let line = feed.line();
        let inbox = line
            .native_inboxes
            .iter()
            .find(|entry| entry.user == user && entry.device == device)?;
        (line.live(attempt) && inbox.room.room_id() == room.room_id() && inbox.active())
            .then(|| inbox.generation.clone())
    }

    pub(crate) async fn send_media_key(
        &self,
        attempt: &str,
        room: &Room,
        user: &ruma::UserId,
        device: &ruma::DeviceId,
        index: u8,
        key: &Key,
    ) -> Option<()> {
        let generation = self.current_binding(attempt, room, user, device)?;
        if generation.is_some() {
            self.check_call_security(room).await?;
        } else {
            self.check_call_room(room).await?;
        }
        let own = self.client.device_id()?;
        let expected = if generation.is_some() { 32 } else { 16 };
        if key.len() != expected {
            return None;
        }
        let media = json!({"index":index,"key":Base64::<ruma::serde::base64::Standard>::new(key.to_vec()).encode()});
        let (kind, body) = if let Some(binding) = &generation {
            let identity = room
                .user_identity(user)
                .await
                .map(|identity| room.state_of(&identity));
            if !super::super::driver::trusted_identity(identity, true)
                || !self
                    .client
                    .encryption()
                    .get_device(user, device)
                    .await
                    .ok()??
                    .is_cross_signed_by_owner()
            {
                return None;
            }
            (
                STABLE,
                json!({"room_id":room.room_id(),"member_id":binding.local,"member":{"claimed_device_id":own},"media_key":media}),
            )
        } else {
            let id = format!("{}:{own}", room.own_user_id());
            let body = json!({"room_id":room.room_id(),"member":{"id":id,"claimed_device_id":own},
                "session":{"application":"m.call","scope":"m.room","call_id":""},
                "keys":media, "media_key":media, "member_id":id});
            let packet = json!({"messages":{user.as_str():{device.as_str():body}}});
            if !super::super::driver::trusted_recipients(&packet, room, true).await
                || !room.is_device_in_active_room_call(room.own_user_id(), own)
            {
                return None;
            }
            (LEGACY, body)
        };
        #[cfg(native_calls)]
        if generation.as_ref().is_some_and(|binding| binding.direct)
            && super::direct::other_member(room).await.ok()? != user
        {
            return None;
        }
        if self.current_binding(attempt, room, user, device)? != generation {
            return None;
        }
        let recipients =
            std::collections::BTreeMap::from([(user.to_owned(), vec![device.to_owned().into()])]);
        let failures = self
            .client
            .send_encrypted_to_device(
                &kind.into(),
                recipients,
                Raw::from_json(serde_json::value::to_raw_value(&body).ok()?),
            )
            .await
            .ok()?;
        failures.is_empty().then_some(())
    }
}

#[test]
fn reject_unsigned_devices_changed_identities_and_mismatched_senders() {
    for level in [
        VerificationLevel::UnsignedDevice,
        VerificationLevel::VerificationViolation,
        VerificationLevel::MismatchedSender,
    ] {
        assert!(!trusted(&VerificationState::Unverified(level)));
    }
}

#[test]
fn legacy_event_is_bound_to_the_expected_device_and_room() {
    let mut event = json!({"type":LEGACY,"sender":"@peer:lab","content":{
        "room_id":"!test:lab","member":{"claimed_device_id":"B","id":uuid::Uuid::new_v4()},
        "session":{"application":"m.call","scope":"m.room","call_id":""},
        "keys":{"index":255,"key":Base64::<ruma::serde::base64::Standard>::new(vec![42;16]).encode()}
    }});
    let parse = |e: &Value| decode(e, "!test:lab", "@peer:lab", "B", None);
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

#[test]
fn sticky_key_requires_exact_membership_and_device() {
    let event = json!({"type":STABLE,"sender":"@peer:lab","content":{
        "room_id":"!test:lab","member_id":"join-b","member":{"claimed_device_id":"B"},
        "media_key":{"index":0,"key":Base64::<ruma::serde::base64::Standard>::new(vec![7;32]).encode()}
    }});
    let parse = |e: &Value, id: &str| decode(e, "!test:lab", "@peer:lab", "B", Some(id));
    assert!(parse(&event, "join-b").is_some());
    assert!(parse(&event, "join-a").is_none());
    assert!(decode(&event, "!test:lab", "@peer:lab", "B", None).is_none());
    for (path, value) in [
        ("/type", json!(LEGACY)),
        ("/sender", json!("@other:lab")),
        ("/content/room_id", json!("!old:lab")),
        ("/content/member/claimed_device_id", json!("C")),
        ("/content/media_key/index", json!(256)),
        ("/content/media_key/key", json!("AA")),
        (
            "/content/media_key/key",
            json!(Base64::<ruma::serde::base64::Standard>::new(vec![7; 16]).encode()),
        ),
    ] {
        let mut bad = event.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(parse(&bad, "join-b").is_none());
    }
}
