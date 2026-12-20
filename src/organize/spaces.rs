use super::*;
use matrix_sdk::deserialized_responses::RawAnySyncOrStrippedState;
use ruma::{
    api::client::{
        room::create_room::v3::{CreationContent, Request, RoomPreset},
        space::get_hierarchy,
    },
    room::RoomType,
    serde::Raw,
};
use serde_json::{Value, json};

impl Session {
    pub(super) async fn create_space(&self, name: &str, public: bool) -> Result<(), ChatError> {
        let mut req = Request::new();
        let mut content = CreationContent::new();
        content.room_type = Some(RoomType::Space);
        req.creation_content = Some(Raw::new(&content).map_err(denied)?);
        req.name = Some(name.into());
        req.preset = Some(if public {
            RoomPreset::PublicChat
        } else {
            RoomPreset::PrivateChat
        });
        self.client.create_room(req).await.map_err(denied)?;
        Ok(())
    }
    fn space(&self, id: &str) -> Result<Room, ChatError> {
        let room = self.joined(id)?;
        if !room.is_space() {
            return Err(ChatError::MissingRoom);
        }
        Ok(room)
    }
    /// Follow active local child links, including nested Spaces and cycles.
    pub fn local_space_rooms(&self, id: &str) -> Result<BTreeSet<String>, ChatError> {
        let root = self.space(id)?;
        self.runtime.block_on(async {
            let mut queue = vec![root];
            let mut seen = BTreeSet::from([id.to_owned()]);
            let mut rooms = BTreeSet::new();
            while let Some(space) = queue.pop() {
                for state in space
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
                    if !content["via"].as_array().is_some_and(|via| {
                        via.iter()
                            .any(|s| s.as_str().is_some_and(|s| !s.is_empty()))
                    }) {
                        continue;
                    }
                    let Ok(Some(child)) = raw.get_field::<String>("state_key") else {
                        continue;
                    };
                    if !seen.insert(child.clone()) {
                        continue;
                    }
                    let Ok(room) = self.joined(&child) else {
                        continue;
                    };
                    if room.is_space() {
                        queue.push(room);
                    } else {
                        rooms.insert(child);
                    }
                }
            }
            Ok(rooms)
        })
    }

    pub(super) async fn children(
        &self,
        id: String,
        next: Option<String>,
    ) -> Result<Management, ChatError> {
        let r = self.space(&id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let edit = r
            .power_levels()
            .await
            .map_err(denied)?
            .user_can_send_state(me, StateEventType::SpaceChild);
        let mut req = get_hierarchy::v1::Request::new(r.room_id().to_owned());
        req.max_depth = Some(1u32.into());
        req.limit = Some(50u32.into());
        req.from = next;
        let result = self.client.send(req).await.map_err(denied)?;
        let mut page = Management::new(crate::tr("Комнаты пространства", "Space rooms"));
        for child in result.rooms {
            let child = child.summary;
            if child.room_id == r.room_id() {
                continue;
            }
            let key = child.room_id.to_string();
            self.offer_room(&mut page, key.clone(), child.name.unwrap_or_default());
            if edit {
                page.row(
                    crate::tr("Убрать из пространства", "Remove from space"),
                    Manage::Link {
                        id: id.clone(),
                        child: key.clone(),
                        add: false,
                    },
                )
                .confirm(crate::translated_format!(
                    "Убрать {key} из {id}? Сама комната останется.",
                    "Remove {key} from {id}? The room will remain available."
                ));
            }
        }
        if result.next_batch.is_some() {
            page.row(
                crate::tr("Далее", "Next"),
                Manage::Children {
                    id,
                    next: result.next_batch,
                },
            );
        }
        if page.rows.is_empty() {
            page.row(
                crate::tr("Нет доступных комнат", "No accessible rooms"),
                Manage::Info,
            );
        }
        Ok(page)
    }
    pub(super) async fn link_room(
        &self,
        id: String,
        child: String,
        add: bool,
    ) -> Result<(), ChatError> {
        let r = self.space(&id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        if !r
            .power_levels()
            .await
            .map_err(denied)?
            .user_can_send_state(me, StateEventType::SpaceChild)
        {
            return Err(ChatError::Membership);
        }
        let content = if add {
            let c = self.joined(&child)?;
            if c.is_space() || c.direct_targets_length() > 0 {
                return Err(ChatError::Membership);
            }
            json!({"via":[me.server_name()]})
        } else {
            json!({})
        };
        r.send_state_event_raw("m.space.child", &child, content)
            .await
            .map_err(denied)?;
        Ok(())
    }
    pub(super) async fn integrations(&self, id: String) -> Result<Management, ChatError> {
        use Manage::*;
        let r = self.joined(&id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let pl = r.power_levels().await.map_err(denied)?;
        let mut p = Management::new(crate::tr("Мосты и виджеты", "Bridges and widgets"));
        let edit = pl.user_can_send_state(me, StateEventType::from(WIDGET));
        if edit {
            p.row(crate::tr("Добавить виджет", "Add widget"),AddWidget{id:id.clone()}).ask("https://…").confirm("Ссылка будет видна участникам и серверу без шифрования. Не публикуйте секретные ссылки.");
        }
        if pl.user_can_invite(me) {
            p.row(
                crate::tr("Пригласить бота моста", "Invite bridge bot"),
                Invite { id: id.clone() },
            )
            .ask(crate::tr("@бот:сервер", "@bot:server"))
            .confirm(crate::tr(
                "Бот сможет читать и передавать сообщения за пределы комнаты. Пригласить?",
                "The bot can read and relay messages outside this room. Invite it?",
            ));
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
                        crate::translated_format!(
                            "Мост · {} · {}",
                            "Bridge · {} · {}",
                            c["protocol"]["displayname"].as_str().unwrap_or(&key),
                            c["channel"]["displayname"].as_str().unwrap_or("")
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
                    .confirm(crate::translated_format!(
                        "Открыть во внешнем браузере?\n{url}",
                        "Open in external browser?\n{url}"
                    ));
                } else {
                    p.row(
                        crate::translated_format!(
                            "{title} · неподдерживаемая ссылка",
                            "{title} · unsupported link"
                        ),
                        Info,
                    );
                }
                if edit {
                    p.row(
                        crate::tr("Удалить виджет", "Remove widget"),
                        RemoveWidget {
                            id: id.clone(),
                            key: key.clone(),
                        },
                    )
                    .confirm(crate::translated_format!(
                        "Удалить {title} ({key}) у всех участников?",
                        "Remove {title} ({key}) for everyone?"
                    ));
                }
            }
        }
        if p.rows.is_empty() {
            p.row(
                crate::tr("Нет подключённых интеграций", "No integrations connected"),
                Info,
            );
        }
        Ok(p)
    }
}
