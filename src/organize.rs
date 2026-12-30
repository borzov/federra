//! Shared commands for the native account and room management screens.
use super::*;
use matrix_sdk::RoomMemberships;
use ruma::{
    api::client::directory::get_public_rooms_filtered,
    events::{
        StateEventType,
        ignored_user_list::{IgnoredUser, IgnoredUserListEventContent},
        room::{
            member::MembershipState,
            power_levels::{RoomPowerLevels, UserPowerLevel},
        },
        tag::{TagInfo, TagName},
    },
};
use std::collections::BTreeSet;
mod members;
mod options;
pub use options::{RoomChange, RoomOptions, room_confirmation, rule_label};
mod spaces;
#[cfg(test)]
mod tests;

const WIDGET: &str = "im.vector.modular.widgets";
pub(super) const ARCHIVE: &str = "u.element-native.archive";
pub(super) const PREFIX: &str = "u.folder.";

#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum Manage {
    Home,
    Direct {
        user: String,
    },
    Profile,
    BlockedUsers,
    Block {
        user: String,
        blocked: bool,
    },
    ReportUser {
        user: String,
    },
    RenameProfile,
    Avatar,
    RemoveAvatar,
    Message {
        id: String,
        event: String,
        user: String,
    },
    Redact {
        id: String,
        event: String,
    },
    ReportMessage {
        id: String,
        event: String,
    },
    Directory {
        query: String,
        next: Option<String>,
    },
    Join {
        id: String,
    },
    Open {
        id: String,
    },
    Room {
        id: String,
    },
    Archive {
        id: String,
        enabled: bool,
    },
    Folder {
        name: String,
    },
    Tag {
        id: String,
        name: String,
        add: bool,
    },
    Members {
        id: String,
    },
    Member {
        id: String,
        user: String,
    },
    Invite {
        id: String,
    },
    Moderate {
        id: String,
        user: String,
        operation: Moderation,
    },
    Spaces,
    CreateSpace {
        public: bool,
    },
    Children {
        id: String,
        next: Option<String>,
    },
    Candidates {
        id: String,
    },
    Link {
        id: String,
        child: String,
        add: bool,
    },
    Rename {
        id: String,
    },
    Leave {
        id: String,
    },
    Report {
        id: String,
    },
    Integrations {
        id: String,
    },
    AddWidget {
        id: String,
    },
    RemoveWidget {
        id: String,
        key: String,
    },
    External {
        url: String,
    },
    Info,
}
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Enum)]
pub enum Moderation {
    Kick,
    Ban,
    Unban,
    Participant,
    Moderator,
    Administrator,
}

#[derive(Clone, uniffi::Record)]
pub struct MemberBadge {
    pub name: String,
    pub role: String,
    pub rank: i64,
    pub state: Option<String>,
}

#[derive(Clone, uniffi::Record)]
pub struct Choice {
    pub member: Option<MemberBadge>,
    pub label: String,
    pub action: Manage,
    pub prompt: Option<String>,
    pub confirmation: Option<String>,
}
#[derive(Clone, uniffi::Record)]
pub struct Management {
    pub title: String,
    pub rows: Vec<Choice>,
}
impl Management {
    fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            rows: vec![],
        }
    }
    fn row(&mut self, label: impl Into<String>, action: Manage) -> &mut Choice {
        self.rows.push(Choice {
            member: None,
            label: label.into(),
            action,
            prompt: None,
            confirmation: None,
        });
        self.rows.last_mut().unwrap()
    }
    fn block(&mut self, user: &UserId, blocked: bool, show_id: bool) {
        let (label, confirmation) = if blocked {
            (tr::block_user(), tr::block_confirmation(&user))
        } else {
            (tr::unblock_user(), tr::unblock_confirmation(&user))
        };
        self.row(
            if show_id {
                format!("{label} · {user}")
            } else {
                label.into()
            },
            Manage::Block {
                user: user.to_string(),
                blocked,
            },
        )
        .confirm(confirmation);
    }

    fn user_actions(&mut self, client: &Client, user: &UserId) {
        if Some(user) == client.user_id() {
            return;
        }
        self.block(user, !blocked_users(client).contains(user), false);
        self.row(
            tr::report_user(),
            Manage::ReportUser {
                user: user.to_string(),
            },
        )
        .ask(tr::reason())
        .confirm(tr::report_disclosure(&user));
    }

    fn room(&mut self, c: &Chat) {
        self.row(c.title.clone(), Manage::Room { id: c.id.clone() });
    }
}
impl Choice {
    fn ask(&mut self, hint: &str) -> &mut Self {
        self.prompt = Some(hint.into());
        self
    }
    fn confirm(&mut self, message: impl Into<String>) {
        self.confirmation = Some(message.into());
    }
}

fn name(s: &str) -> Result<&str, ChatError> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > 64 || s.chars().any(char::is_control) {
        return Err(ChatError::Address);
    }
    Ok(s)
}
fn folder_tag(s: &str) -> Result<String, ChatError> {
    Ok(format!("{PREFIX}{}", name(s)?))
}
fn widget_link(s: &str) -> Result<url::Url, ChatError> {
    url::Url::parse(s)
        .ok()
        .filter(|u| {
            u.scheme() == "https"
                && u.has_host()
                && u.username().is_empty()
                && u.password().is_none()
                && !s.contains('$')
                && !s.chars().any(char::is_control)
        })
        .ok_or(ChatError::Address)
}
pub(super) fn blocked_users(client: &Client) -> BTreeSet<ruma::OwnedUserId> {
    client
        .subscribe_to_ignore_user_list_changes()
        .get()
        .into_iter()
        .collect()
}

fn denied<T>(_: T) -> ChatError {
    ChatError::Membership
}

#[uniffi::export]
impl Session {
    pub fn blocked_user_ids(&self) -> Vec<String> {
        blocked_users(&self.client)
            .into_iter()
            .map(String::from)
            .collect()
    }

    pub fn manage(&self, action: Manage, input: String) -> Result<Management, ChatError> {
        use Manage::*;
        let text = input.trim();
        if let Direct { user } = action {
            let id = self.start_chat(user, None)?;
            let mut page = Management::new(crate::tr::direct_chat_title());
            page.row(crate::tr::open_chat(), Open { id });
            return Ok(page);
        }
        if matches!(
            action,
            Home | Folder { .. } | Spaces | Candidates { .. } | Room { .. }
        ) {
            return self.organize(action);
        }
        let result = self.runtime.block_on(self.apply_management(action, text));
        if result.is_ok()
            && let Some(feed) = self.feed.get()
        {
            feed.invalidate_all_rooms();
        }
        result
    }
}
#[derive(Clone, Copy, Default, uniffi::Record)]
pub struct GroupPermissions {
    pub name: bool,
    pub avatar: bool,
    pub topic: bool,
}

impl GroupPermissions {
    fn new(pl: &RoomPowerLevels, me: &UserId) -> Self {
        Self {
            name: pl.user_can_send_state(me, StateEventType::RoomName),
            avatar: pl.user_can_send_state(me, StateEventType::RoomAvatar),
            topic: pl.user_can_send_state(me, StateEventType::RoomTopic),
        }
    }
}

#[uniffi::export]
impl Session {
    pub fn group_permissions(&self, id: &str) -> Result<GroupPermissions, ChatError> {
        let room = self.joined(id)?;
        if room.is_space() || room.direct_targets_length() > 0 {
            return Ok(GroupPermissions::default());
        }
        let pl = self.runtime.block_on(room.power_levels()).map_err(denied)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        Ok(GroupPermissions::new(&pl, me))
    }

    pub fn set_group_photo(&self, id: &str, data: &[u8]) -> Result<(), ChatError> {
        if !self.group_permissions(id)?.avatar {
            return Err(ChatError::Membership);
        }
        let image = media::thumbnail(data)?;
        self.runtime
            .block_on(
                self.joined(id)?
                    .upload_avatar(&image.content_type, image.data, None),
            )
            .map_err(denied)?;
        Ok(())
    }

    pub fn set_group_topic(&self, id: &str, topic: &str) -> Result<(), ChatError> {
        if !self.group_permissions(id)?.topic {
            return Err(ChatError::Membership);
        }
        self.runtime
            .block_on(self.joined(id)?.set_room_topic(topic))
            .map_err(denied)?;
        Ok(())
    }
}

impl Session {
    async fn profile_page(&self) -> Result<Management, ChatError> {
        use Manage::*;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let mut page = Management::new(crate::tr::my_profile());
        page.row(me.to_string(), Info);
        let name = self
            .client
            .account()
            .get_display_name()
            .await
            .map_err(denied)?;
        page.row(
            name.unwrap_or_else(|| crate::tr::no_name_set().into()),
            Info,
        );
        page.row(crate::tr::edit_name(), RenameProfile)
            .ask(crate::tr::new_name());
        page.row(crate::tr::choose_photo(), Avatar)
            .confirm(crate::tr::your_profile_photo_will_be_public_choose());
        if self
            .client
            .account()
            .get_avatar_url()
            .await
            .map_err(denied)?
            .is_some()
        {
            page.row(crate::tr::remove_photo(), RemoveAvatar)
                .confirm(crate::tr::remove_profile_photo());
        }
        page.row(tr::blocked_users(), BlockedUsers);
        Ok(page)
    }
    async fn message_page(
        &self,
        id: String,
        event: String,
        user: String,
    ) -> Result<Management, ChatError> {
        use Manage::*;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let r = self.joined(&id)?;
        let uid = UserId::parse(&user).map_err(denied)?;
        let mut page = Management::new(crate::tr::message());
        page.row(
            user.clone(),
            Member {
                id: id.clone(),
                user,
            },
        );
        page.user_actions(&self.client, &uid);
        page.row(
            tr::report_message(),
            ReportMessage {
                id: id.clone(),
                event: event.clone(),
            },
        )
        .ask(crate::tr::reason())
        .confirm(tr::report_disclosure(&format!("{id} · {event}")));
        if r.power_levels()
            .await
            .map_err(denied)?
            .user_can_redact_event_of_other(me)
        {
            page.row(
                crate::tr::delete_as_moderator(),
                Redact {
                    id,
                    event: event.clone(),
                },
            )
            .confirm(crate::tr::delete_message_confirmation(&event));
        }
        Ok(page)
    }
    async fn directory_page(
        &self,
        query: String,
        next: Option<String>,
        text: &str,
    ) -> Result<Management, ChatError> {
        use Manage::*;
        let query = if next.is_none() {
            text.to_owned()
        } else {
            query
        };
        let mut req = get_public_rooms_filtered::v3::Request::new();
        req.limit = Some(40u32.into());
        req.since = next;
        req.filter.generic_search_term = (!query.is_empty()).then(|| query.clone());
        let res = self
            .client
            .public_rooms_filtered(req)
            .await
            .map_err(denied)?;
        let mut page = Management::new(crate::tr::room_directory());
        page.row(
            crate::tr::search_title(),
            Directory {
                query: String::new(),
                next: None,
            },
        )
        .ask(crate::tr::name_or_topic());
        if res.chunk.is_empty() {
            page.row(crate::tr::no_rooms_found(), Info);
        }
        for r in res.chunk {
            self.offer_room(
                &mut page,
                r.room_id.to_string(),
                format!(
                    "{} · {}",
                    r.name.unwrap_or_default(),
                    crate::localize::members(r.num_joined_members.into())
                ),
            );
        }
        if res.next_batch.is_some() {
            page.row(
                crate::tr::next(),
                Directory {
                    query,
                    next: res.next_batch,
                },
            );
        }
        Ok(page)
    }
    async fn editable(&self, id: &str, kind: StateEventType) -> Result<Room, ChatError> {
        let room = self.joined(id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        if !room
            .power_levels()
            .await
            .map_err(denied)?
            .user_can_send_state(me, kind)
        {
            return Err(ChatError::Membership);
        }
        Ok(room)
    }
    async fn apply_management(&self, action: Manage, text: &str) -> Result<Management, ChatError> {
        use Manage::*;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        match action {
            Profile => return self.profile_page().await,
            BlockedUsers => {
                let mut page = Management::new(tr::blocked_users());
                for user in blocked_users(&self.client) {
                    page.block(&user, false, true);
                }
                if page.rows.is_empty() {
                    page.row(tr::nothing_here_yet(), Info);
                }
                return Ok(page);
            }
            Block { user, blocked } => {
                let user = UserId::parse(user).map_err(|_| ChatError::Address)?;
                if user == me {
                    return Err(ChatError::Address);
                }
                // Matrix replaces the entire list. Preserve changes made since the last sync.
                let account = self.client.account();
                let mut list = account
                    .fetch_account_data_static::<IgnoredUserListEventContent>()
                    .await
                    .map_err(|_| ChatError::Network)?
                    .map(|raw| raw.deserialize())
                    .transpose()
                    .map_err(denied)?
                    .unwrap_or_default();
                if blocked {
                    list.ignored_users.insert(user, IgnoredUser::new());
                } else {
                    list.ignored_users.remove(&user);
                }
                account
                    .set_account_data(list)
                    .await
                    .map_err(|_| ChatError::Network)?;
            }
            ReportUser { user } => {
                let user = UserId::parse(user).map_err(|_| ChatError::Address)?;
                if user == me || text.is_empty() {
                    return Err(ChatError::Address);
                }
                self.client
                    .report_user(&user, text.to_owned())
                    .await
                    .map_err(denied)?;
            }
            Avatar => {
                let bytes = files::read_file(std::path::Path::new(text))?;
                let image = media::thumbnail(&bytes)?;
                self.client
                    .account()
                    .upload_avatar(&image.content_type, image.data)
                    .await
                    .map_err(denied)?;
            }
            RemoveAvatar => self
                .client
                .account()
                .set_avatar_url(None)
                .await
                .map_err(denied)?,
            Message { id, event, user } => return self.message_page(id, event, user).await,
            Redact { id, event } => {
                let room = self.joined(&id)?;
                if !room
                    .power_levels()
                    .await
                    .map_err(denied)?
                    .user_can_redact_event_of_other(me)
                {
                    return Err(ChatError::Membership);
                }
                let target = EventId::parse(event).map_err(denied)?;
                room.redact(&target, None, None).await.map_err(denied)?;
            }
            ReportMessage { id, event } => {
                if text.is_empty() {
                    return Err(ChatError::Address);
                }
                self.joined(&id)?
                    .report_content(EventId::parse(event).map_err(denied)?, Some(text.into()))
                    .await
                    .map_err(denied)?;
            }
            RenameProfile => self
                .client
                .account()
                .set_display_name(Some(name(text)?))
                .await
                .map_err(denied)?,
            Directory { query, next } => return self.directory_page(query, next, text).await,
            Join { id } => {
                let id = RoomId::parse(id).map_err(denied)?;
                self.client.join_room_by_id(&id).await.map_err(denied)?;
            }
            Archive { id, enabled } => tag(&self.joined(&id)?, ARCHIVE, enabled).await?,
            Tag { id, name, add } => {
                tag(
                    &self.joined(&id)?,
                    &folder_tag(if name.is_empty() { text } else { &name })?,
                    add,
                )
                .await?
            }
            CreateSpace { public } => self.create_space(name(text)?, public).await?,
            Children { id, next } => return self.children(id, next).await,
            Link { id, child, add } => self.link_room(id, child, add).await?,
            Members { id } => return self.people(id, None, text).await,
            Member { id, user } => return self.people(id, Some(user), "").await,
            Moderate {
                id,
                user,
                operation,
            } => self.moderate(id, user, operation).await?,
            Invite { id } => {
                let user = UserId::parse(text).map_err(|_| ChatError::Address)?;
                let room = self.joined(&id)?;
                if !room
                    .power_levels()
                    .await
                    .map_err(denied)?
                    .user_can_invite(me)
                {
                    return Err(ChatError::Membership);
                }
                room.invite_user_by_id(&user).await.map_err(denied)?;
            }
            Rename { id } => {
                self.editable(&id, StateEventType::RoomName)
                    .await?
                    .set_name(name(text)?.into())
                    .await
                    .map_err(denied)?;
            }
            Report { id } => {
                if text.is_empty() {
                    return Err(ChatError::Address);
                }
                self.joined(&id)?
                    .report_room(text.into())
                    .await
                    .map_err(denied)?;
            }
            Leave { id } => self.joined(&id)?.leave().await.map_err(denied)?,
            Integrations { id } => return self.integrations(id).await,
            AddWidget { id } => {
                let link = widget_link(text)?;
                let key = uuid::Uuid::new_v4().to_string();
                let content = serde_json::json!({
                    "type":"m.custom","url":link.as_str(),"name":link.host_str(),
                    "creatorUserId":me,"id":key
                });
                self.editable(&id, StateEventType::from(WIDGET))
                    .await?
                    .send_state_event_raw(WIDGET, &key, content)
                    .await
                    .map_err(denied)?;
            }
            RemoveWidget { id, key } => {
                self.editable(&id, StateEventType::from(WIDGET))
                    .await?
                    .send_state_event_raw(WIDGET, &key, serde_json::json!({}))
                    .await
                    .map_err(denied)?;
            }
            _ => return Err(ChatError::Address),
        }
        Ok(Management::new(crate::tr::done()))
    }
}
async fn tag(room: &Room, key: &str, add: bool) -> Result<(), ChatError> {
    let tag = TagName::from(key);
    if add {
        room.set_tag(tag, TagInfo::new()).await.map_err(denied)?;
    } else {
        room.remove_tag(tag).await.map_err(denied)?;
    }
    Ok(())
}
impl Session {
    fn offer_room(&self, p: &mut Management, id: String, title: String) {
        let label = format!("{title} · {id}");
        if self.joined(&id).is_ok() {
            p.row(label, Manage::Room { id });
        } else {
            p.row(label, Manage::Join { id: id.clone() })
                .confirm(crate::tr::join_room_confirmation(&id));
        }
    }

    fn organize(&self, action: Manage) -> Result<Management, ChatError> {
        use Manage::*;
        let chats = self.cached_chats()?;
        let joined = chats.iter().filter(|c| !c.invited);
        let folders = joined
            .clone()
            .flat_map(|c| c.folders.iter())
            .collect::<BTreeSet<_>>();
        let mut p = Management::new(crate::tr::organization());
        match action {
            Home => {
                p.row(crate::tr::my_profile(), Profile);
                p.row(tr::blocked_users(), BlockedUsers);
                p.row(
                    crate::tr::room_directory(),
                    Directory {
                        query: String::new(),
                        next: None,
                    },
                );
                p.row(crate::tr::spaces(), Spaces);
                p.row(
                    crate::tr::archive(),
                    Folder {
                        name: String::new(),
                    },
                );
                for folder in folders {
                    p.row(
                        crate::tr::folder_action(&folder),
                        Folder {
                            name: folder.clone(),
                        },
                    );
                }
                p.row(crate::tr::select_a_chat_to_manage_folders_members(), Info);
                for c in joined.filter(|c| !c.space && !c.archived) {
                    p.room(c);
                }
            }
            Folder { name } => {
                p.title = if name.is_empty() {
                    crate::tr::archive().into()
                } else {
                    name.clone()
                };
                for c in joined.filter(|c| {
                    if name.is_empty() {
                        c.archived
                    } else {
                        c.folders.contains(&name)
                    }
                }) {
                    p.room(c);
                }
            }
            Spaces => {
                p.title = crate::tr::spaces().into();
                for public in [false, true] {
                    let row = p.row(
                        if public {
                            crate::tr::create_public_space()
                        } else {
                            crate::tr::create_private_space()
                        },
                        CreateSpace { public },
                    );
                    row.ask(crate::tr::space_name_prompt());
                    if public {
                        row.confirm(crate::tr::create_a_space_anyone_can_join());
                    }
                }
                for c in joined.filter(|c| c.space) {
                    p.room(c);
                }
            }
            Candidates { id } => {
                p.title = crate::tr::add_room().into();
                for c in joined.filter(|c| !c.space && !c.direct) {
                    p.row(
                        c.title.clone(),
                        Link {
                            id: id.clone(),
                            child: c.id.clone(),
                            add: true,
                        },
                    )
                    .confirm(crate::tr::space_share_confirmation(&id, &c.id));
                }
            }
            Room { id } => {
                let c = joined
                    .clone()
                    .find(|c| c.id == id)
                    .ok_or(ChatError::MissingRoom)?;
                p.title = c.title.clone();
                p.row(id.clone(), Info);
                let r = self.joined(&id)?;
                let pl = self.runtime.block_on(r.power_levels()).map_err(denied)?;
                let me = self.client.user_id().ok_or(ChatError::Login)?;
                if c.space {
                    p.row(
                        crate::tr::space_rooms(),
                        Children {
                            id: id.clone(),
                            next: None,
                        },
                    );
                    if pl.user_can_send_state(me, StateEventType::SpaceChild) {
                        p.row(crate::tr::add_room(), Candidates { id: id.clone() });
                    }
                } else {
                    p.row(crate::tr::open_chat(), Open { id: id.clone() });
                    p.row(
                        if c.archived {
                            crate::tr::unarchive()
                        } else {
                            crate::tr::archive_chat()
                        },
                        Archive {
                            id: id.clone(),
                            enabled: !c.archived,
                        },
                    );
                    p.row(
                        crate::tr::add_to_new_folder(),
                        Tag {
                            id: id.clone(),
                            name: String::new(),
                            add: true,
                        },
                    )
                    .ask(crate::tr::folder_name_prompt());
                    for f in folders {
                        let add = !c.folders.contains(f);
                        p.row(
                            format!(
                                "{} {f}",
                                if add {
                                    crate::tr::add_to()
                                } else {
                                    crate::tr::remove_from()
                                }
                            ),
                            Tag {
                                id: id.clone(),
                                name: f.clone(),
                                add,
                            },
                        );
                    }
                    p.row(
                        crate::tr::bridges_and_widgets(),
                        Integrations { id: id.clone() },
                    );
                }
                p.row(crate::tr::members_and_roles(), Members { id: id.clone() });
                if pl.user_can_send_state(me, StateEventType::RoomName) {
                    p.row(crate::tr::rename(), Rename { id: id.clone() })
                        .ask(crate::tr::name());
                }
                p.row(tr::report_room(), Report { id: id.clone() })
                    .ask(crate::tr::reason())
                    .confirm(tr::report_disclosure(&id));
                p.row(crate::tr::leave(), Leave { id: id.clone() })
                    .confirm(crate::tr::leave_room_confirmation(&id));
            }
            _ => return Err(ChatError::Address),
        }
        if p.rows.is_empty() {
            p.row(crate::tr::nothing_here_yet(), Info);
        }
        Ok(p)
    }
}
