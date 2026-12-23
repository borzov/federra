use super::*;
use std::env::var;

fn device(user: &str, port: &str, dir: &std::path::Path) -> Session {
    let runtime = shared_runtime().unwrap();
    let client = runtime.block_on(async {
        let client = backup::client_builder()
            .homeserver_url(format!(
                "http://127.0.0.1:{}",
                var(port).unwrap().parse::<u16>().unwrap()
            ))
            .build()
            .await
            .unwrap();
        client
            .matrix_auth()
            .login_username(user, &var("FEDERATION_PASSWORD").unwrap())
            .send()
            .await
            .unwrap();
        client
    });
    let entry =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    let session = Session {
        runtime,
        client,
        drafts: Default::default(),
        feed: Default::default(),
        store: store::Store::lock(dir.join(user), entry).unwrap(),
    };
    let feed = session.sync_feed();
    assert_eq!(
        session.runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(30), feed.next())
                .await
                .unwrap()
        }),
        Some(Connection::Online)
    );
    session
}

#[track_caller]
fn eventually(mut ready: impl FnMut() -> bool) {
    for _ in 0..120 {
        if ready() {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    panic!("federation timeout");
}

#[test]
#[ignore = "requires scripts/test-federation.sh"]
fn encrypted_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let alice = device("alice", "ALICE_PORT", dir.path());
    let bob = device("bob", "BOB_PORT", dir.path());
    for (sender, recipient, address) in [
        (&alice, &bob, "@bob:bob.test"),
        (&bob, &alice, "@alice:alice.test"),
    ] {
        let id = sender
            .start_chat(address.into(), Some("Federation".into()))
            .unwrap();
        eventually(|| {
            recipient
                .cached_chats()
                .unwrap()
                .iter()
                .any(|r| r.id == id && r.invited)
        });
        recipient.respond_to_invite(id.clone(), true).unwrap();
        recipient.send(id.clone(), "hello".into()).unwrap();
        eventually(|| {
            sender
                .history(id.clone())
                .unwrap()
                .iter()
                .any(|p| !p.mine && p.body == "hello")
        });
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, b"private attachment").unwrap();
        crate::PreparedFile::from_path(&path)
            .unwrap()
            .enqueue(sender, &id, "notes")
            .unwrap();
        eventually(|| {
            recipient.history(id.clone()).unwrap().into_iter().any(|p| {
                !p.mine
                    && p.body == "notes"
                    && recipient.download_file(id.clone(), p.id).unwrap() == b"private attachment"
            })
        });
        if address == "@bob:bob.test" {
            let docker = |action: &str| {
                assert!(
                    std::process::Command::new("docker")
                        .arg(action)
                        .arg(var("BOB_SERVER").unwrap())
                        .status()
                        .unwrap()
                        .success()
                );
            };
            docker("pause");
            alice.send(id.clone(), "during outage".into()).unwrap();
            std::thread::sleep(Duration::from_secs(2));
            docker("unpause");
            eventually(|| {
                bob.history(id.clone())
                    .unwrap()
                    .iter()
                    .any(|p| p.body == "during outage")
            });
            for session in [&alice, &bob] {
                assert_eq!(
                    session
                        .history(id.clone())
                        .unwrap()
                        .iter()
                        .filter(|p| p.body == "during outage")
                        .count(),
                    1
                );
            }
        }
    }

    use matrix_sdk::ruma::api::client::room::create_room::v3::{Request, RoomPreset};
    for (name, preset) in [
        ("open", RoomPreset::PublicChat),
        ("closed", RoomPreset::PrivateChat),
    ] {
        let mut request = Request::new();
        request.room_alias_name = Some(name.into());
        request.preset = Some(preset);
        let room = alice
            .runtime
            .block_on(alice.client.create_room(request))
            .unwrap();
        let result = bob.start_chat(format!("#{name}:alice.test"), None);
        if name == "open" {
            assert_eq!(result.unwrap(), room.room_id().as_str());
        } else {
            assert!(matches!(result, Err(ChatError::JoinForbidden)));
        }
    }
}
