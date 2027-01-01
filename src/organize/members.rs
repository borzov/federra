use super::*;
use Moderation::*;

fn allowed(
    pl: &RoomPowerLevels,
    me: &UserId,
    user: &UserId,
    state: &MembershipState,
) -> Vec<(Moderation, &'static str)> {
    let mut actions = vec![];
    if me == user {
        return actions;
    }
    if *state == MembershipState::Ban {
        if pl.user_can_unban_user(me, user) {
            actions.push((Unban, crate::tr::unban()));
        }
        return actions;
    }
    if !matches!(state, MembershipState::Join | MembershipState::Invite) {
        return actions;
    }
    if pl.user_can_kick_user(me, user) {
        actions.push((Kick, crate::tr::kick()));
    }
    if pl.user_can_ban_user(me, user) {
        actions.push((Ban, crate::tr::ban()));
    }
    let current = pl.for_user(user);
    if *state == MembershipState::Join
        && current < pl.for_user(me)
        && pl.user_can_change_user_power_level(me, user)
    {
        for (op, label) in [
            (Participant, crate::tr::member()),
            (Moderator, crate::tr::moderator_50()),
            (Administrator, crate::tr::administrator_100()),
        ] {
            let target = level(pl, op);
            if current != target && pl.for_user(me) >= target {
                actions.push((op, label));
            }
        }
    }
    actions
}
fn can_transfer(power: &RoomPowerLevels, me: &UserId) -> bool {
    power.for_user(me) == ruma::Int::from(100)
}

fn level(pl: &RoomPowerLevels, op: Moderation) -> ruma::Int {
    match op {
        Participant => pl.users_default,
        Moderator => 50.into(),
        Administrator => 100.into(),
        _ => unreachable!(),
    }
}

impl Session {
    pub(super) async fn people(
        &self,
        id: String,
        user: Option<String>,
        query: &str,
    ) -> Result<Management, ChatError> {
        use Manage::*;
        let room = self.joined(&id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let pl = room.power_levels().await.map_err(denied)?;
        if let Some(user) = user {
            let uid = UserId::parse(&user).map_err(denied)?;
            let m = room
                .get_member(&uid)
                .await
                .map_err(denied)?
                .ok_or(ChatError::Membership)?;
            let mut page = Management::new(m.name());
            page.row(user.clone(), Info);
            page.row(
                format!(
                    "{} · {}",
                    role(pl.for_user(&uid)),
                    membership(m.membership())
                ),
                Info,
            );
            if me != uid {
                page.row(crate::tr::direct_message(), Direct { user: user.clone() })
                    .confirm(crate::tr::open_a_direct_chat_with_user(&user));
            }
            page.user_actions(&self.client, &uid);
            for (operation, label) in allowed(&pl, me, &uid, m.membership()) {
                if operation == Kick
                    && room.is_space()
                    && *m.membership() == MembershipState::Invite
                {
                    page.row(
                        tr::spaces_revoke(),
                        RevokeInvite {
                            id: id.clone(),
                            user: user.clone(),
                        },
                    )
                    .confirm(format!("{} · {user}", tr::spaces_revoke()));
                    continue;
                }
                if operation == Administrator && room.is_space() {
                    if pl.for_user(me) == UserPowerLevel::Infinite {
                        page.row(tr::space_owner_fixed(), Info);
                    } else if can_transfer(&pl, me) {
                        page.row(
                            tr::space_transfer(),
                            TransferSpace {
                                id: id.clone(),
                                user: user.clone(),
                            },
                        )
                        .confirm(tr::space_transfer_warning(&user));
                    }
                }
                let warning = if operation == Administrator {
                    crate::tr::this_user_will_have_full_access_you()
                } else {
                    ""
                };
                page.row(
                    label,
                    Moderate {
                        id: id.clone(),
                        user: user.clone(),
                        operation,
                    },
                )
                .confirm(crate::tr::role_change_confirmation(
                    &label, &user, &id, &warning,
                ));
            }
            return Ok(page);
        }
        let mut page = Management::new(crate::tr::members_and_roles());
        page.row(crate::tr::find_a_member(), Members { id: id.clone() })
            .ask(crate::tr::name_or_matrix_id());
        let q = query.to_lowercase();
        let mut members = room
            .members(RoomMemberships::JOIN | RoomMemberships::BAN | RoomMemberships::INVITE)
            .await
            .map_err(denied)?;
        members.retain(|m| {
            m.name().to_lowercase().contains(&q) || m.user_id().as_str().to_lowercase().contains(&q)
        });
        members.sort_by_cached_key(|m| {
            (
                std::cmp::Reverse(role_rank(pl.for_user(m.user_id()))),
                m.name().to_lowercase(),
            )
        });
        if members.is_empty() {
            page.row(crate::tr::no_search_matches(), Info);
        }
        if members.len() > 100 {
            page.row(crate::tr::showing_the_first_100_refine_your_search(), Info);
        }
        for m in members.into_iter().take(100) {
            let label = format!(
                "{} · {} · {} · {}",
                m.name(),
                m.user_id(),
                role(pl.for_user(m.user_id())),
                membership(m.membership())
            );
            page.row(
                label,
                Member {
                    id: id.clone(),
                    user: m.user_id().to_string(),
                },
            )
            .member = Some(MemberBadge {
                name: crate::security::sanitize_display_text(m.name()),
                role: role_name(pl.for_user(m.user_id())).into(),
                rank: role_rank(pl.for_user(m.user_id())),
                state: (*m.membership() != MembershipState::Join)
                    .then(|| membership(m.membership()).to_owned()),
                invited: *m.membership() == MembershipState::Invite,
            });
        }
        if pl.user_can_invite(me) {
            page.row(crate::tr::invite_someone(), Invite { id })
                .ask(crate::tr::user_server())
                .confirm(crate::tr::send_invitation());
        }
        Ok(page)
    }

    pub(super) async fn revoke_invite(&self, id: &str, user: &str) -> Result<(), ChatError> {
        let room = self.space(id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let uid = UserId::parse(user).map_err(|_| ChatError::Address)?;
        let power = room.power_levels().await.map_err(denied)?;
        if uid == me || !power.user_can_kick_user(me, &uid) {
            return Err(ChatError::Membership);
        }
        // A stale invitation must not turn into a kick after the invitee joined.
        let request = ruma::api::client::state::get_state_event_for_key::v3::Request::new(
            room.room_id().to_owned(),
            StateEventType::RoomMember,
            uid.to_string(),
        );
        let response = self.client.send(request).await.map_err(spaces::failure)?;
        let state: serde_json::Value = serde_json::from_str(response.event_or_content.get())
            .map_err(|_| ChatError::Network)?;
        if state["membership"] != "invite" {
            return Err(ChatError::Membership);
        }
        room.kick_user(&uid, None)
            .await
            .map_err(spaces::failure)
            .map_err(spaces::uncertain_write)
    }

    pub(super) async fn transfer_space(&self, id: &str, user: &str) -> Result<(), ChatError> {
        let room = self.space(id)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let target = UserId::parse(user).map_err(denied)?;
        let member = room
            .get_member(&target)
            .await
            .map_err(denied)?
            .ok_or(ChatError::MissingRoom)?;
        let power = room.power_levels().await.map_err(denied)?;
        if !can_transfer(&power, me)
            || !allowed(&power, me, &target, member.membership())
                .iter()
                .any(|(op, _)| *op == Administrator)
        {
            return Err(ChatError::Membership);
        }
        room.update_power_levels(vec![(&target, 100.into()), (me, 50.into())])
            .await
            .map_err(spaces::failure)
            .map_err(spaces::uncertain_write)?;
        Ok(())
    }

    pub(super) async fn moderate(
        &self,
        id: String,
        user: String,
        operation: Moderation,
    ) -> Result<(), ChatError> {
        let r = self.joined(&id)?;
        let uid = UserId::parse(user).map_err(denied)?;
        let me = self.client.user_id().ok_or(ChatError::Login)?;
        let m = r
            .get_member(&uid)
            .await
            .map_err(denied)?
            .ok_or(ChatError::Membership)?;
        let pl = r.power_levels().await.map_err(denied)?;
        if !allowed(&pl, me, &uid, m.membership())
            .iter()
            .any(|(op, _)| *op == operation)
        {
            return Err(ChatError::Membership);
        }
        match operation {
            Kick => r.kick_user(&uid, None).await,
            Ban => r.ban_user(&uid, None).await,
            Unban => r.unban_user(&uid, None).await,
            _ => r
                .update_power_levels(vec![(&uid, level(&pl, operation))])
                .await
                .map(|_| ()),
        }
        .map_err(denied)
    }
}
fn membership(state: &MembershipState) -> &'static str {
    match state {
        MembershipState::Ban => crate::tr::banned(),
        MembershipState::Invite => crate::tr::invited(),
        MembershipState::Join => crate::tr::joined(),
        _ => crate::tr::left(),
    }
}
fn role_rank(level: UserPowerLevel) -> i64 {
    match level {
        UserPowerLevel::Infinite => i64::MAX,
        UserPowerLevel::Int(n) if matches!(i64::from(n), 50 | 100) => n.into(),
        _ => 0,
    }
}

pub(super) fn role_name(level: UserPowerLevel) -> &'static str {
    match level {
        UserPowerLevel::Infinite => crate::tr::creator(),
        UserPowerLevel::Int(n) => match i64::from(n) {
            100 => crate::tr::administrator(),
            50 => crate::tr::moderator(),
            _ => crate::tr::member(),
        },
        _ => crate::tr::unknown_level(),
    }
}

fn role(level: UserPowerLevel) -> String {
    match level {
        UserPowerLevel::Int(n) => format!("{} · {n}", role_name(level)),
        _ => role_name(level).into(),
    }
}

#[test]
fn custom_levels_do_not_raise_the_member_section() {
    let rank = |n: i32| role_rank(UserPowerLevel::Int(n.into()));
    assert_eq!(rank(75), rank(0));
    assert!(rank(50) > rank(75));
    assert!(rank(100) > rank(50));
}

#[test]
fn permissions_use_real_thresholds_and_protect_peers_and_creators() {
    use ruma::{
        events::room::power_levels::RoomPowerLevelsEventContent,
        room_version_rules::AuthorizationRules, user_id,
    };
    let me = user_id!("@a:test");
    let target = user_id!("@b:test");
    let rules = &AuthorizationRules::V11;
    let mut pl = RoomPowerLevels::new(
        RoomPowerLevelsEventContent::new(rules).into(),
        rules,
        [me.to_owned()],
    );
    let can = |pl: &RoomPowerLevels, op| {
        allowed(pl, me, target, &MembershipState::Join)
            .iter()
            .any(|a| a.0 == op)
    };
    assert!(!can(&pl, Kick));
    pl.users.insert(me.into(), 50.into());
    assert!(can(&pl, Kick) && can(&pl, Ban) && !can(&pl, Administrator));
    pl.users.insert(target.into(), 50.into());
    assert!(allowed(&pl, me, target, &MembershipState::Join).is_empty());
    pl.users.insert(me.into(), 100.into());
    assert!(can(&pl, Participant) && can(&pl, Administrator));
    assert!(can_transfer(&pl, me));
    assert!(allowed(&pl, me, me, &MembershipState::Join).is_empty());
    assert_eq!(
        allowed(&pl, me, target, &MembershipState::Ban),
        [(Unban, crate::tr::unban())]
    );
    pl.users_default = 12.into();
    assert_eq!(level(&pl, Participant), ruma::Int::from(12));
    let rules = &AuthorizationRules::V12;
    let pl = RoomPowerLevels::new(
        RoomPowerLevelsEventContent::new(rules).into(),
        rules,
        [target.to_owned()],
    );
    assert!(allowed(&pl, me, target, &MembershipState::Join).is_empty());
    assert!(!can_transfer(&pl, target));
}
