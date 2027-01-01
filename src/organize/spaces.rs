use super::*;
use matrix_sdk::{RoomState, deserialized_responses::RawAnySyncOrStrippedState};
use ruma::{
    MatrixToUri, MatrixUri, OwnedRoomOrAliasId, OwnedServerName, RoomOrAliasId, ServerName,
    api::{
        client::{
            room::{
                Visibility,
                create_room::{
                    RoomPowerLevelsContentOverride,
                    v3::{CreationContent, Request, RoomPreset},
                },
            },
            space::get_hierarchy,
        },
        error::RetryAfter,
    },
    directory::RoomTypeFilter,
    events::{
        InitialStateEvent,
        room::{
            encryption::RoomEncryptionEventContent,
            join_rules::{JoinRule, RoomJoinRulesEventContent},
        },
    },
    matrix_uri::{MatrixId, UriAction},
    room::RoomType,
    serde::Raw,
};
use std::collections::BTreeMap;

use serde_json::{Value, json};

impl Session {
    pub(crate) fn space(&self, id: &str) -> Result<Room, ChatError> {
        let room = self.joined(id)?;
        if !room.is_space() {
            return Err(ChatError::MissingRoom);
        }
        Ok(room)
    }
    pub(super) async fn integrations(&self, id: String) -> Result<Management, ChatError> {
        use Manage::*;
        let r = self.joined(&id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let pl = r.power_levels().await.map_err(denied)?;
        let mut p = Management::new(crate::tr::bridges_and_widgets());
        let edit = pl.user_can_send_state(me, StateEventType::from(WIDGET));
        if edit {
            p.row(crate::tr::add_widget(), AddWidget { id: id.clone() })
                .ask("https://…")
                .confirm(crate::tr::widget_link_warning());
        }
        if pl.user_can_invite(me) {
            p.row(crate::tr::invite_bridge_bot(), Invite { id: id.clone() })
                .ask(crate::tr::bot_server())
                .confirm(crate::tr::the_bot_can_read_and_relay_messages());
        }
        for kind in ["m.bridge", "uk.half-shot.bridge", WIDGET] {
            for event in r
                .get_state_events(StateEventType::from(kind))
                .await
                .map_err(denied)?
            {
                let RawAnySyncOrStrippedState::Sync(raw) = event else {
                    continue;
                };
                let Ok(Some(c)) = raw.get_field::<Value>("content") else {
                    continue;
                };
                let Ok(Some(key)) = raw.get_field::<String>("state_key") else {
                    continue;
                };
                if !c.as_object().is_some_and(|o| !o.is_empty()) {
                    continue;
                }
                if kind != WIDGET {
                    p.row(
                        crate::tr::bridge(
                            c["protocol"]["displayname"].as_str().unwrap_or(&key),
                            c["channel"]["displayname"].as_str().unwrap_or(""),
                        ),
                        Info,
                    );
                    continue;
                }
                let title = c["name"].as_str().unwrap_or(&key);
                if let Ok(url) = widget_link(c["url"].as_str().unwrap_or_default()) {
                    p.row(
                        format!("{} · {}", title, url.host_str().unwrap_or_default()),
                        External {
                            url: url.to_string(),
                        },
                    )
                    .confirm(crate::tr::open_in_external_browser_url(&url));
                } else {
                    p.row(crate::tr::title_unsupported_link(&title), Info);
                }
                if edit {
                    p.row(
                        crate::tr::remove_widget(),
                        RemoveWidget {
                            id: id.clone(),
                            key: key.clone(),
                        },
                    )
                    .confirm(crate::tr::remove_widget_confirmation(&title, &key));
                }
            }
        }
        if p.rows.is_empty() {
            p.row(crate::tr::no_integrations_connected(), Info);
        }
        Ok(p)
    }
}

#[derive(Clone, uniffi::Record)]
pub struct SpaceInfo {
    pub access: String,
    pub member_count: u64,
    pub has_avatar: bool,
}

#[uniffi::export]
impl Session {
    pub fn room_access(&self, id: &str) -> Option<String> {
        Some(self.joined(id).ok()?.join_rule()?.as_str().to_owned())
    }

    pub fn space_inviter(&self, id: &str) -> Option<String> {
        let room = self.room(id).ok()?;
        if room.state() != RoomState::Invited || !room.is_space() {
            return None;
        }
        self.runtime.block_on(inviter(&room))
    }

    /// Local state only. Listing joined spaces must not fetch their hierarchies.
    pub fn space_info(&self, id: &str) -> Option<SpaceInfo> {
        let Ok(room) = self.space(id) else {
            return self.preview_art(id).map(|(info, _)| info);
        };
        let mut member_count = room.joined_members_count();
        if member_count == 0
            && let Some(feed) = self.feed.get()
        {
            member_count = feed
                .room_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(id, false)
                .map_or(0, |meta| meta.space_members);
        }
        Some(SpaceInfo {
            access: room.join_rule()?.as_str().to_owned(),
            member_count,
            has_avatar: room.avatar_url().is_some(),
        })
    }
}

async fn inviter(room: &Room) -> Option<String> {
    let invite = room.invite_details().await.ok()?;
    let id = invite.inviter_id.to_string();
    let name = invite
        .inviter
        .map(|m| crate::security::sanitize_display_text(m.name()));
    Some(match name {
        Some(name) if !name.is_empty() && name != id => format!("{name} · {id}"),
        _ => id,
    })
}

fn supports_restricted(version: &ruma::RoomVersionId) -> bool {
    version
        .rules()
        .is_some_and(|r| r.authorization.restricted_join_rule)
}

fn chat_default(version: Option<&ruma::RoomVersionId>) -> &'static str {
    if version.is_some_and(supports_restricted) {
        "restricted"
    } else {
        "invite"
    }
}

#[derive(Clone, Default, uniffi::Record)]
pub struct SpaceCard {
    pub id: String,
    pub address: String,
    pub topic: String,
    pub access: String,
    pub membership: String,
    pub link: String,
    pub is_space: bool,
    pub can_edit: bool,
    pub can_invite: bool,
    pub can_publish: bool,
    pub syncing: bool,
    pub listed: Option<bool>,
    pub via: Vec<String>,
    pub is_empty: bool,
    pub member_count: u64,
    pub inviter: Option<String>,
    pub role: String,
    pub last_admin: bool,
}

pub(super) fn failure(error: impl Into<matrix_sdk::Error>) -> ChatError {
    let error = error.into();
    if error
        .as_client_api_error()
        .is_some_and(|error| error.status_code.is_server_error())
    {
        return ChatError::Network;
    }
    match error.client_api_error_kind() {
        Some(ErrorKind::Forbidden) => ChatError::JoinForbidden,
        Some(ErrorKind::NotFound) => ChatError::MissingRoom,
        Some(ErrorKind::RoomInUse) => ChatError::SpaceAliasTaken,
        Some(ErrorKind::LimitExceeded(data)) => {
            let wait = match data.retry_after {
                Some(RetryAfter::Delay(d)) => d,
                Some(RetryAfter::DateTime(t)) => t
                    .duration_since(std::time::SystemTime::now())
                    .unwrap_or_default(),
                None => Duration::from_secs(5),
            };
            ChatError::SpaceRateLimited {
                seconds: wait
                    .as_secs()
                    .saturating_add(u64::from(wait.subsec_nanos() > 0))
                    .max(1),
            }
        }
        Some(_) => ChatError::Membership,
        None => ChatError::Network,
    }
}

pub(super) fn uncertain_write(error: ChatError) -> ChatError {
    match error {
        ChatError::Network => ChatError::SpaceUncertain,
        other => other,
    }
}

fn parse_space_address(
    value: &str,
    via: Vec<String>,
) -> Result<(OwnedRoomOrAliasId, Vec<OwnedServerName>), ChatError> {
    let value = value.trim();
    let mut servers = via
        .into_iter()
        .map(|s| ServerName::parse(s).map_err(|_| ChatError::Address))
        .collect::<Result<Vec<_>, _>>()?;
    let (id, routes) = if let Ok(uri) = MatrixToUri::parse(value) {
        (uri.id().clone(), uri.via().to_vec())
    } else if let Ok(uri) = MatrixUri::parse(value) {
        if !matches!(uri.action(), None | Some(UriAction::Join)) {
            return Err(ChatError::Address);
        }
        (uri.id().clone(), uri.via().to_vec())
    } else {
        return Ok((
            RoomOrAliasId::parse(value).map_err(|_| ChatError::Address)?,
            servers,
        ));
    };
    for server in routes {
        if !servers.contains(&server) {
            servers.push(server);
        }
    }
    match id {
        MatrixId::Room(id) => Ok((id.into(), servers)),
        MatrixId::RoomAlias(alias) => Ok((alias.into(), servers)),
        _ => Err(ChatError::Address),
    }
}

#[uniffi::export]
pub fn preview_link(link: String) -> Option<Manage> {
    Manage::preview_link(&link)
}

impl Manage {
    /// A room URI can open a preview, never submit a membership request.
    pub fn preview_link(url: &str) -> Option<Self> {
        if !url.starts_with("matrix:") && !url.starts_with("https://matrix.to/") {
            return None;
        }
        let (address, via) = parse_space_address(url, vec![]).ok()?;
        Some(Self::PreviewSpace {
            address: address.to_string(),
            via: via.into_iter().map(String::from).collect(),
        })
    }
}

fn space_request(
    title: &str,
    public: bool,
    topic: &str,
    alias: &str,
) -> Result<Request, ChatError> {
    let alias = alias.trim();
    if (!public && !alias.is_empty())
        || alias.len() > 32
        || !alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || topic.chars().count() > 4096
    {
        return Err(ChatError::Address);
    }
    let mut req = Request::new();
    req.name = Some(name(title)?.into());
    req.topic = (!topic.trim().is_empty()).then(|| topic.trim().into());
    req.room_alias_name = (!alias.is_empty()).then(|| alias.into());
    let mut content = CreationContent::new();
    content.room_type = Some(RoomType::Space);
    req.creation_content = Some(Raw::new(&content).map_err(denied)?);
    req.preset = Some(if public {
        RoomPreset::PublicChat
    } else {
        RoomPreset::PrivateChat
    });
    let mut power = RoomPowerLevelsContentOverride::new();
    power.events_default = Some(100.into());
    power.invite = Some(if public { 0.into() } else { 50.into() });
    req.power_level_content_override = Some(Raw::new(&power).map_err(denied)?);
    Ok(req)
}

fn open_chat(id: String) -> Management {
    let mut page = Management::new(tr::open_chat());
    page.row(tr::open_chat(), Manage::Open { id });
    page
}

impl Session {
    pub(super) async fn new_space(
        &self,
        parent: Option<String>,
        title: &str,
        public: bool,
        topic: &str,
        alias: &str,
    ) -> Result<Management, ChatError> {
        self.create_child(parent, space_request(title, public, topic, alias)?, true)
            .await
    }

    pub(super) async fn new_space_chat(
        &self,
        parent: String,
        title: &str,
        access: &str,
    ) -> Result<Management, ChatError> {
        let mut req = Request::new();
        req.name = Some(name(title)?.to_owned());
        req.preset = Some(match access {
            "public" => RoomPreset::PublicChat,
            "invite" => RoomPreset::PrivateChat,
            "restricted" => {
                let space = self.space(&parent)?;
                let version = space
                    .version()
                    .filter(supports_restricted)
                    .ok_or(ChatError::Membership)?;
                req.room_version = Some(version);
                let rule = super::options::update_space(
                    JoinRule::Invite,
                    space.room_id().to_owned(),
                    true,
                )?;
                req.initial_state.push(
                    InitialStateEvent::with_empty_state_key(RoomJoinRulesEventContent::new(rule))
                        .to_raw_any(),
                );
                RoomPreset::PrivateChat
            }
            _ => return Err(ChatError::Address),
        });
        if access != "public" {
            req.initial_state.push(
                InitialStateEvent::with_empty_state_key(
                    RoomEncryptionEventContent::with_recommended_defaults(),
                )
                .to_raw_any(),
            );
        }
        self.create_child(Some(parent), req, false).await
    }

    async fn create_child(
        &self,
        parent: Option<String>,
        mut req: Request,
        is_space: bool,
    ) -> Result<Management, ChatError> {
        if let Some(id) = &parent {
            let space = self.space(id)?;
            self.editable(id, StateEventType::SpaceChild).await?;
            let home = self
                .client
                .user_id()
                .ok_or(ChatError::Login)?
                .server_name()
                .to_owned();
            req.initial_state.push(
                InitialStateEvent::new(
                    space.room_id().to_owned(),
                    ruma::events::space::parent::SpaceParentEventContent::new(vec![home]),
                )
                .to_raw_any(),
            );
        }
        let title = req.name.clone().unwrap_or_default();
        let room = self
            .client
            .create_room(req)
            .await
            .map_err(failure)
            .map_err(uncertain_write)?;
        let child = room.room_id().to_string();
        if let Some(id) = parent
            && let Err(error) = self.link_room(&id, &child, true).await
        {
            return Ok(partial_link(title, id, child, error));
        }
        if !is_space {
            return Ok(open_chat(child));
        }
        Ok(self
            .space_card(&child)
            .await
            .unwrap_or_else(|_| Self::sync_page(child, title)))
    }

    fn sync_page(id: String, title: String) -> Management {
        let mut page = Management::new(title);
        page.space = Some(SpaceCard {
            id: id.clone(),
            syncing: true,
            is_space: true,
            membership: "join".into(),
            ..Default::default()
        });
        page.row(tr::space_sync(), Manage::Info);
        page.row(tr::refresh(), Manage::SpaceCard { id });
        page
    }

    async fn links(room: &Room) -> Result<BTreeMap<String, Vec<String>>, ChatError> {
        let mut children = BTreeMap::new();
        for state in room
            .get_state_events(StateEventType::SpaceChild)
            .await
            .map_err(denied)?
        {
            let RawAnySyncOrStrippedState::Sync(raw) = state else {
                continue;
            };
            let Ok(Some(content)) = raw.get_field::<Value>("content") else {
                continue;
            };
            let Ok(Some(key)) = raw.get_field::<String>("state_key") else {
                continue;
            };
            let via = routes(&content);
            if !via.is_empty() {
                children.insert(key, via);
            }
        }
        Ok(children)
    }

    async fn descendants(&self, root: Room, spaces: bool) -> Result<BTreeSet<String>, ChatError> {
        let mut seen = BTreeSet::from([root.room_id().to_string()]);
        let mut queue = vec![root];
        let mut rooms = BTreeSet::new();
        while let Some(space) = queue.pop() {
            for child in Self::links(&space).await?.into_keys() {
                if !seen.insert(child.clone()) {
                    continue;
                }
                let Ok(room) = self.joined(&child) else {
                    continue;
                };
                if room.is_space() == spaces {
                    rooms.insert(child);
                }
                if room.is_space() {
                    queue.push(room);
                }
            }
        }
        Ok(rooms)
    }

    pub fn local_space_rooms(&self, id: &str) -> Result<BTreeSet<String>, ChatError> {
        self.runtime
            .block_on(self.descendants(self.space(id)?, false))
    }

    pub(super) async fn link_room(
        &self,
        id: &str,
        child: &str,
        add: bool,
    ) -> Result<(), ChatError> {
        self.space(id)?;
        let parent = self.editable(id, StateEventType::SpaceChild).await?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let content = if add {
            let room = self.joined(child)?;
            if id == child
                || room.direct_targets_length() > 0
                || (room.is_space() && self.descendants(room, true).await?.contains(id))
            {
                return Err(ChatError::Membership);
            }
            if Self::links(&parent).await?.contains_key(child) {
                return Ok(());
            }
            json!({"via":[me.server_name()]})
        } else {
            json!({})
        };
        parent
            .send_state_event_raw("m.space.child", child, content)
            .await
            .map_err(failure)
            .map_err(uncertain_write)?;
        Ok(())
    }

    pub(super) async fn space_candidates(
        &self,
        id: &str,
        chats: &[Chat],
        sub: bool,
    ) -> Result<Management, ChatError> {
        let room = self.space(id)?;
        self.editable(id, StateEventType::SpaceChild).await?;
        let active = Self::links(&room).await?;
        let mut page = Management::new(if sub {
            tr::space_sub()
        } else {
            tr::space_existing()
        });
        if sub {
            for public in [false, true] {
                page.row(
                    if public {
                        tr::create_public_space()
                    } else {
                        tr::create_private_space()
                    },
                    Manage::NewSpace {
                        parent: Some(id.to_string()),
                        public,
                        topic: String::new(),
                        alias: String::new(),
                    },
                );
            }
        }
        page.row(tr::space_keep_access(), Manage::Info);
        for chat in chats.iter().filter(|c| {
            !c.invited && !c.direct && c.space == sub && c.id != id && !active.contains_key(&c.id)
        }) {
            let room = self.joined(&chat.id)?;
            let rule = room.join_rule().unwrap_or(JoinRule::Invite);
            if sub && self.descendants(room, true).await?.contains(id) {
                continue;
            }
            page.row(
                format!("{} · {}", chat.title, rule_label(rule.as_str())),
                Manage::Link {
                    id: id.into(),
                    child: chat.id.clone(),
                    add: true,
                },
            )
            .confirm(format!(
                "{}\n{}",
                tr::space_share_confirmation(&chat.id, id),
                tr::space_keep_access()
            ));
        }
        if page.rows.len() == 1 {
            page.row(tr::no_accessible_chats(), Manage::Info);
        }
        Ok(page)
    }
}

fn unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(super) fn partial_link(
    title: String,
    id: String,
    child: String,
    error: ChatError,
) -> Management {
    let mut page = Management::new(title);
    let action = match error {
        ChatError::SpaceUncertain => Manage::RetryLink {
            id,
            child,
            retry_at: 0,
        },
        ChatError::SpaceRateLimited { seconds } => Manage::RetryLink {
            id,
            child,
            // Round up the partial second so the write never precedes Retry-After.
            retry_at: unix_seconds().saturating_add(seconds).saturating_add(1),
        },
        _ => Manage::Link {
            id,
            child,
            add: true,
        },
    };
    let label = if let Manage::RetryLink { child, .. } = &action {
        format!("{child} · {error} · {}", tr::retry())
    } else {
        format!("{error} · {}", tr::space_link_failed())
    };
    page.row(label, action);
    page
}

pub(super) async fn linked_on_server(
    client: &Client,
    id: &str,
    child: &str,
    retry_at: u64,
) -> Result<bool, ChatError> {
    let seconds = retry_at.saturating_sub(unix_seconds());
    if seconds > 0 {
        return Err(ChatError::SpaceRateLimited { seconds });
    }
    let request = ruma::api::client::state::get_state_event_for_key::v3::Request::new(
        RoomId::parse(id).map_err(|_| ChatError::Address)?,
        StateEventType::SpaceChild,
        RoomId::parse(child)
            .map_err(|_| ChatError::Address)?
            .to_string(),
    );
    match client.send(request).await {
        Ok(response) => {
            let value: Value = serde_json::from_str(response.event_or_content.get())
                .map_err(|_| ChatError::Network)?;
            if !value.is_object() || (value.get("via").is_some() && !value["via"].is_array()) {
                return Err(ChatError::Network);
            }
            Ok(value["via"].as_array().is_some_and(|via| !via.is_empty()))
        }
        Err(e) if matches!(e.client_api_error_kind(), Some(ErrorKind::NotFound)) => Ok(false),
        Err(e) => Err(failure(e)),
    }
}

fn routes(content: &Value) -> Vec<String> {
    content["via"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| ServerName::parse(*s).is_ok())
        .map(str::to_owned)
        .collect()
}

fn membership(room: Option<Room>) -> String {
    match room.map(|r| r.state()) {
        Some(RoomState::Joined) => "join",
        Some(RoomState::Invited) => "invite",
        Some(RoomState::Knocked) => "knock",
        Some(RoomState::Banned) => "ban",
        _ => "leave",
    }
    .into()
}

impl Session {
    pub(crate) fn preview_art(&self, id: &str) -> Option<(SpaceInfo, ruma::OwnedMxcUri)> {
        let feed = self.feed.get()?;
        let cache = feed.room_cache.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .space_art
            .iter()
            .find(|(key, _, _)| key == id)
            .map(|(_, info, uri)| (info.clone(), uri.clone()))
    }

    fn remember_art(
        &self,
        id: &str,
        access: &str,
        member_count: u64,
        avatar: Option<ruma::OwnedMxcUri>,
    ) {
        let Some(feed) = self.feed.get() else { return };
        let mut cache = feed.room_cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.remember_space_art(id, access, member_count, avatar);
    }

    pub(super) async fn search_spaces(
        &self,
        server: String,
        query: String,
        next: Option<String>,
    ) -> Result<Management, ChatError> {
        let home = self.client.user_id().ok_or(ChatError::Login)?.server_name();
        let server = if server.trim().is_empty() {
            home.to_owned()
        } else {
            ServerName::parse(server.trim()).map_err(|_| ChatError::ServerAddress)?
        };
        let request = |filter_by_type: bool| {
            let mut req = get_public_rooms_filtered::v3::Request::new();
            if server.as_str() != home.as_str() {
                req.server = Some(server.clone());
            }
            req.filter.generic_search_term =
                (!query.trim().is_empty()).then(|| query.trim().to_owned());
            if filter_by_type {
                req.filter.room_types = vec![RoomTypeFilter::Space];
            }
            req.limit = Some(40u32.into());
            req.since = next.clone();
            req
        };
        let mut filtered = false;
        let result = match self.client.public_rooms_filtered(request(true)).await {
            Ok(page) => page,
            Err(error)
                if matches!(
                    error.client_api_error_kind(),
                    Some(ErrorKind::InvalidParam | ErrorKind::Unrecognized | ErrorKind::BadJson)
                ) =>
            {
                filtered = true;
                self.client
                    .public_rooms_filtered(request(false))
                    .await
                    .map_err(failure)?
            }
            Err(error) => return Err(failure(error)),
        };
        let mut page = Management::new(format!("{} · {server}", tr::space_find()));
        let mut seen = BTreeSet::new();
        for item in result.chunk {
            if item.room_type != Some(RoomType::Space) {
                filtered = true;
                continue;
            }
            if !seen.insert(item.room_id.clone()) {
                continue;
            }
            let id = item.room_id.to_string();
            let display = item.name.unwrap_or_else(|| id.clone());
            let access = item.join_rule.to_string();
            self.remember_art(
                &id,
                &access,
                item.num_joined_members.into(),
                item.avatar_url,
            );
            page.row(
                format!(
                    "{display} · {}",
                    crate::localize::members(item.num_joined_members.into())
                ),
                Manage::SpaceItem {
                    id,
                    via: vec![server.to_string()],
                    is_space: true,
                    access,
                    membership: membership(self.client.get_room(&item.room_id)),
                    title: display,
                    member_count: item.num_joined_members.into(),
                },
            );
        }
        if page.rows.is_empty() {
            page.row(tr::no_rooms_found(), Manage::Info);
        }
        if filtered {
            page.row(tr::space_filtered(), Manage::SpaceFiltered);
        }
        if result.next_batch.is_some() && result.next_batch != next {
            page.row(
                tr::next(),
                Manage::SearchSpaces {
                    server: server.to_string(),
                    query,
                    next: result.next_batch,
                },
            );
        }
        Ok(page)
    }

    pub(super) async fn preview_space(
        &self,
        address: &str,
        via: Vec<String>,
    ) -> Result<Management, ChatError> {
        let (target, mut servers) = parse_space_address(address, via)?;
        let id = match <&RoomId>::try_from(&*target) {
            Ok(id) => id.to_owned(),
            Err(alias) => {
                let resolved = self
                    .client
                    .resolve_room_alias(alias)
                    .await
                    .map_err(failure)?;
                for s in resolved.servers {
                    if !servers.contains(&s) {
                        servers.push(s);
                    }
                }
                resolved.room_id
            }
        };
        if let Ok(room) = self.joined(id.as_str()) {
            return if room.is_space() {
                self.space_card(id.as_str()).await
            } else {
                Ok(open_chat(id.to_string()))
            };
        }
        // Some homeservers lack room summaries and omit unlisted spaces from the directory.
        let local = self.client.get_room(&id);
        let state = membership(local.clone());
        let (title, topic, alias, kind, access, member_count, invited_by, avatar) =
            if let Some(room) = local.filter(|r| r.state() == RoomState::Invited) {
                // Private invitations may have only stripped state and no accessible hierarchy.
                (
                    room.name(),
                    room.topic(),
                    room.canonical_alias(),
                    room.room_type(),
                    room.join_rule()
                        .unwrap_or(JoinRule::Invite)
                        .as_str()
                        .to_owned(),
                    room.joined_members_count(),
                    inviter(&room).await,
                    room.avatar_url(),
                )
            } else {
                match self
                    .client
                    .get_room_preview((&*id).into(), servers.clone())
                    .await
                {
                    Ok(p) if p.room_id == id => (
                        p.name,
                        p.topic,
                        p.canonical_alias,
                        p.room_type,
                        p.join_rule
                            .as_ref()
                            .map_or("invite", |r| r.as_str())
                            .to_owned(),
                        p.num_joined_members,
                        None,
                        p.avatar_url,
                    ),
                    Ok(_) => return Err(ChatError::MissingRoom),
                    Err(matrix_sdk::Error::InsufficientData) => {
                        let mut req = get_hierarchy::v1::Request::new(id.clone());
                        req.max_depth = Some(0u32.into());
                        let response = self.client.send(req).await.map_err(failure)?;
                        let p = response
                            .rooms
                            .into_iter()
                            .map(|c| c.summary)
                            .find(|s| s.room_id == id)
                            .ok_or(ChatError::MissingRoom)?;
                        (
                            p.name,
                            p.topic,
                            p.canonical_alias,
                            p.room_type,
                            p.join_rule.as_str().to_owned(),
                            p.num_joined_members.into(),
                            None,
                            p.avatar_url,
                        )
                    }
                    Err(e) => return Err(failure(e)),
                }
            };
        let mut page = Management::new(title.unwrap_or_else(|| id.to_string()));
        let is_space = kind == Some(RoomType::Space);
        let via: Vec<String> = servers.iter().map(ToString::to_string).collect();
        let link = id.matrix_to_uri_via(servers).to_string();
        let address = alias.map_or_else(|| id.to_string(), |a| a.to_string());
        let id = id.to_string();
        if state == "knock" {
            page.row(
                tr::spaces_cancel_request(),
                Manage::DismissSpace {
                    id: id.clone(),
                    knock: true,
                },
            );
        } else if state == "ban" {
            return Err(ChatError::JoinForbidden);
        } else {
            if state == "invite"
                || matches!(
                    access.as_str(),
                    "public" | "restricted" | "knock_restricted"
                )
            {
                page.row(
                    if is_space {
                        tr::space_enter()
                    } else {
                        tr::join_room()
                    },
                    Manage::SpaceJoin {
                        id: id.clone(),
                        via: via.clone(),
                        knock: false,
                    },
                )
                .confirm(tr::join_room_confirmation(&id));
            }
            if state != "invite" && matches!(access.as_str(), "knock" | "knock_restricted") {
                page.row(
                    tr::space_knock(),
                    Manage::SpaceJoin {
                        id: id.clone(),
                        via: via.clone(),
                        knock: true,
                    },
                )
                .confirm(tr::join_room_confirmation(&id));
            }
            if page.rows.is_empty() {
                page.row(tr::invite_only(), Manage::Info);
            }
        }
        if is_space {
            self.remember_art(&id, &access, member_count, avatar);
            page.row(
                tr::space_rooms(),
                Manage::Children {
                    id: id.clone(),
                    next: None,
                },
            );
        }
        page.space = Some(SpaceCard {
            id,
            address,
            topic: topic.unwrap_or_default(),
            access,
            membership: state,
            link,
            is_space,
            via,
            member_count,
            inviter: invited_by,
            ..Default::default()
        });
        Ok(page)
    }

    pub(super) async fn join_space(
        &self,
        id: String,
        via: Vec<String>,
        knock: bool,
    ) -> Result<Management, ChatError> {
        let room_id = RoomId::parse(&id).map_err(|_| ChatError::Address)?;
        let (target, servers) = parse_space_address(&id, via.clone())?;
        if knock {
            let state = self.client.get_room(&room_id).map(|r| r.state());
            if state == Some(RoomState::Joined) {
                return self.space_card(&id).await;
            }
            if state != Some(RoomState::Knocked) {
                // Do not let transport retries submit a second membership request.
                let mut req = ruma::api::client::knock::knock_room::v3::Request::new(target);
                req.via = servers;
                self.client
                    .send(req)
                    .with_request_config(
                        matrix_sdk::config::RequestConfig::default().disable_retry(),
                    )
                    .await
                    .map_err(failure)
                    .map_err(uncertain_write)?;
            }
            let mut page = Management::new(tr::space_knock());
            page.row(tr::sent(), Manage::Info);
            page.row(tr::refresh(), Manage::PreviewSpace { address: id, via });
            return Ok(page);
        }
        let room = if let Ok(r) = self.joined(&id) {
            r
        } else {
            self.client
                .join_room_by_id_or_alias(&target, &servers)
                .await
                .map_err(failure)
                .map_err(uncertain_write)?
        };
        if room.create_content().is_some() && !room.is_space() {
            return Ok(open_chat(id));
        }
        Ok(self.after_space_write(id).await)
    }

    pub(super) async fn edit_space(
        &self,
        id: String,
        title: &str,
        topic: &str,
    ) -> Result<Management, ChatError> {
        let room = self.space(&id)?;
        let topic = topic.trim();
        let rename = room.name().as_deref().unwrap_or(&id) != title;
        let describe = room.topic().as_deref().unwrap_or_default() != topic;
        let rights = GroupPermissions::new(
            &room.power_levels().await.map_err(denied)?,
            self.client.user_id().ok_or(ChatError::Login)?,
        );
        if (rename && !rights.name) || (describe && !rights.topic) {
            return Err(ChatError::Membership);
        }
        if describe && topic.chars().count() > 4096 {
            return Err(ChatError::Address);
        }
        if rename {
            room.set_name(name(title)?.into())
                .await
                .map_err(failure)
                .map_err(uncertain_write)?;
        }
        if describe {
            // Matrix writes these fields separately. Re-read after a partial save.
            room.set_room_topic(topic).await.map_err(|error| {
                if rename {
                    ChatError::SpaceUncertain
                } else {
                    uncertain_write(failure(error))
                }
            })?;
        }
        let mut page = self.after_space_write(id).await;
        if let Some(card) = &mut page.space {
            if rename {
                page.title = title.trim().into();
            }
            if describe {
                card.topic = topic.into();
            }
        }
        Ok(page)
    }

    pub(super) async fn publish_space(
        &self,
        id: String,
        listed: bool,
    ) -> Result<Management, ChatError> {
        let room = self.space(&id)?;
        self.editable(&id, StateEventType::RoomCanonicalAlias)
            .await?;
        if listed && room.join_rule() != Some(JoinRule::Public) {
            return Err(ChatError::Membership);
        }
        room.privacy_settings()
            .update_room_visibility(if listed {
                Visibility::Public
            } else {
                Visibility::Private
            })
            .await
            .map_err(|error| {
                // Synapse may reply with M_UNKNOWN for a directory policy rejection.
                if error
                    .as_client_api_error()
                    .is_some_and(|e| e.status_code.as_u16() == 403)
                {
                    ChatError::SpaceDirectoryDenied
                } else {
                    failure(error)
                }
            })
            .map_err(uncertain_write)?;
        Ok(self.after_space_write(id).await)
    }

    pub(super) async fn after_space_write(&self, id: String) -> Management {
        self.space_card(&id)
            .await
            .unwrap_or_else(|_| Self::sync_page(id, tr::space().into()))
    }

    pub(super) async fn last_space_admin(
        &self,
        room: &Room,
        power: &RoomPowerLevels,
    ) -> Result<bool, ChatError> {
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        if power.for_user(me) < ruma::Int::from(100) {
            return Ok(false);
        }
        Ok(!room
            .members(RoomMemberships::JOIN)
            .await
            .map_err(failure)?
            .iter()
            .any(|m| m.user_id() != me && power.for_user(m.user_id()) >= ruma::Int::from(100)))
    }

    pub(super) async fn space_card(&self, id: &str) -> Result<Management, ChatError> {
        let room = self.joined(id)?;
        let title = room.name().unwrap_or_else(|| id.to_owned());
        if room.create_content().is_none() || room.join_rule().is_none() {
            return Ok(Self::sync_page(id.into(), title));
        }
        if !room.is_space() {
            return Ok(open_chat(id.into()));
        }
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        // An accepted invite can still have only the stripped invitation state.
        let power = match room.power_levels().await {
            Ok(power) => power,
            Err(_) if !room.is_state_fully_synced() => {
                return Ok(Self::sync_page(id.into(), title));
            }
            Err(error) => return Err(denied(error)),
        };
        let can_edit = power.user_can_send_state(me, StateEventType::SpaceChild);
        let can_invite = power.user_can_invite(me);
        let can_publish = power.user_can_send_state(me, StateEventType::RoomCanonicalAlias);
        let access = room
            .join_rule()
            .unwrap_or(JoinRule::Invite)
            .as_str()
            .to_owned();
        let mut page = Management::new(title);
        let mut listed = None;
        if can_publish {
            listed = room
                .privacy_settings()
                .get_room_visibility()
                .await
                .ok()
                .map(|v| v == Visibility::Public);
        }
        let home = me.server_name();
        let empty = Self::links(&room).await?.is_empty();
        let last_admin = self.last_space_admin(&room, &power).await?;
        page.space = Some(SpaceCard {
            id: id.into(),
            address: room
                .canonical_alias()
                .map_or_else(|| id.into(), |a| a.to_string()),
            topic: room.topic().unwrap_or_default(),
            membership: "join".into(),
            is_space: true,
            via: vec![home.to_string()],
            link: room
                .room_id()
                .matrix_to_uri_via([home.to_owned()])
                .to_string(),
            access: access.clone(),
            can_edit,
            can_invite,
            can_publish,
            syncing: false,
            listed,
            is_empty: empty,
            member_count: self.space_info(id).map_or(0, |info| info.member_count),
            inviter: None,
            role: members::role_name(power.for_user(me)).into(),
            last_admin,
        });
        let id = id.to_owned();
        if empty {
            page.row(
                if can_edit {
                    tr::nothing_here_yet()
                } else {
                    tr::no_accessible_chats()
                },
                Manage::Info,
            );
        } else {
            match self.children(id.clone(), None).await {
                Ok(children) => page.rows.extend(children.rows),
                Err(err) => {
                    page.row(
                        format!("{} · {}", err, tr::retry_loading()),
                        Manage::Children {
                            id: id.clone(),
                            next: None,
                        },
                    );
                }
            }
        }
        if can_edit {
            page.row(
                tr::space_create_chat(),
                Manage::NewChat {
                    parent: id.clone(),
                    access: chat_default(room.version().as_ref()).into(),
                },
            );
            page.row(tr::space_existing(), Manage::Candidates { id: id.clone() });
            page.row(tr::space_sub(), Manage::Subspaces { id: id.clone() });
        }
        if can_invite {
            page.row(tr::invite_someone(), Manage::Invite { id: id.clone() })
                .ask(tr::user_server())
                .confirm(tr::send_invitation());
        }
        page.row(tr::members_and_roles(), Manage::Members { id: id.clone() });
        if power.user_can_send_state(me, StateEventType::RoomName) {
            page.row(tr::rename(), Manage::Rename { id: id.clone() })
                .ask(tr::name());
        }
        if power.user_can_send_state(me, StateEventType::RoomTopic) {
            page.row(tr::description(), Manage::SpaceTopic { id: id.clone() })
                .ask(tr::description());
        }
        if let Some(current) = listed
            && (current || access == "public")
        {
            let title = format!(
                "{} · {home}",
                if current {
                    tr::unpublish()
                } else {
                    tr::list_in_directory()
                }
            );
            page.row(
                title.clone(),
                Manage::PublishSpace {
                    id: id.clone(),
                    listed: !current,
                },
            )
            .confirm(title);
        } else if can_publish && listed.is_none() {
            page.row(
                tr::directory_unavailable(),
                Manage::SpaceCard { id: id.clone() },
            );
        }
        page.row(tr::report_room(), Manage::Report { id: id.clone() })
            .ask(tr::reason())
            .confirm(tr::report_disclosure(&id));
        if !last_admin {
            page.row(tr::leave(), Manage::Leave { id })
                .confirm(tr::space_leave());
        }
        Ok(page)
    }
}

impl Session {
    pub(super) async fn children(
        &self,
        id: String,
        next: Option<String>,
    ) -> Result<Management, ChatError> {
        let root = RoomId::parse(&id).map_err(|_| ChatError::Address)?;
        let mut req = get_hierarchy::v1::Request::new(root.clone());
        req.max_depth = Some(1u32.into());
        req.limit = Some(50u32.into());
        req.from = next.clone();
        let result = self.client.send(req).await.map_err(failure)?;
        let mut page = Management::new(tr::space_rooms());
        let mut edit = false;
        let mut via = BTreeMap::new();
        if let Ok(space) = self.space(&id) {
            edit = space
                .power_levels()
                .await
                .map_err(denied)?
                .user_can_send_state(
                    self.client.user_id().ok_or(ChatError::Login)?,
                    StateEventType::SpaceChild,
                );
            via = Self::links(&space).await?;
        }
        let parent = result.rooms.iter().find(|r| r.summary.room_id == root);
        // Continuation pages can omit the root and hence every m.space.child route.
        let fetched;
        let parent = if parent.is_none()
            && next.is_some()
            && result
                .rooms
                .iter()
                .any(|r| !via.contains_key(r.summary.room_id.as_str()))
        {
            let mut request = get_hierarchy::v1::Request::new(root.clone());
            request.max_depth = Some(0u32.into());
            fetched = self.client.send(request).await.map_err(failure)?;
            Some(
                fetched
                    .rooms
                    .iter()
                    .find(|r| r.summary.room_id == root)
                    .ok_or(ChatError::MissingRoom)?,
            )
        } else {
            parent
        };
        if let Some(parent) = parent {
            for event in &parent.children_state {
                if let Ok(event) = event.deserialize()
                    && !event.content.via.is_empty()
                {
                    via.insert(
                        event.state_key.to_string(),
                        event.content.via.iter().map(ToString::to_string).collect(),
                    );
                }
            }
        }
        let mut seen = BTreeSet::from([id.clone()]);
        for child in result.rooms {
            let item = child.summary;
            let key = item.room_id.to_string();
            if !seen.insert(key.clone()) {
                continue;
            }
            let is_space = item.room_type == Some(RoomType::Space);
            let access = item.join_rule.as_str().to_string();
            let title = item.name.unwrap_or_else(|| key.clone());
            let mut label = format!("{title} · {}", rule_label(&access));
            if is_space {
                label = tr::space_name(&label);
            }
            page.row(
                label,
                Manage::SpaceItem {
                    id: key.clone(),
                    via: via.remove(&key).unwrap_or_default(),
                    is_space,
                    access,
                    membership: membership(self.client.get_room(&item.room_id)),
                    title: title.clone(),
                    member_count: item.num_joined_members.into(),
                },
            );
            if edit {
                page.row(
                    format!("{} · {title}", tr::remove_from_space()),
                    Manage::Link {
                        id: id.clone(),
                        child: key.clone(),
                        add: false,
                    },
                )
                .confirm(tr::space_unlink_confirmation(&key, &id));
            }
        }
        if result.next_batch.is_some() && result.next_batch != next {
            page.row(
                tr::next(),
                Manage::Children {
                    id,
                    next: result.next_batch,
                },
            );
        }
        if page.rows.is_empty() {
            page.row(tr::no_accessible_rooms(), Manage::Info);
        }
        Ok(page)
    }
}
#[cfg(test)]
mod space_tests {
    use super::*;

    #[test]
    fn first_chat_defaults_to_space_members_only_when_supported() {
        use ruma::RoomVersionId;
        assert_eq!(chat_default(Some(&RoomVersionId::V7)), "invite");
        assert_eq!(chat_default(None), "invite");
        assert_eq!(chat_default(Some(&RoomVersionId::V8)), "restricted");
        assert_eq!(chat_default(Some(&RoomVersionId::V12)), "restricted");
    }

    #[test]
    fn continuation_recovers_routes_and_link_retry_checks_server_first() {
        use matrix_sdk::test_utils::mocks::MatrixMockServer;
        use ruma::{room_id, server_name};
        let runtime = shared_runtime().unwrap();
        let parent = room_id!("!club:example.org");
        let child = room_id!("!child:example.org");
        let (server, client) = runtime.block_on(async {
            let server = MatrixMockServer::new().await;
            let client = server.client_builder().build().await;
            server
                .mock_get_hierarchy()
                .ok_with_room_ids(vec![child])
                .mock_once()
                .mount()
                .await;
            server
                .mock_get_hierarchy()
                .ok_with_room_ids_and_children_state(
                    vec![parent],
                    vec![(child, vec![server_name!("route.example")])],
                )
                .mock_once()
                .mount()
                .await;
            server
                .mock_room_send_state()
                .ok_json(json!({"event_id":"$unused"}))
                .expect(0)
                .mount()
                .await;
            server
                .mock_get_room_state_event(&StateEventType::SpaceChild, ".*")
                .ok_json(json!({"via":["route.example"], "order":"existing"}))
                .mock_once()
                .mount()
                .await;
            server
                .mock_get_room_state_event(&StateEventType::SpaceChild, ".*")
                .error_unrecognized()
                .mock_once()
                .mount()
                .await;
            (server, client)
        });
        let dir = tempfile::tempdir().unwrap();
        let entry =
            keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        let session = Session {
            drafts: Default::default(),
            feed: Default::default(),
            runtime,
            client,
            store: store::Store::lock(dir.path().into(), entry).unwrap(),
        };
        let page = session
            .manage(
                Manage::Children {
                    id: parent.to_string(),
                    next: Some("next".into()),
                },
                String::new(),
            )
            .unwrap();
        assert!(
            matches!(&page.rows[0].action, Manage::SpaceItem {via, id, ..} if via == &["route.example"] && id == child.as_str())
        );
        let action = |error| {
            partial_link("club".into(), parent.to_string(), child.to_string(), error)
                .rows
                .remove(0)
                .action
        };
        let wait = action(ChatError::SpaceRateLimited { seconds: 60 });
        assert!(
            matches!(session.manage(wait, String::new()), Err(ChatError::SpaceRateLimited { seconds }) if seconds > 0)
        );
        let retry = action(ChatError::SpaceUncertain);
        assert_eq!(
            retry,
            Manage::RetryLink {
                id: parent.to_string(),
                child: child.to_string(),
                retry_at: 0
            }
        );
        assert!(session.manage(retry.clone(), String::new()).is_ok());
        assert!(matches!(
            session.manage(retry, String::new()),
            Err(ChatError::Membership)
        ));
        session.runtime.block_on(server.verify_and_reset());
    }

    #[test]
    fn lost_write_response_requires_readback_but_rejections_stay_actionable() {
        assert!(matches!(
            uncertain_write(ChatError::Network),
            ChatError::SpaceUncertain
        ));
        assert!(matches!(
            uncertain_write(ChatError::JoinForbidden),
            ChatError::JoinForbidden
        ));
        assert!(matches!(
            uncertain_write(ChatError::SpaceRateLimited { seconds: 3 }),
            ChatError::SpaceRateLimited { seconds: 3 }
        ));
    }

    #[test]
    fn address_keeps_routing_and_never_accepts_events_or_external_urls() {
        let (room, via) = parse_space_address(
            "https://matrix.to/#/%23club:example.org?via=one.org&via=two.org",
            vec![],
        )
        .unwrap();
        assert_eq!(room.as_str(), "#club:example.org");
        assert_eq!(
            via.iter().map(|v| v.as_str()).collect::<Vec<_>>(),
            ["one.org", "two.org"]
        );
        for value in [
            "https://other.org/#/!club:example.org",
            "matrix:u/alice:example.org",
            "https://matrix.to/#/!club:example.org/$event",
            "matrix:r/club:example.org?action=chat",
        ] {
            assert!(parse_space_address(value, vec![]).is_err(), "{value}");
        }
        assert!(parse_space_address("matrix:r/club:example.org?action=join", vec![]).is_ok());
    }

    #[test]
    fn space_request_separates_public_join_and_listing() {
        let req = space_request("Mountains", true, "Hiking", "club-1").unwrap();
        let body = serde_json::to_value(req.creation_content.unwrap()).unwrap();
        assert_eq!(body["type"], "m.space");
        assert_eq!(req.visibility, ruma::api::client::room::Visibility::Private);
        assert_eq!(req.room_alias_name.as_deref(), Some("club-1"));
        assert_eq!(req.topic.as_deref(), Some("Hiking"));
        assert_eq!(
            serde_json::to_value(req.power_level_content_override.unwrap()).unwrap()["events_default"],
            100
        );
        for alias in ["bad/alias", "a:b", "a b", "©", &"a".repeat(33)] {
            assert!(space_request("Mountains", true, "", alias).is_err());
        }
        assert!(space_request("Private", false, "", "public").is_err());
    }
}
