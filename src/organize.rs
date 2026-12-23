//! Shared commands for the native account and room management screens.
use super::*;
use matrix_sdk::RoomMemberships;
use ruma::{
    api::client::directory::get_public_rooms_filtered,
    events::{
        StateEventType,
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
pub use options::{RoomChange, RoomOptions};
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
pub struct Choice {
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
            label: label.into(),
            action,
            prompt: None,
            confirmation: None,
        });
        self.rows.last_mut().unwrap()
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
fn denied<T>(_: T) -> ChatError {
    ChatError::Membership
}

#[uniffi::export]
impl Session {
    pub fn manage(&self, action: Manage, input: String) -> Result<Management, ChatError> {
        use Manage::*;
        let text = input.trim();
        if let Direct { user } = action {
            let id = self.start_chat(user, None)?;
            let mut page = Management::new(crate::tr("Диалог", "Direct chat"));
            page.row(crate::tr("Открыть чат", "Open chat"), Open { id });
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
#[derive(Clone, Copy, Default)]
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

    async fn profile_page(&self) -> Result<Management, ChatError> {
        use Manage::*;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let mut page = Management::new(crate::tr("Мой профиль", "My profile"));
        page.row(me.to_string(), Info);
        let name = self
            .client
            .account()
            .get_display_name()
            .await
            .map_err(denied)?;
        page.row(
            name.unwrap_or_else(|| crate::tr("Имя не задано", "No name set").into()),
            Info,
        );
        page.row(crate::tr("Изменить имя", "Edit name"), RenameProfile)
            .ask(crate::tr("Новое имя", "New name"));
        page.row(crate::tr("Выбрать фото", "Choose photo"), Avatar)
            .confirm(crate::tr(
                "Фото профиля будет общедоступным. Выберите изображение для публикации.",
                "Your profile photo will be public. Choose an image to publish.",
            ));
        if self
            .client
            .account()
            .get_avatar_url()
            .await
            .map_err(denied)?
            .is_some()
        {
            page.row(crate::tr("Убрать фото", "Remove photo"), RemoveAvatar)
                .confirm(crate::tr("Убрать фото профиля?", "Remove profile photo?"));
        }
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
        let mut page = Management::new(crate::tr("Сообщение", "Message"));
        page.row(
            user.clone(),
            Member {
                id: id.clone(),
                user,
            },
        );
        page.row(
            crate::tr("Пожаловаться", "Report"),
            ReportMessage {
                id: id.clone(),
                event: event.clone(),
            },
        )
        .ask(crate::tr("Причина", "Reason"))
        .confirm(crate::tr(
            "Отправить жалобу администратору сервера?",
            "Send this report to the server administrator?",
        ));
        if r.power_levels()
            .await
            .map_err(denied)?
            .user_can_redact_event_of_other(me)
        {
            page.row(
                crate::tr("Удалить как модератор", "Delete as moderator"),
                Redact {
                    id,
                    event: event.clone(),
                },
            )
            .confirm(crate::translated_format!(
                "Удалить сообщение {event} для всех?",
                "Delete message {event} for everyone?"
            ));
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
        let mut page = Management::new(crate::tr("Каталог комнат", "Room directory"));
        page.row(
            crate::tr("Поиск", "Search"),
            Directory {
                query: String::new(),
                next: None,
            },
        )
        .ask(crate::tr("Название или тема", "Name or topic"));
        if res.chunk.is_empty() {
            page.row(crate::tr("Комнаты не найдены", "No rooms found"), Info);
        }
        for r in res.chunk {
            self.offer_room(
                &mut page,
                r.room_id.to_string(),
                crate::translated_format!(
                    "{} · {} участников",
                    "{} · {} members",
                    r.name.unwrap_or_default(),
                    r.num_joined_members
                ),
            );
        }
        if res.next_batch.is_some() {
            page.row(
                crate::tr("Далее", "Next"),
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
        Ok(Management::new(crate::tr("Готово", "Done")))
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
                .confirm(crate::translated_format!(
                    "Вступить в {id}? Другие участники увидят ваш Matrix ID.",
                    "Join {id}? Other members will see your Matrix ID."
                ));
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
        let mut p = Management::new(crate::tr("Организация", "Organization"));
        match action {
            Home => {
                p.row(crate::tr("Мой профиль", "My profile"), Profile);
                p.row(
                    crate::tr("Каталог комнат", "Room directory"),
                    Directory {
                        query: String::new(),
                        next: None,
                    },
                );
                p.row(crate::tr("Пространства", "Spaces"), Spaces);
                p.row(
                    crate::tr("Архив", "Archive"),
                    Folder {
                        name: String::new(),
                    },
                );
                for folder in folders {
                    p.row(
                        crate::translated_format!("Папка · {folder}", "Folder · {folder}"),
                        Folder {
                            name: folder.clone(),
                        },
                    );
                }
                p.row(
                    crate::tr(
                        "Выберите чат для настройки папок, участников и интеграций",
                        "Select a chat to manage folders, members and integrations",
                    ),
                    Info,
                );
                for c in joined.filter(|c| !c.space && !c.archived) {
                    p.room(c);
                }
            }
            Folder { name } => {
                p.title = if name.is_empty() {
                    crate::tr("Архив", "Archive").into()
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
                p.title = crate::tr("Пространства", "Spaces").into();
                for public in [false, true] {
                    let row = p.row(
                        if public {
                            crate::tr("Создать открытое", "Create public space")
                        } else {
                            crate::tr("Создать закрытое", "Create private space")
                        },
                        CreateSpace { public },
                    );
                    row.ask(crate::tr("Название пространства", "Space name"));
                    if public {
                        row.confirm(crate::tr(
                            "Создать пространство с открытым вступлением?",
                            "Create a space anyone can join?",
                        ));
                    }
                }
                for c in joined.filter(|c| c.space) {
                    p.room(c);
                }
            }
            Candidates { id } => {
                p.title = crate::tr("Добавить комнату", "Add room").into();
                for c in joined.filter(|c| !c.space && !c.direct) {
                    p.row(
                        c.title.clone(),
                        Link {
                            id: id.clone(),
                            child: c.id.clone(),
                            add: true,
                        },
                    )
                    .confirm(crate::translated_format!(
                        "Показать ID комнаты {} участникам пространства {id}?",
                        "Show room ID {} to members of space {id}?",
                        c.id
                    ));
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
                        crate::tr("Комнаты пространства", "Space rooms"),
                        Children {
                            id: id.clone(),
                            next: None,
                        },
                    );
                    if pl.user_can_send_state(me, StateEventType::SpaceChild) {
                        p.row(
                            crate::tr("Добавить комнату", "Add room"),
                            Candidates { id: id.clone() },
                        );
                    }
                } else {
                    p.row(
                        crate::tr("Открыть чат", "Open chat"),
                        Open { id: id.clone() },
                    );
                    p.row(
                        if c.archived {
                            crate::tr("Вернуть из архива", "Unarchive")
                        } else {
                            crate::tr("В архив", "Archive")
                        },
                        Archive {
                            id: id.clone(),
                            enabled: !c.archived,
                        },
                    );
                    p.row(
                        crate::tr("В новую папку", "Add to new folder"),
                        Tag {
                            id: id.clone(),
                            name: String::new(),
                            add: true,
                        },
                    )
                    .ask(crate::tr("Название папки", "Folder name"));
                    for f in folders {
                        let add = !c.folders.contains(f);
                        p.row(
                            format!(
                                "{} {f}",
                                if add {
                                    crate::tr("Добавить в", "Add to")
                                } else {
                                    crate::tr("Убрать из", "Remove from")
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
                        crate::tr("Мосты и виджеты", "Bridges and widgets"),
                        Integrations { id: id.clone() },
                    );
                }
                p.row(
                    crate::tr("Участники и роли", "Members and roles"),
                    Members { id: id.clone() },
                );
                if pl.user_can_invite(me) {
                    p.row(crate::tr("Пригласить", "Invite"), Invite { id: id.clone() })
                        .ask(crate::tr("@имя:сервер", "@user:server"))
                        .confirm(crate::tr("Отправить приглашение?", "Send invitation?"));
                }
                if pl.user_can_send_state(me, StateEventType::RoomName) {
                    p.row(
                        crate::tr("Переименовать", "Rename"),
                        Rename { id: id.clone() },
                    )
                    .ask(crate::tr("Название", "Name"));
                }
                p.row(
                    crate::tr("Пожаловаться", "Report"),
                    Report { id: id.clone() },
                )
                .ask(crate::tr("Причина", "Reason"))
                .confirm(crate::tr(
                    "Отправить жалобу администратору сервера?",
                    "Send this report to the server administrator?",
                ));
                p.row(crate::tr("Покинуть", "Leave"), Leave { id: id.clone() })
                    .confirm(crate::translated_format!(
                        "Покинуть {id}? Для возврата может потребоваться приглашение.",
                        "Leave {id}? You might need an invitation to return."
                    ));
            }
            _ => return Err(ChatError::Address),
        }
        if p.rows.is_empty() {
            p.row(crate::tr("Здесь пока пусто", "Nothing here yet"), Info);
        }
        Ok(p)
    }
}
