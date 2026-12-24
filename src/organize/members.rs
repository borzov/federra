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
            actions.push((Unban, crate::tr("Снять блокировку", "Unban")));
        }
        return actions;
    }
    if !matches!(state, MembershipState::Join | MembershipState::Invite) {
        return actions;
    }
    if pl.user_can_kick_user(me, user) {
        actions.push((Kick, crate::tr("Исключить", "Kick")));
    }
    if pl.user_can_ban_user(me, user) {
        actions.push((Ban, crate::tr("Заблокировать", "Ban")));
    }
    let current = pl.for_user(user);
    if *state == MembershipState::Join
        && current < pl.for_user(me)
        && pl.user_can_change_user_power_level(me, user)
    {
        for (op, label) in [
            (Participant, crate::tr("Участник", "Member")),
            (Moderator, crate::tr("Модератор · 50", "Moderator · 50")),
            (
                Administrator,
                crate::tr("Администратор · 100", "Administrator · 100"),
            ),
        ] {
            let target = level(pl, op);
            if current != target && pl.for_user(me) >= target {
                actions.push((op, label));
            }
        }
    }
    actions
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
                page.row(
                    crate::tr("Личное сообщение", "Direct message"),
                    Direct { user: user.clone() },
                )
                .confirm(crate::translated_format!(
                    "Открыть личный чат с {user}?",
                    "Open a direct chat with {user}?"
                ));
            }
            for (operation, label) in allowed(&pl, me, &uid, m.membership()) {
                let warning = if operation == Administrator {
                    crate::tr(
                        " Пользователь получит полные права. Отменить это повышение может быть невозможно.",
                        " This user will have full access. You may not be able to undo this promotion.",
                    )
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
                .confirm(crate::translated_format!(
                    "{label} · {user} в {id}?{warning}",
                    "{label} · {user} in {id}?{warning}"
                ));
            }
            return Ok(page);
        }
        let mut page = Management::new(crate::tr("Участники и роли", "Members and roles"));
        page.row(
            crate::tr("Найти участника", "Find a member"),
            Members { id: id.clone() },
        )
        .ask(crate::tr("Имя или Matrix ID", "Name or Matrix ID"));
        let q = query.to_lowercase();
        let mut members = room
            .members(RoomMemberships::JOIN | RoomMemberships::BAN | RoomMemberships::INVITE)
            .await
            .map_err(denied)?;
        members.retain(|m| {
            m.name().to_lowercase().contains(&q) || m.user_id().as_str().to_lowercase().contains(&q)
        });
        members.sort_by_key(|m| m.name().to_lowercase());
        if members.is_empty() {
            page.row(crate::tr("Нет совпадений", "No matches"), Info);
        }
        if members.len() > 100 {
            page.row(
                crate::tr(
                    "Показаны первые 100. Уточните поиск.",
                    "Showing the first 100. Refine your search.",
                ),
                Info,
            );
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
            );
        }
        if pl.user_can_invite(me) {
            page.row(crate::tr("Приглашение", "Invite someone"), Invite { id })
                .ask(crate::tr("@имя:сервер", "@user:server"))
                .confirm(crate::tr("Отправить приглашение?", "Send invitation?"));
        }
        Ok(page)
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
        MembershipState::Ban => crate::tr("Заблокирован", "Banned"),
        MembershipState::Invite => crate::tr("Приглашён", "Invited"),
        MembershipState::Join => crate::tr("В комнате", "Joined"),
        _ => crate::tr("Вышел", "Left"),
    }
}
fn role(level: UserPowerLevel) -> String {
    match level {
        UserPowerLevel::Infinite => crate::tr("Создатель", "Creator").into(),
        UserPowerLevel::Int(n) => format!(
            "{} · {n}",
            match i64::from(n) {
                100 => crate::tr("Администратор", "Administrator"),
                50 => crate::tr("Модератор", "Moderator"),
                _ => crate::tr("Участник", "Member"),
            }
        ),
        _ => crate::tr("Уровень не определён", "Unknown level").into(),
    }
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
    assert!(allowed(&pl, me, me, &MembershipState::Join).is_empty());
    assert_eq!(
        allowed(&pl, me, target, &MembershipState::Ban),
        [(Unban, crate::tr("Снять блокировку", "Unban"))]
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
}
