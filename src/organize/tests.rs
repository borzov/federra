use super::*;
#[test]
fn folders_never_collide_with_archive_or_builtin_tags() {
    assert!(folder_tag("  ").is_err());
    assert!(folder_tag("a\nb").is_err());
    assert!(folder_tag(&"a".repeat(65)).is_err());
    assert!(folder_tag(&"я".repeat(64)).is_ok());
    assert_ne!(folder_tag("archive").unwrap(), ARCHIVE);
    assert_eq!(folder_tag("  Работа  ").unwrap(), "u.folder.Работа");
}
#[test]
fn widgets_cannot_execute_code_or_receive_implicit_session_data() {
    for bad in [
        "javascript:alert(1)",
        "https://u@a.org",
        "http://host",
        "https://a.org/$matrix_user_id",
        "file:///etc",
    ] {
        assert!(widget_link(bad).is_err());
    }
    assert!(widget_link("https://example.org/calendar").is_ok());
}

#[test]
fn group_edits_respect_independent_event_thresholds() {
    use ruma::{
        events::room::power_levels::RoomPowerLevelsEventContent,
        room_version_rules::AuthorizationRules, user_id,
    };
    let me = user_id!("@member:test");
    let rules = &AuthorizationRules::V11;
    let mut pl = RoomPowerLevels::new(
        RoomPowerLevelsEventContent::new(rules).into(),
        rules,
        [user_id!("@owner:test").to_owned()],
    );
    for name in [false, true] {
        pl.events.insert(
            StateEventType::RoomName.into(),
            if name { 0 } else { 50 }.into(),
        );
        for (avatar, topic) in [(false, false), (true, false), (false, true), (true, true)] {
            pl.events.insert(
                StateEventType::RoomAvatar.into(),
                if avatar { 0 } else { 50 }.into(),
            );
            pl.events.insert(
                StateEventType::RoomTopic.into(),
                if topic { 0 } else { 50 }.into(),
            );
            let access = GroupPermissions::new(&pl, me);
            assert_eq!(access.name, name);
            assert_eq!((access.avatar, access.topic), (avatar, topic));
        }
    }
}
