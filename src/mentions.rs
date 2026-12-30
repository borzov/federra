use super::*;

#[derive(Clone, uniffi::Record)]
pub struct MentionOption {
    pub id: String,
    pub name: String,
}

#[uniffi::export]
pub fn mention_query(text: String) -> Option<String> {
    let last = text.rsplit(char::is_whitespace).next()?;
    let query = last.strip_prefix('@')?;
    (!query.contains(['@', ':'])).then(|| query.to_lowercase())
}

#[uniffi::export]
pub fn complete_mention(mut text: String, sender: String) -> String {
    if let Some(i) = text.rfind('@') {
        text.truncate(i);
    }
    append_mention(text, sender)
}

#[uniffi::export]
impl Session {
    /// Only read joined members already known on this device.
    pub fn mention_options(
        &self,
        id: String,
        query: String,
    ) -> Result<Vec<MentionOption>, ChatError> {
        let room = self.joined(&id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let members = self
            .runtime
            .block_on(room.members_no_sync(matrix_sdk::RoomMemberships::JOIN))
            .map_err(|_| ChatError::Storage)?;
        Ok(members
            .iter()
            .filter(|m| m.user_id() != me)
            .filter_map(|m| {
                let name = m.display_name().unwrap_or_default();
                let id = m.user_id();
                matching_name(&query, name, id.localpart()).map(|name| MentionOption {
                    id: id.to_string(),
                    name,
                })
            })
            // The full-screen iOS picker is scrollable. Desktop shows a five-row popover.
            .take(if cfg!(target_os = "ios") { 100 } else { 5 })
            .collect())
    }
}

fn matching_name(query: &str, name: &str, localpart: &str) -> Option<String> {
    let name = sanitize_display_text(name);
    (name.to_lowercase().contains(query) || localpart.to_lowercase().starts_with(query))
        .then_some(name)
}

#[test]
fn completes_only_the_last_token_and_matches_unicode_names() {
    for s in ["hello a@b", "@a:example.org", "hello @a ", "@@"] {
        assert!(mention_query(s.into()).is_none());
    }
    assert_eq!(mention_query("@".into()).as_deref(), Some(""));
    let draft = "Привет @a:example.org\n  @ЛЁ";
    let query = mention_query(draft.into()).unwrap();
    assert!(matching_name(&query, "Алёна", "alyona").is_some());
    assert_eq!(
        matching_name(&query, "Ал\u{202e}ёна", "alyona").as_deref(),
        Some("Алёна")
    );
    assert!(matching_name("aly", "", "alyona").is_some());
    assert!(matching_name("al", "Елена", "elena").is_none());
    assert_eq!(
        complete_mention(draft.into(), "@alyona:example.org".into()),
        "Привет @a:example.org\n  @alyona:example.org "
    );
}

#[derive(Clone, uniffi::Record)]
pub struct InviteContact {
    pub id: String,
    pub name: String,
    pub room: String,
    pub recent: bool,
}

impl InviteContact {
    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.recent;
        }
        self.id.to_lowercase().contains(&q) || self.name.to_lowercase().contains(&q)
    }
}

#[uniffi::export]
impl Session {
    /// Local membership cache only. Never send a search string to a directory.
    pub fn invite_contacts(&self, target: String) -> Result<Vec<InviteContact>, ChatError> {
        self.local_contacts(Some(&target))
    }

    pub fn chat_contacts(&self) -> Result<Vec<InviteContact>, ChatError> {
        self.local_contacts(None)
    }
}

impl Session {
    fn local_contacts(&self, target: Option<&str>) -> Result<Vec<InviteContact>, ChatError> {
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        // A block-list sync can invalidate the preview snapshot during this one-shot lookup.
        let mut chats = match self.cached_chats() {
            Err(ChatError::Cancelled) => self.cached_chats()?,
            result => result?,
        };
        chats.retain(|c| !c.invited && !c.space && Some(c.id.as_str()) != target);
        chats.sort_by_key(|c| (!c.direct, std::cmp::Reverse(c.latest)));
        self.runtime.block_on(async {
            use matrix_sdk::RoomMemberships as M;
            let mut seen = std::collections::HashSet::from([me.to_string()]);
            seen.extend(self.blocked_user_ids());
            if let Some(target) = target {
                let room = self.joined(target)?;
                for m in room
                    .members_no_sync(M::JOIN | M::INVITE | M::BAN)
                    .await
                    .map_err(|_| ChatError::Storage)?
                {
                    seen.insert(m.user_id().to_string());
                }
            }
            let mut contacts = Vec::new();
            for chat in chats {
                let Ok(source) = self.joined(&chat.id) else {
                    continue;
                };
                let Ok(members) = source.members_no_sync(M::JOIN).await else {
                    continue;
                };
                for m in members {
                    let id = m.user_id().to_string();
                    if seen.insert(id.clone()) {
                        contacts.push(InviteContact {
                            name: crate::security::sanitize_display_text(m.name()),
                            id,
                            room: chat.id.clone(),
                            recent: chat.direct && !chat.archived,
                        });
                    }
                }
            }
            Ok(contacts)
        })
    }
}

#[test]
fn invite_matches_recent_names_and_full_ids() {
    let mut c = InviteContact {
        id: "@anna:example.org".into(),
        name: "Анна Иванова".into(),
        room: "!r:example.org".into(),
        recent: false,
    };
    assert!(!c.matches(""));
    assert!(c.matches(" ИВАН "));
    assert!(c.matches("@ANN"));
    assert!(!c.matches("пётр"));
    c.recent = true;
    assert!(c.matches(""));
}
