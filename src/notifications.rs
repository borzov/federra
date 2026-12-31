//! Matrix decides which events notify. Only the device decides what to display.
use super::*;
use matrix_sdk::{deserialized_responses::RawAnySyncOrStrippedTimelineEvent, sync::Notification};
use ruma::{
    api::client::push::{PusherIds, PusherInit, PusherKind},
    push::{HttpPusherData, PushFormat},
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize, uniffi::Enum)]
pub enum Delivery {
    #[default]
    Off,
    Hidden,
    Preview,
}

#[derive(Default, Serialize, Deserialize, uniffi::Record)]
pub struct NoticeSettings {
    pub delivery: Delivery,
    pub tag: String,
}

#[derive(uniffi::Record)]
pub struct Notice {
    pub event: String,
    pub room: String,
    pub title: String,
    pub body: String,
}

#[derive(uniffi::Enum)]
pub enum NoticeAction {
    Reply(String),
    Read,
    Mute,
}

impl NoticeAction {
    pub fn parse(id: &str, text: Option<String>) -> Option<Self> {
        match id {
            "reply" => text.filter(|s| !s.trim().is_empty()).map(Self::Reply),
            "read" => Some(Self::Read),
            "mute" => Some(Self::Mute),
            _ => None,
        }
    }
}

impl Session {
    pub(crate) fn require_notice_tag(&self, tag: &str) -> Result<(), ChatError> {
        let prefs = self.notice_settings()?;
        if !notice_matches(Some(tag.to_owned()), &prefs.tag, prefs.delivery) {
            return Err(ChatError::Notifications);
        }
        Ok(())
    }
}

#[uniffi::export]
impl Session {
    pub fn check_notice_target(&self, tag: String, room: String) -> Result<(), ChatError> {
        use ruma::api::client::membership::joined_rooms::v3::Request;
        self.require_notice_tag(&tag)?;
        let id = RoomId::parse(room).map_err(|_| ChatError::MissingRoom)?;
        let response = self
            .runtime
            .block_on(async {
                self.client
                    .send(Request::new())
                    .with_request_config(
                        matrix_sdk::config::RequestConfig::default()
                            .timeout(std::time::Duration::from_secs(8))
                            .disable_retry(),
                    )
                    .await
            })
            .map_err(|_| ChatError::Network)?;
        if !response.joined_rooms.contains(&id) {
            return Err(ChatError::MissingRoom);
        }
        Ok(())
    }

    pub fn apply_notice(
        &self,
        tag: &str,
        room: String,
        event: String,
        action: NoticeAction,
    ) -> Result<(), ChatError> {
        self.require_notice_tag(tag)?;
        let joined = self.joined(&room)?;
        let target = EventId::parse(&event).map_err(|_| ChatError::Send)?;
        let (original, _) = self
            .runtime
            .block_on(self.cached_events(&joined, &target))?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let message = post(original.event, me)
            .filter(|p| !p.mine && !p.undecrypted)
            .ok_or(ChatError::Send)?;
        match (action, message.thread_root) {
            (NoticeAction::Reply(text), root) => {
                if text.trim().is_empty() {
                    return Err(ChatError::Send);
                }
                if let Some(root) = root {
                    self.enqueue_thread(room, root, Some(event), text)?;
                } else {
                    self.enqueue_message(room, text, Some(event))?;
                }
                Ok(())
            }
            (NoticeAction::Read, Some(root)) => self.mark_thread_read(room, root, event),
            (NoticeAction::Read, None) => self.mark_read(room, event, ReadVisibility::Private),
            (NoticeAction::Mute, _) => self.set_alerts(room, Alerts::Silent),
        }
    }
}

#[derive(Default)]
pub(super) struct Inbox {
    seen: VecDeque<String>,
    pending: VecDeque<(ruma::OwnedUserId, Notice)>,
    blocked: std::collections::BTreeSet<ruma::OwnedUserId>,
}

fn line(s: &str) -> String {
    crate::security::sanitize_display_text(s)
        .chars()
        .take(140)
        .collect()
}

impl Inbox {
    pub(super) fn set_blocked(&mut self, blocked: std::collections::BTreeSet<ruma::OwnedUserId>) {
        self.pending.retain(|(sender, _)| !blocked.contains(sender));
        self.blocked = blocked;
    }

    pub(super) fn collect(
        &mut self,
        me: &UserId,
        room: &str,
        items: &[Notification],
        initial: bool,
        encrypted: Option<&[matrix_sdk::deserialized_responses::TimelineEvent]>,
    ) {
        for notification in items {
            let RawAnySyncOrStrippedTimelineEvent::Sync(raw) = &notification.event else {
                continue;
            };
            let Ok(event) = raw.deserialize() else {
                continue;
            };
            let id = event.event_id().to_string();
            if self.seen.contains(&id) {
                continue;
            }
            if self.seen.len() >= 512 {
                self.seen.pop_front();
            }
            self.seen.push_back(id);
            if initial
                || event.sender() == me
                || self.blocked.contains(event.sender())
                || !notification.actions.iter().any(|a| a.should_notify())
            {
                continue;
            }
            let sender = event.sender().to_owned();
            let Some(post) = post(event, me) else {
                continue;
            };
            self.pending.retain(|(_, n)| n.room != room);
            if self.pending.len() >= 32 {
                self.pending.pop_front();
            }
            // Raw notifications omit encryption metadata. Never show a body
            // from an encrypted room without its matching timeline event.
            let body = if let Some(events) = encrypted {
                events
                    .iter()
                    .find(|e| e.event_id().is_some_and(|id| id.as_str() == post.id))
                    .and_then(|event| edits::CachedEvent::read(event, true))
                    .and_then(|event| edits::Edits::default().cached(event, me))
                    .map(|item| line(&item.protection.preview(&item.preview_text())))
                    .unwrap_or_else(|| tr::new_message().into())
            } else {
                line(&post.preview_text())
            };
            self.pending.push_back((
                sender,
                Notice {
                    event: post.id,
                    room: room.to_owned(),
                    title: line(&post.sender),
                    body,
                },
            ));
        }
    }

    pub(super) fn take(&mut self, delivery: Delivery, active: Option<&str>) -> Vec<Notice> {
        self.pending
            .drain(..)
            .map(|(_, notice)| notice)
            .filter(|n| delivery != Delivery::Off && Some(n.room.as_str()) != active)
            .map(|mut n| {
                if delivery == Delivery::Hidden {
                    n.title = "Federra".into();
                    n.body = crate::tr::new_message().into();
                }
                n
            })
            .collect()
    }
}

const SETTINGS: &[u8] = b"org.element-native.notices.v1";
const VOIP: &[u8] = b"io.federra.voip.v1";
const PUSH: &[u8] = b"org.element-native.apns.v1";
static WRITE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn settings(client: &private::Records<'_>) -> Result<NoticeSettings, ChatError> {
    Ok(saved_settings(client).await?.unwrap_or_default())
}

async fn saved_settings(
    client: &private::Records<'_>,
) -> Result<Option<NoticeSettings>, ChatError> {
    client
        .read(SETTINGS)
        .await?
        .map(|data| serde_json::from_slice(&data).map_err(|_| ChatError::Storage))
        .transpose()
}

#[cfg(target_os = "macos")]
async fn mac_settings(client: &private::Records<'_>) -> Result<NoticeSettings, ChatError> {
    let _guard = WRITE.lock().await;
    if let Some(saved) = saved_settings(client).await? {
        return Ok(saved);
    }
    write_settings(
        client,
        NoticeSettings {
            delivery: Delivery::Hidden,
            tag: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
}

#[cfg(target_os = "macos")]
impl Session {
    pub fn mac_notice_settings(&self) -> Result<NoticeSettings, ChatError> {
        self.runtime
            .block_on(mac_settings(&self.records()))
            .inspect(|s| self.store.remember_delivery(s.delivery))
    }
}

async fn unregister(
    client: &private::Records<'_>,
    key: &[u8],
    keep: Option<&PusherIds>,
) -> Result<(), ChatError> {
    let Some(bytes) = client.read(key).await? else {
        return Ok(());
    };
    let old: PusherIds = serde_json::from_slice(&bytes).map_err(|_| ChatError::Storage)?;
    if keep.is_some_and(|ids| ids.app_id == old.app_id && ids.pushkey == old.pushkey) {
        return Ok(());
    }
    if let Err(error) = client.client.pusher().delete(old).await
        && !matches!(error, matrix_sdk::Error::Http(ref cause) if sync::rejected(cause))
    {
        return Err(ChatError::Network);
    }
    client
        .client
        .state_store()
        .remove_custom_value(key)
        .await
        .map_err(|_| ChatError::Storage)?;
    Ok(())
}

async fn configure(
    client: &private::Records<'_>,
    delivery: Delivery,
) -> Result<NoticeSettings, ChatError> {
    let _guard = WRITE.lock().await;
    let mut prefs = settings(client).await?;
    if delivery == Delivery::Off {
        unregister(client, VOIP, None).await?;
        unregister(client, PUSH, None).await?;
        prefs.tag.clear();
    } else if prefs.tag.is_empty() {
        prefs.tag = uuid::Uuid::new_v4().to_string();
    }
    prefs.delivery = delivery;
    write_settings(client, prefs).await
}

pub(super) async fn unregister_on_logout(client: &private::Records<'_>) -> Result<(), ChatError> {
    let _guard = WRITE.lock().await;
    unregister(client, VOIP, None).await?;
    unregister(client, PUSH, None).await
}

async fn write_settings(
    client: &private::Records<'_>,
    prefs: NoticeSettings,
) -> Result<NoticeSettings, ChatError> {
    let bytes = serde_json::to_vec(&prefs).map_err(|_| ChatError::Storage)?;
    client.write(SETTINGS, &bytes).await?;
    Ok(prefs)
}

fn valid_gateway(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|url| {
        url.scheme() == "https"
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/_matrix/push/v1/notify"
            && url.query().is_none()
            && url.fragment().is_none()
    })
}

async fn register(
    client: &private::Records<'_>,
    key: &[u8],
    gateway: String,
    app_id: String,
    token: String,
    tag: &str,
) -> Result<(), ChatError> {
    if !valid_gateway(&gateway)
        || app_id.is_empty()
        || app_id.len() > 64
        || token.is_empty()
        || token.len() > 512
    {
        return Err(ChatError::Notifications);
    }
    let _guard = WRITE.lock().await;
    let prefs = settings(client).await?;
    if prefs.delivery == Delivery::Off || tag.is_empty() || prefs.tag != tag {
        return Err(ChatError::Notifications);
    }
    let ids = PusherIds::new(token, app_id);
    unregister(client, key, Some(&ids)).await?;
    let mut data = HttpPusherData::new(gateway);
    data.format = Some(PushFormat::EventIdOnly);
    data.data.insert(
        "default_payload".into(),
        if key == VOIP {
            serde_json::json!({"element_device": tag, "aps": {}})
        } else {
            serde_json::json!({
                "element_device": tag,
                "aps": {
                    "alert": {"title": "Federra", "body": crate::tr::new_message()},
                    "category": "FEDERRA_MESSAGE",
                    "sound": "default"
                }
            })
        },
    );
    // Persist the delete key before sending, even if the server response is lost.
    let bytes = serde_json::to_vec(&ids).map_err(|_| ChatError::Storage)?;
    client.write(key, &bytes).await?;
    let pusher = PusherInit {
        ids,
        kind: PusherKind::Http(data),
        app_display_name: "Federra".into(),
        device_display_name: "iOS".into(),
        profile_tag: None,
        lang: crate::desktop_language().into(),
    };
    client
        .client
        .pusher()
        // All saved users on this phone share the APNs token.
        .set(pusher.into(), true)
        .await
        .map_err(|_| ChatError::Network)
}

#[uniffi::export]
impl Session {
    pub fn notification_keywords(&self) -> Result<Vec<String>, ChatError> {
        self.runtime.block_on(async {
            let settings = self.client.notification_settings().await;
            let mut words: Vec<String> = settings.enabled_keywords().await.into_iter().collect();
            words.sort();
            Ok(words)
        })
    }

    pub fn add_notification_keyword(&self, keyword: String) -> Result<Vec<String>, ChatError> {
        let word = keyword.trim().to_owned();
        if word.is_empty() || word.chars().count() > 120 {
            return Err(ChatError::Notifications);
        }
        self.runtime.block_on(async {
            let settings = self.client.notification_settings().await;
            settings
                .add_keyword(word)
                .await
                .map_err(|_| ChatError::Notifications)?;
            let mut words: Vec<String> = settings.enabled_keywords().await.into_iter().collect();
            words.sort();
            Ok(words)
        })
    }

    pub fn remove_notification_keyword(&self, keyword: String) -> Result<Vec<String>, ChatError> {
        let word = keyword.trim().to_owned();
        if word.is_empty() {
            return Err(ChatError::Notifications);
        }
        self.runtime.block_on(async {
            let settings = self.client.notification_settings().await;
            settings
                .remove_keyword(&word)
                .await
                .map_err(|_| ChatError::Notifications)?;
            let mut words: Vec<String> = settings.enabled_keywords().await.into_iter().collect();
            words.sort();
            Ok(words)
        })
    }

    pub fn notice_settings(&self) -> Result<NoticeSettings, ChatError> {
        self.runtime
            .block_on(settings(&self.records()))
            .inspect(|s| self.store.remember_delivery(s.delivery))
    }
    pub fn set_delivery(&self, delivery: Delivery) -> Result<NoticeSettings, ChatError> {
        self.runtime
            .block_on(configure(&self.records(), delivery))
            .inspect(|s| self.store.remember_delivery(s.delivery))
    }
    pub fn register_voip(
        &self,
        gateway: String,
        app_id: String,
        token: String,
        tag: String,
    ) -> Result<(), ChatError> {
        self.runtime.block_on(register(
            &self.records(),
            VOIP,
            gateway,
            app_id,
            token,
            &tag,
        ))
    }
    pub fn remove_voip(&self) -> Result<(), ChatError> {
        self.runtime.block_on(async {
            let _guard = WRITE.lock().await;
            unregister(&self.records(), VOIP, None).await
        })
    }
    pub fn register_apns(
        &self,
        gateway: String,
        app_id: String,
        token: String,
        tag: String,
    ) -> Result<(), ChatError> {
        self.runtime.block_on(register(
            &self.records(),
            PUSH,
            gateway,
            app_id,
            token,
            &tag,
        ))
    }
}

#[uniffi::export]
pub fn matrix_to_url(id: &str) -> Option<String> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || !matches!(trimmed.as_bytes().first(), Some(b'@' | b'#' | b'!'))
        || !(trimmed.contains(':')
            || trimmed.strip_prefix('!').is_some_and(|hash| {
                hash.len() == 43
                    && hash
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            }))
        || trimmed.chars().any(char::is_whitespace)
    {
        return None;
    }
    let mut encoded = String::with_capacity(trimmed.len() + 4);
    for b in trimmed.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b':' | b'@') {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{:02X}", b));
        }
    }
    Some(format!("https://matrix.to/#/{encoded}"))
}

/// Only resolve immutable room IDs. The UI also requires current membership.
#[uniffi::export]
pub fn linked_room(link: String) -> Option<String> {
    linked_target(&link).map(|(room, _)| room)
}

#[uniffi::export]
pub fn linked_event(link: String) -> Option<String> {
    linked_target(&link)?.1
}

pub fn linked_target(link: &str) -> Option<(String, Option<String>)> {
    use ruma::{MatrixToUri, MatrixUri, matrix_uri::MatrixId};
    let id = if let Ok(uri) = MatrixUri::parse(link) {
        if uri.action().is_some() {
            return None;
        }
        uri.id().clone()
    } else {
        MatrixToUri::parse(link).ok()?.id().clone()
    };
    match id {
        MatrixId::Room(room) => Some((room.to_string(), None)),
        MatrixId::Event(room, event) => RoomId::parse(room.as_str())
            .ok()
            .map(|id| (id.to_string(), Some(event.to_string()))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matrix_sdk::{sync::Notification, test_utils::mocks::MatrixMockServer};
    use ruma::{push::Action, serde::Raw, user_id};
    use serde_json::json;

    fn message(id: &str, sender: &str) -> Notification {
        with_content(
            id,
            sender,
            json!({"body":"private\ntext","msgtype":"m.text"}),
        )
    }

    fn with_content(id: &str, sender: &str, content: serde_json::Value) -> Notification {
        Notification {
            actions: vec![Action::Notify],
            event: Raw::<AnySyncTimelineEvent>::from_json_string(
                json!({
                    "sender":sender,"event_id":id,"origin_server_ts":123,"type":"m.room.message",
                    "content":content
                })
                .to_string(),
            )
            .unwrap()
            .into(),
        }
    }

    #[test]
    fn reply_previews_strip_fallback_before_flattening_and_keep_security_warnings() {
        use matrix_sdk::deserialized_responses::TimelineEvent;
        let me = user_id!("@me:host");
        let body = format!("> <@a:test> {}\n> quote\n\nОтвет", "x".repeat(180));
        let reply = with_content(
            "$reply",
            "@other:host",
            json!({
                "msgtype":"m.text", "body":body,
                "m.relates_to":{"m.in_reply_to":{"event_id":"$source"}}
            }),
        );
        let RawAnySyncOrStrippedTimelineEvent::Sync(raw) = &reply.event else {
            unreachable!()
        };
        let timeline = [TimelineEvent::from_plaintext(raw.clone())];
        let preview = |item: &Notification, events| {
            let mut inbox = Inbox::default();
            inbox.collect(me, "!room:host", std::slice::from_ref(item), false, events);
            inbox.take(Delivery::Preview, None).remove(0).body
        };
        assert_eq!(preview(&reply, None), "Ответ");
        assert_eq!(
            preview(&reply, Some(&timeline)),
            MessageProtection::PlainInEncryptedRoom.preview("Ответ")
        );
        let quote = with_content(
            "$plain",
            "@other:host",
            json!({"msgtype":"m.text", "body":body}),
        );
        assert_eq!(preview(&quote, None), line(&body));
        let mention = with_content(
            "$mention",
            "@other:host",
            json!({"msgtype":"m.text", "body":"[Анна](https://matrix.to/#/@a:test)давай"}),
        );
        assert_eq!(preview(&mention, None), "Анна давай");
    }

    #[test]
    fn blocking_drops_pending_and_future_notices() {
        let mut inbox = Inbox::default();
        let me = user_id!("@me:host");
        let sender = user_id!("@other:host");
        let send = |inbox: &mut Inbox, id| {
            inbox.collect(
                me,
                "!room:host",
                &[message(id, sender.as_str())],
                false,
                None,
            );
        };
        send(&mut inbox, "$pending");
        inbox.set_blocked([sender.to_owned()].into());
        assert!(inbox.take(Delivery::Hidden, None).is_empty());
        send(&mut inbox, "$blocked");
        assert!(inbox.take(Delivery::Preview, None).is_empty());
        inbox.set_blocked(Default::default());
        send(&mut inbox, "$visible");
        assert_eq!(inbox.take(Delivery::Preview, None)[0].event, "$visible");
    }

    #[test]
    fn suppresses_initial_sync_duplicates_own_messages_and_muted_events() {
        let mut inbox = Inbox::default();
        let me = user_id!("@me:host");
        let room = "!chat:host";
        let other = "@other:host";
        let mut muted = message("$silent", other);
        muted.actions.clear();
        inbox.collect(me, room, &[message("$old", other)], true, None);
        inbox.collect(
            me,
            room,
            &[message("$old", other), message("$mine", me.as_str()), muted],
            false,
            None,
        );
        assert!(inbox.take(Delivery::Preview, None).is_empty());
        inbox.collect(
            me,
            room,
            &[message("$a", other), message("$b", other)],
            false,
            None,
        );
        let batch = inbox.take(Delivery::Hidden, None);
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].body, crate::tr::new_message());
        assert_eq!(batch[0].title, "Federra");
        assert_eq!(batch[0].room, room);
        assert_eq!(batch[0].event, "$b");
        inbox.collect(me, room, &[message("$b", other)], false, None);
        assert!(inbox.take(Delivery::Preview, None).is_empty());
        inbox.collect(me, room, &[message("$c", other)], false, None);
        assert!(inbox.take(Delivery::Preview, Some(room)).is_empty());
        inbox.collect(me, room, &[message("$d", other)], false, None);
        assert!(inbox.take(Delivery::Off, None).is_empty());
        assert!(inbox.take(Delivery::Preview, None).is_empty());
        inbox.collect(me, room, &[message("$e", other)], false, None);
        let preview = inbox.take(Delivery::Preview, None);
        assert_eq!(preview[0].body, "private text");
        inbox.collect(me, room, &[message("$missing", other)], false, Some(&[]));
        assert_eq!(
            inbox.take(Delivery::Preview, None)[0].body,
            crate::tr::new_message()
        );
        assert_eq!(preview[0].title, other);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_defaults_are_private_and_never_override_a_choice() {
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            let sdk = server.client_builder().build().await;
            let dir = tempfile::tempdir().unwrap();
            let entry = keyring::Entry::new_with_credential(Box::new(
                keyring::mock::MockCredential::default(),
            ));
            let store = store::Store::lock(dir.path().into(), entry).unwrap();
            let client = private::Records {
                client: &sdk,
                store: &store,
            };
            let legacy = br#"{"delivery":"Hidden","tag":"marker-018","unknown":"keep"}"#;
            sdk.state_store()
                .set_custom_value(SETTINGS, legacy.to_vec())
                .await
                .unwrap();
            assert_eq!(client.read(SETTINGS).await.unwrap().unwrap(), legacy);
            let migrated = sdk
                .state_store()
                .get_custom_value(SETTINGS)
                .await
                .unwrap()
                .unwrap();
            assert!(!migrated.windows(10).any(|s| s == b"marker-018"));
            assert_eq!(client.read(SETTINGS).await.unwrap().unwrap(), legacy);
            sdk.state_store()
                .remove_custom_value(SETTINGS)
                .await
                .unwrap();
            let guard = store.record_lock.lock().await;
            assert!(
                tokio::time::timeout(std::time::Duration::from_millis(10), client.read(SETTINGS))
                    .await
                    .is_err()
            );
            drop(guard);
            let first = mac_settings(&client).await.unwrap();
            assert_eq!(first.delivery, Delivery::Hidden);
            assert!(!first.tag.is_empty());
            assert_eq!(mac_settings(&client).await.unwrap().tag, first.tag);
            for mode in [Delivery::Preview, Delivery::Off] {
                configure(&client, mode).await.unwrap();
                assert_eq!(mac_settings(&client).await.unwrap().delivery, mode);
            }
        });
    }

    #[test]
    fn rejects_credentials_and_insecure_push_endpoints() {
        for url in [
            "http://push.example.org/_matrix/push/v1/notify",
            "https://user:pass@push.example.org/_matrix/push/v1/notify",
            "https://push.example.org/other",
            "https://push.example.org/_matrix/push/v1/notify?key=value",
        ] {
            assert!(!valid_gateway(url));
        }
    }

    #[test]
    fn apns_registers_only_ids_rotates_and_rejects_stale_callbacks() {
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            let sdk = server.client_builder().build().await;
            let dir = tempfile::tempdir().unwrap();
            let entry = keyring::Entry::new_with_credential(Box::new(
                keyring::mock::MockCredential::default(),
            ));
            let store = store::Store::lock(dir.path().into(), entry).unwrap();
            let client = private::Records {
                client: &sdk,
                store: &store,
            };
            let gateway = "https://push.example.org/_matrix/push/v1/notify";
            let app = "org.example.dev";
            assert_eq!(settings(&client).await.unwrap().delivery, Delivery::Off);
            let config = configure(&client, Delivery::Hidden).await.unwrap();
            let push = |token: &str| {
                register(
                    &client, PUSH,
                    gateway.into(),
                    app.into(),
                    token.to_owned(),
                    &config.tag,
                )
            };
            let voip = "org.example.dev.voip";
            server.mock_set_pusher().body_matches_partial_json(json!({
                "kind":"http","app_id":voip,"pushkey":"Y2FsbA==",
                "data":{"format":"event_id_only","default_payload":{"element_device":config.tag}}
            })).ok().expect(1).mount().await;
            register(&client,VOIP,gateway.into(),voip.into(),"Y2FsbA==".into(),&config.tag).await.unwrap();
            server.mock_set_pusher().body_matches_partial_json(json!({
                "kind":null,"app_id":voip,"pushkey":"Y2FsbA=="
            })).ok().expect(1).mount().await;
            for token in ["dGVzdA==", "bmV3"] {
                server
                    .mock_set_pusher()
                    .body_matches_partial_json(json!({
                        "kind": "http", "app_id": app, "pushkey": token, "append":true,
                        "lang": crate::desktop_language(),
                        "data": {
                            "url": gateway, "format": "event_id_only",
                            "default_payload": {
                                "element_device": config.tag,
                                "aps": {"alert":{"body":crate::tr::new_message()}, "category":"FEDERRA_MESSAGE"}
                            }
                        }
                    }))
                    .ok()
                    .expect(1)
                    .mount()
                    .await;
                push(token).await.unwrap();
                server
                    .mock_set_pusher()
                    .body_matches_partial_json(json!({
                        "kind":null,"app_id":app,"pushkey":token
                    }))
                    .ok()
                    .expect(1)
                    .mount()
                    .await;
            }
            configure(&client, Delivery::Off).await.unwrap();
            let next = configure(&client, Delivery::Hidden).await.unwrap();
            assert_ne!(config.tag, next.tag);
            assert!(push("dGVzdA==").await.is_err());
            server.verify_and_reset().await;
        });
    }

    #[test]
    fn a_failed_removal_keeps_the_key_for_a_retry() {
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            let sdk = server.client_builder().build().await;
            let dir = tempfile::tempdir().unwrap();
            let entry = keyring::Entry::new_with_credential(Box::new(
                keyring::mock::MockCredential::default(),
            ));
            let store = store::Store::lock(dir.path().into(), entry).unwrap();
            let client = private::Records {
                client: &sdk,
                store: &store,
            };
            let config = configure(&client, Delivery::Hidden).await.unwrap();
            server.mock_set_pusher().ok().expect(1).mount().await;
            register(
                &client,
                PUSH,
                "https://push.example.org/_matrix/push/v1/notify".into(),
                "org.example.dev".into(),
                "dGVzdA==".into(),
                &config.tag,
            )
            .await
            .unwrap();
            server.verify_and_reset().await;
            server
                .mock_set_pusher()
                .error_unrecognized()
                .expect(1)
                .mount()
                .await;
            assert!(configure(&client, Delivery::Off).await.is_err());
            assert_eq!(settings(&client).await.unwrap().tag, config.tag);
            server.verify_and_reset().await;
            server
                .mock_set_pusher()
                .body_matches_partial_json(json!({"kind":null,"pushkey":"dGVzdA=="}))
                .ok()
                .expect(1)
                .mount()
                .await;
            unregister_on_logout(&client).await.unwrap();
            let resumed = settings(&client).await.unwrap();
            assert_eq!(resumed.tag, config.tag);
            assert_eq!(resumed.delivery, Delivery::Hidden);
            server.verify_and_reset().await;
        });
    }
}

#[test]
fn room_links_never_turn_into_a_join_or_external_redirect() {
    for room in [
        "!room:example.org",
        "!Fk_A8UUEIPZlnjZT-puCTmPMPukw-Y5emVrvx-jK7HU",
    ] {
        assert_eq!(
            linked_room(matrix_to_url(room).unwrap()).as_deref(),
            Some(room)
        );
    }
    assert!(matrix_to_url("!bad id").is_none());
    for uri in [
        "matrix:roomid/abc:server/e/event",
        "https://matrix.to/#/!abc:server/$event",
    ] {
        assert_eq!(
            linked_target(uri),
            Some(("!abc:server".into(), Some("$event".into())))
        );
    }
    for uri in [
        "matrix:roomid/abc:server",
        "https://matrix.to/#/!abc:server/$event",
    ] {
        assert_eq!(linked_room(uri.into()).as_deref(), Some("!abc:server"));
    }
    for uri in [
        "matrix:u/alice:server",
        "https://matrix.to.example/#/!abc:server",
        "matrix:r/public:server",
        "javascript:bad",
        "matrix:roomid/abc:server?action=join",
    ] {
        assert!(linked_room(uri.into()).is_none());
    }
}

#[uniffi::export]
pub fn notice_matches(tag: Option<String>, active: &str, delivery: Delivery) -> bool {
    tag.is_none_or(|tag| !tag.is_empty() && tag == active && delivery != Delivery::Off)
}

#[test]
fn route_is_account_scoped() {
    assert!(notice_matches(None, "", Delivery::Off));
    assert!(notice_matches(Some("a".into()), "a", Delivery::Hidden));
    assert!(!notice_matches(Some("".into()), "", Delivery::Preview));
    assert!(!notice_matches(Some("a".into()), "a", Delivery::Off));
    assert!(!notice_matches(Some("b".into()), "a", Delivery::Preview));
}

pub fn protected_delivery(mode: Delivery, locked: bool) -> Delivery {
    if locked && mode != Delivery::Off {
        Delivery::Hidden
    } else {
        mode
    }
}

#[test]
fn lock_preserves_off_and_hides_previews() {
    assert_eq!(protected_delivery(Delivery::Off, true), Delivery::Off);
    assert_eq!(
        protected_delivery(Delivery::Preview, true),
        Delivery::Hidden
    );
    assert_eq!(
        protected_delivery(Delivery::Preview, false),
        Delivery::Preview
    );
}
