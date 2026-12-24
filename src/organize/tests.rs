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

#[test]
fn blocking_preserves_server_list_and_sync_updates_actions() {
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use ruma::events::GlobalAccountDataEventType::IgnoredUserList;
    use serde_json::json;
    let runtime = shared_runtime().unwrap();
    let (server, client) = runtime.block_on(async {
        let server = MatrixMockServer::new().await;
        let client = server
            .client_builder()
            .server_versions(vec![ruma::api::MatrixVersion::V1_14])
            .build()
            .await;
        (server, client)
    });
    let dir = tempfile::tempdir().unwrap();
    let entry =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    let session = Session {
        client,
        runtime,
        store: store::Store::lock(dir.path().into(), entry).unwrap(),
        drafts: Default::default(),
        feed: Default::default(),
    };
    let me = session.client.user_id().unwrap();
    let user = ruma::user_id!("@other:example.org");
    let block = |user: &UserId, blocked| Manage::Block {
        user: user.to_string(),
        blocked,
    };
    assert!(session.manage(block(me, true), String::new()).is_err());
    let mut page = Management::new("");
    page.user_actions(&session.client, me);
    assert!(page.rows.is_empty());
    page.user_actions(&session.client, user);
    assert_eq!(page.rows[0].action, block(user, true));
    let report = &page.rows[1];
    assert!(
        report
            .confirmation
            .as_ref()
            .unwrap()
            .contains(user.as_str())
    );
    assert!(session.manage(report.action.clone(), "  ".into()).is_err());
    session.runtime.block_on(async {
        server
            .mock_report_user()
            .with_reason("spam")
            .ok()
            .expect(1)
            .mount()
            .await;
    });
    session
        .manage(report.action.clone(), " spam ".into())
        .unwrap();
    let other = json!({"ignored_users":{"@another:example.org":{}}});
    let both = json!({"ignored_users":{"@another:example.org":{},(user.as_str()):{}}});
    for (blocked, before, after) in [(true, &other, &both), (false, &both, &other)] {
        session.runtime.block_on(async {
            server
                .mock_get_global_account_data(me, &IgnoredUserList)
                .ok_json(before)
                .mock_once()
                .mount()
                .await;
            server
                .mock_set_global_account_data(me, &IgnoredUserList)
                .body_json(after)
                .ok()
                .mock_once()
                .mount()
                .await;
        });
        session.manage(block(user, blocked), String::new()).unwrap();
        session.runtime.block_on(async {
            server
                .mock_sync()
                .ok_json(
                    json!({"next_batch":blocked.to_string(),"account_data":{"events":[
                        {"type":"m.ignored_user_list","content":after}
                    ]}}),
                )
                .mock_once()
                .mount()
                .await;
            session.client.sync_once(Default::default()).await.unwrap();
        });
        let page = session.manage(Manage::BlockedUsers, String::new()).unwrap();
        assert_eq!(
            page.rows.iter().any(|r| r.action == block(user, false)),
            blocked
        );
        let ids = organize::blocked_users(&session.client);
        let mut edits = edits::Edits::new(&ids);
        let event = serde_json::from_value(
            json!({"sender":user,"event_id":"$msg","origin_server_ts":123,
            "type":"m.room.message","content":{"body":"private","msgtype":"m.text"}}),
        )
        .unwrap();
        assert_eq!(edits.project(event, me).is_none(), blocked);
    }
}
