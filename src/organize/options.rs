use super::*;
use ruma::{
    OwnedRoomAliasId, RoomAliasId,
    api::client::{
        room::{Visibility, aliases},
        state::get_state_event_for_key,
    },
    events::room::{
        canonical_alias::RoomCanonicalAliasEventContent as Addresses,
        history_visibility::{HistoryVisibility, RoomHistoryVisibilityEventContent},
        join_rules::{AllowRule, JoinRule, Restricted, RoomJoinRulesEventContent},
    },
};

#[derive(Clone, uniffi::Record)]
pub struct RoomOptions {
    pub server: String,
    pub local: Option<Vec<String>>,
    pub main: Option<String>,
    pub public: Vec<String>,
    pub listed: Option<bool>,
    pub encrypted: bool,
    pub access: String,
    pub access_rules: Vec<String>,
    pub can_choose_spaces: bool,
    pub allowed_spaces: Vec<String>,
    pub history: String,
    pub history_rules: Vec<String>,
    pub can_address: bool,
    pub can_encrypt: bool,
    pub can_access: bool,
    pub can_history: bool,
}

#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum RoomChange {
    AddLocal { address: String },
    RemoveLocal { address: String },
    Publish { address: String },
    Unpublish { address: String },
    Main { address: Option<String> },
    Directory { listed: bool },
    EnableEncryption,
    Access { rule: String },
    Space { id: String, allowed: bool },
    History { visibility: String },
}

fn parse_address(input: &str, server: &str) -> Result<OwnedRoomAliasId, ChatError> {
    let input = input.trim();
    let name = input.strip_prefix('#').unwrap_or(input);
    if name.is_empty()
        || name.starts_with(':')
        || name.contains('#')
        || name.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(ChatError::Address);
    }
    let full = if name.contains(':') {
        format!("#{name}")
    } else {
        format!("#{name}:{server}")
    };
    RoomAliasId::parse(full).map_err(|_| ChatError::Address)
}

fn set_main(addresses: &mut Addresses, main: Option<OwnedRoomAliasId>) -> Result<(), ChatError> {
    if addresses.alias == main {
        return Ok(());
    }
    if let Some(new) = &main {
        if !addresses.alt_aliases.contains(new) {
            return Err(ChatError::Address);
        }
        addresses.alt_aliases.retain(|a| a != new);
    }
    if let Some(old) = addresses.alias.take()
        && !addresses.alt_aliases.contains(&old)
    {
        addresses.alt_aliases.push(old);
    }
    addresses.alias = main;
    Ok(())
}

pub(super) fn update_space(
    mut rule: JoinRule,
    space: ruma::OwnedRoomId,
    allowed: bool,
) -> Result<JoinRule, ChatError> {
    let target = AllowRule::room_membership(space);
    let list = match &mut rule {
        JoinRule::Restricted(r) | JoinRule::KnockRestricted(r) => &mut r.allow,
        JoinRule::Knock if allowed => {
            return Ok(JoinRule::KnockRestricted(Restricted::new(vec![target])));
        }
        _ if allowed => return Ok(JoinRule::Restricted(Restricted::new(vec![target]))),
        _ => return Err(ChatError::Address),
    };
    if allowed {
        if !list.contains(&target) {
            list.push(target);
        }
    } else {
        list.retain(|a| a != &target);
        if list.is_empty() {
            return Ok(if matches!(rule, JoinRule::KnockRestricted(_)) {
                JoinRule::Knock
            } else {
                JoinRule::Invite
            });
        }
    }
    Ok(rule)
}

fn join_choices(version: Option<ruma::RoomVersionId>, rule: &JoinRule) -> (Vec<String>, bool) {
    let rules = version.and_then(|v| v.rules()).map(|r| r.authorization);
    let supported = rules.as_ref();
    let mut choices = vec!["invite".into()];
    let combined = supported.is_some_and(|r| r.knock_restricted_join_rule);
    let spaces = supported.is_some_and(|r| r.restricted_join_rule);
    if matches!(rule, JoinRule::Restricted(_) | JoinRule::KnockRestricted(_)) {
        if spaces {
            choices.push("restricted".into());
        }
        if combined {
            choices.push("knock_restricted".into());
        }
    }
    if supported.is_some_and(|r| r.knocking) {
        choices.push("knock".into());
    }
    choices.push("public".into());
    let can_choose = if matches!(rule, JoinRule::Knock | JoinRule::KnockRestricted(_)) {
        combined
    } else {
        spaces
    };
    (choices, can_choose)
}

fn history_choices(rule: &JoinRule, encrypted: bool, current: &HistoryVisibility) -> Vec<String> {
    let public = *rule == JoinRule::Public && !encrypted;
    let mut choices = vec![];
    if !public
        || matches!(
            current,
            HistoryVisibility::Invited | HistoryVisibility::Joined
        )
    {
        choices.push("invited".into());
    }
    choices.push("shared".into());
    if public {
        choices.push("world_readable".into());
    }
    choices
}

#[uniffi::export]
impl Session {
    pub fn room_options(
        &self,
        id: String,
        change: Option<RoomChange>,
    ) -> Result<RoomOptions, ChatError> {
        let modified = change.is_some();
        let result = self.runtime.block_on(self.apply_room_options(&id, change));
        if modified && result.is_ok() {
            self.invalidate_room(&id);
        }
        result
    }
}

impl Session {
    // Read before modifying compound state so a slow sync cannot undo a previous edit.
    async fn option_state<T: serde::de::DeserializeOwned>(
        &self,
        room: &Room,
        kind: StateEventType,
    ) -> Result<Option<T>, ChatError> {
        let request = get_state_event_for_key::v3::Request::new(
            room.room_id().to_owned(),
            kind,
            String::new(),
        );
        match self.client.send(request).await {
            Ok(response) => serde_json::from_str(response.event_or_content.get())
                .map(Some)
                .map_err(denied),
            Err(e) if matches!(e.client_api_error_kind(), Some(ErrorKind::NotFound)) => Ok(None),
            Err(e) => Err(denied(e)),
        }
    }

    async fn apply_room_options(
        &self,
        id: &str,
        change: Option<RoomChange>,
    ) -> Result<RoomOptions, ChatError> {
        use RoomChange::*;
        use StateEventType::*;
        let room = self.joined(id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let server = me.server_name().as_str();
        let privacy = room.privacy_settings();
        let (addresses, join, history, local, listed, encryption, power) = tokio::join!(
            self.option_state::<Addresses>(&room, RoomCanonicalAlias),
            self.option_state::<RoomJoinRulesEventContent>(&room, RoomJoinRules),
            self.option_state::<RoomHistoryVisibilityEventContent>(&room, RoomHistoryVisibility),
            async {
                self.client
                    .send(aliases::v3::Request::new(room.room_id().to_owned()))
                    .await
            },
            privacy.get_room_visibility(),
            room.latest_encryption_state(),
            room.power_levels()
        );
        let power = power.map_err(denied)?;
        let can = |kind| power.user_can_send_state(me, kind);
        let mut addresses = addresses?.unwrap_or_default();
        let mut rule = join?.map_or(JoinRule::Invite, |v| v.join_rule);
        let mut visibility = history?.map_or(HistoryVisibility::Shared, |v| v.history_visibility);
        let mut local = local.ok().map(|r| r.aliases);
        let mut listed = listed.ok().map(|v| v == Visibility::Public);
        let mut encrypted = encryption.map_err(denied)?.is_encrypted();
        let parse = |value: &str| parse_address(value, server);
        // Narrow public history first. A failed second write must not leave a private room readable.
        if visibility == HistoryVisibility::WorldReadable
            && matches!(
                change,
                Some(Access { .. } | Space { .. } | EnableEncryption)
            )
        {
            return Err(ChatError::Membership);
        }
        match change {
            None => (),
            Some(AddLocal { .. } | RemoveLocal { .. }) if !can(RoomCanonicalAlias) => {
                return Err(ChatError::Membership);
            }
            Some(AddLocal { address }) => {
                let alias = parse(&address)?;
                if alias.server_name() != me.server_name() {
                    return Err(ChatError::Address);
                }
                self.client
                    .create_room_alias(&alias, room.room_id())
                    .await
                    .map_err(denied)?;
                if let Some(local) = &mut local {
                    local.push(alias);
                }
            }
            Some(RemoveLocal { address }) => {
                let alias = parse(&address)?;
                if alias.server_name() != me.server_name()
                    || addresses.alias.as_ref() == Some(&alias)
                    || addresses.alt_aliases.contains(&alias)
                    || self
                        .client
                        .resolve_room_alias(&alias)
                        .await
                        .map_err(denied)?
                        .room_id
                        != room.room_id()
                {
                    return Err(ChatError::Address);
                }
                self.client
                    .remove_room_alias(&alias)
                    .await
                    .map_err(denied)?;
                if let Some(local) = &mut local {
                    local.retain(|a| a != &alias);
                }
            }
            Some(action @ (Publish { .. } | Unpublish { .. } | Main { .. }))
                if can(RoomCanonicalAlias) =>
            {
                match action {
                    Publish { address } => {
                        let alias = parse(&address)?;
                        if addresses.alias.as_ref() == Some(&alias)
                            || addresses.alt_aliases.contains(&alias)
                            || self
                                .client
                                .resolve_room_alias(&alias)
                                .await
                                .map_err(denied)?
                                .room_id
                                != room.room_id()
                        {
                            return Err(ChatError::Address);
                        }
                        addresses.alt_aliases.push(alias);
                    }
                    Unpublish { address } => {
                        let alias = parse(&address)?;
                        if addresses.alias.as_ref() == Some(&alias) {
                            addresses.alias = None;
                        }
                        addresses.alt_aliases.retain(|a| a != &alias);
                    }
                    Main { address } => {
                        set_main(&mut addresses, address.as_deref().map(parse).transpose()?)?
                    }
                    _ => unreachable!(),
                }
                privacy
                    .update_canonical_alias(addresses.alias.clone(), addresses.alt_aliases.clone())
                    .await
                    .map_err(denied)?;
            }
            Some(Directory { listed: value })
                if can(RoomCanonicalAlias) && (!value || rule == JoinRule::Public) =>
            {
                privacy
                    .update_room_visibility(if value {
                        Visibility::Public
                    } else {
                        Visibility::Private
                    })
                    .await
                    .map_err(denied)?;
                listed = Some(value);
            }
            Some(EnableEncryption) if can(RoomEncryption) && !encrypted => {
                room.enable_encryption().await.map_err(denied)?;
                encrypted = true;
            }
            Some(change @ (Access { .. } | Space { .. })) if can(RoomJoinRules) => {
                let (choices, spaces) = join_choices(room.version(), &rule);
                if let Access { rule } = &change
                    && !choices.contains(rule)
                {
                    return Err(ChatError::Address);
                }
                rule = match change {
                    Access { rule } if rule == "public" => JoinRule::Public,
                    Access { rule } if rule == "invite" => JoinRule::Invite,
                    Access { rule } if rule == "knock" => JoinRule::Knock,
                    Access { rule: selected } => {
                        let (JoinRule::Restricted(r) | JoinRule::KnockRestricted(r)) = rule else {
                            return Err(ChatError::Address);
                        };
                        if selected == "restricted" {
                            JoinRule::Restricted(r)
                        } else {
                            JoinRule::KnockRestricted(r)
                        }
                    }
                    Space { id: space, allowed }
                        if spaces
                            && space != id
                            && (!allowed || self.joined(&space)?.is_space()) =>
                    {
                        update_space(rule, RoomId::parse(space).map_err(denied)?, allowed)?
                    }
                    _ => return Err(ChatError::Address),
                };
                privacy
                    .update_join_rule(rule.clone())
                    .await
                    .map_err(denied)?;
            }
            Some(History { visibility: value }) if can(RoomHistoryVisibility) => {
                visibility = match value.as_str() {
                    "shared" => HistoryVisibility::Shared,
                    "joined" => HistoryVisibility::Joined,
                    "invited" => HistoryVisibility::Invited,
                    "world_readable" if rule == JoinRule::Public && !encrypted => {
                        HistoryVisibility::WorldReadable
                    }
                    _ => return Err(ChatError::Address),
                };
                privacy
                    .update_room_history_visibility(visibility.clone())
                    .await
                    .map_err(denied)?;
            }
            _ => return Err(ChatError::Membership),
        }
        let allowed_spaces = match &rule {
            JoinRule::Restricted(r) | JoinRule::KnockRestricted(r) => r
                .allow
                .iter()
                .filter_map(|a| match a {
                    AllowRule::RoomMembership(m) => Some(m.room_id.to_string()),
                    _ => None,
                })
                .collect(),
            _ => vec![],
        };
        let (mut access_rules, can_choose_spaces) = join_choices(room.version(), &rule);
        let mut history_rules = history_choices(&rule, encrypted, &visibility);
        // Keep legacy or custom state visible without allowing it on other rooms.
        for (choices, current) in [
            (&mut access_rules, rule.as_str()),
            (&mut history_rules, visibility.as_str()),
        ] {
            if !choices.iter().any(|choice| choice == current) {
                choices.push(current.into());
            }
        }
        Ok(RoomOptions {
            access_rules,
            can_choose_spaces,
            history_rules,
            server: server.into(),
            local: local.map(|v| v.iter().map(ToString::to_string).collect()),
            main: addresses.alias.map(|a| a.to_string()),
            public: addresses
                .alt_aliases
                .iter()
                .map(ToString::to_string)
                .collect(),
            listed,
            encrypted,
            access: rule.as_str().into(),
            allowed_spaces,
            history: visibility.as_str().into(),
            can_address: can(RoomCanonicalAlias),
            can_encrypt: can(RoomEncryption),
            can_access: can(RoomJoinRules),
            can_history: can(RoomHistoryVisibility),
        })
    }
}

pub fn rule_label(rule: &str) -> &str {
    match rule {
        "invite" => tr::invite_only(),
        "public" => tr::anyone(),
        "knock" => tr::by_request(),
        "restricted" => tr::space_members(),
        "knock_restricted" => tr::by_request_or_via_spaces(),
        "invited" => tr::from_invitation(),
        "shared" => tr::members_full_history(),
        "joined" => tr::from_joining(),
        "world_readable" => tr::anyone_including_guests(),
        other => other,
    }
}

pub fn room_confirmation(
    o: &RoomOptions,
    change: &RoomChange,
    title: &str,
) -> Option<(&'static str, String)> {
    use RoomChange::*;
    let access = tr::change_access();
    let describe = |rule: &str, spaces: &[String]| {
        let label = rule_label(rule);
        if spaces.is_empty() {
            label.to_owned()
        } else {
            format!("{label} · {}", spaces.join(", "))
        }
    };
    let before = describe(&o.access, &o.allowed_spaces);
    Some(match change {
        RemoveLocal { address } => (
            tr::delete_address(),
            format!(
                "{address}\n«{title}»\n{}",
                tr::the_room_will_remain_but_the_link()
            ),
        ),
        EnableEncryption => (
            tr::enable_encryption(),
            tr::encryption_cannot_be_turned_off_once_enabled().into(),
        ),
        History { visibility } => (
            access,
            format!(
                "{}\n{} → {}\n{}",
                tr::who_can_read_history(),
                rule_label(&o.history),
                rule_label(visibility),
                tr::changes_apply_only_to_new_messages()
            ),
        ),
        Access { rule } => {
            let keep = matches!(rule.as_str(), "restricted" | "knock_restricted");
            let mut transition = format!(
                "{before} → {}",
                describe(rule, if keep { &o.allowed_spaces } else { &[] })
            );
            if !keep && !o.allowed_spaces.is_empty() {
                transition.push_str(tr::space_list_removal_note());
            }
            (access, transition)
        }
        Space { id, allowed } => {
            let mut spaces = o.allowed_spaces.clone();
            if *allowed {
                spaces.push(id.clone());
            } else {
                spaces.retain(|s| s != id);
            }
            let rule = match (
                spaces.is_empty(),
                matches!(o.access.as_str(), "knock" | "knock_restricted"),
            ) {
                (true, true) => "knock",
                (true, false) => "invite",
                (false, true) => "knock_restricted",
                (false, false) => "restricted",
            };
            (access, format!("{before} → {}", describe(rule, &spaces)))
        }
        _ => return None,
    })
}

#[uniffi::export]
pub fn room_rule_label(rule: String) -> String {
    rule_label(&rule).to_owned()
}

#[uniffi::export]
pub fn room_change_warning(
    options: RoomOptions,
    change: RoomChange,
    title: String,
) -> Option<String> {
    room_confirmation(&options, &change, &title).map(|(_, detail)| detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adding_and_removing_a_space_preserves_existing_rules() {
        let one = RoomId::parse("!a:test").unwrap();
        let two = RoomId::parse("!b:test").unwrap();
        let with_knock = update_space(JoinRule::Knock, one.clone(), true).unwrap();
        assert!(matches!(with_knock, JoinRule::KnockRestricted(_)));
        assert_eq!(
            update_space(with_knock, one.clone(), false).unwrap(),
            JoinRule::Knock
        );
        let initial = update_space(JoinRule::Invite, one.clone(), true).unwrap();
        let both = update_space(initial.clone(), two.clone(), true).unwrap();
        assert_ne!(both, initial);
        assert_eq!(update_space(both, two, false).unwrap(), initial);
        assert_eq!(update_space(initial, one, false).unwrap(), JoinRule::Invite);
    }

    #[test]
    fn choices_follow_room_version_and_privacy() {
        use ruma::RoomVersionId::*;
        assert_eq!(
            join_choices(Some(V6), &JoinRule::Invite).0,
            ["invite", "public"]
        );
        assert!(!join_choices(Some(V7), &JoinRule::Invite).1);
        assert!(join_choices(Some(V8), &JoinRule::Invite).1);
        assert!(!join_choices(Some(V9), &JoinRule::Knock).1);
        assert!(join_choices(Some(V10), &JoinRule::Knock).1);
        let history =
            |rule, encrypted| history_choices(&rule, encrypted, &HistoryVisibility::Shared);
        assert_eq!(history(JoinRule::Invite, false), ["invited", "shared"]);
        assert_eq!(history(JoinRule::Public, true), ["invited", "shared"]);
        assert_eq!(
            history(JoinRule::Public, false),
            ["shared", "world_readable"]
        );
    }

    #[test]
    fn address_promotion_keeps_the_previous_main_public() {
        let alias = |s| parse_address(s, "example.org").unwrap();
        let mut a = Addresses::new();
        a.alias = Some(alias("one"));
        a.alt_aliases.push(alias("#two:elsewhere.org"));
        assert!(set_main(&mut a, Some(alias("unknown"))).is_err());
        set_main(&mut a, Some(alias("#two:elsewhere.org"))).unwrap();
        assert_eq!(a.alt_aliases, vec![alias("#one:example.org")]);
        set_main(&mut a, None).unwrap();
        assert!(a.alias.is_none());
        assert_eq!(a.alt_aliases.len(), 2);
        for bad in ["#", "#:example.org", "foo bar", "##name"] {
            assert!(parse_address(bad, "example.org").is_err());
        }
    }
}
