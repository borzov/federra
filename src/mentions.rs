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
                matches_member(&query, name, id.localpart()).then(|| MentionOption {
                    id: id.to_string(),
                    name: name.into(),
                })
            })
            .take(5)
            .collect())
    }
}

fn matches_member(query: &str, name: &str, localpart: &str) -> bool {
    name.to_lowercase().contains(query) || localpart.to_lowercase().starts_with(query)
}

#[test]
fn completes_only_the_last_token_and_matches_unicode_names() {
    for s in ["hello a@b", "@a:example.org", "hello @a ", "@@"] {
        assert!(mention_query(s.into()).is_none());
    }
    assert_eq!(mention_query("@".into()).as_deref(), Some(""));
    let draft = "Привет @a:example.org\n  @ЛЁ";
    let query = mention_query(draft.into()).unwrap();
    assert!(matches_member(&query, "Алёна", "alyona"));
    assert!(matches_member("aly", "", "alyona"));
    assert!(!matches_member("al", "Елена", "elena"));
    assert_eq!(
        complete_mention(draft.into(), "@alyona:example.org".into()),
        "Привет @a:example.org\n  @alyona:example.org "
    );
}
