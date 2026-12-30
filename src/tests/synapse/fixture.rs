use crate::*;

#[cfg(test)]
pub(crate) fn device(
    port: u16,
    user: &str,
    dir: &std::path::Path,
    passphrase: &str,
    saved: Option<matrix_sdk::authentication::matrix::MatrixSession>,
) -> Session {
    device_with_password(
        port,
        user,
        dir,
        passphrase,
        saved,
        &std::env::var("ELEMENT_TEST_PASSWORD").unwrap_or_default(),
    )
}

pub(crate) fn device_with_password(
    port: u16,
    user: &str,
    dir: &std::path::Path,
    passphrase: &str,
    saved: Option<matrix_sdk::authentication::matrix::MatrixSession>,
    password: &str,
) -> Session {
    let runtime = shared_runtime().unwrap();
    let client = runtime.block_on(async {
        let client = backup::client_builder_with(Default::default())
            .handle_refresh_tokens()
            .homeserver_url(format!("http://127.0.0.1:{port}"))
            .sqlite_store(dir, Some(passphrase))
            .build()
            .await
            .unwrap();
        if let Some(saved) = saved {
            client.restore_session(saved).await.unwrap();
            return client;
        }
        client
            .matrix_auth()
            .login_username(user, password)
            .request_refresh_token()
            .send()
            .await
            .unwrap();
        client
    });
    let entry =
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
    Session {
        runtime,
        client,
        drafts: Default::default(),
        feed: Default::default(),
        store: store::Store::lock(dir.into(), entry).unwrap(),
    }
}

pub(crate) fn wait(session: &Session) {
    let feed = session.sync_feed();
    session.runtime.block_on(async {
        // A quiet /sync can take 30s while a large offline attachment is being encrypted.
        tokio::time::timeout(Duration::from_secs(45), async {
            // Outbox changes can publish the current offline state before /sync reconnects.
            loop {
                match feed.next().await {
                    Some(Connection::Online) => break,
                    Some(Connection::Offline) => continue,
                    other => panic!("sync stopped: {other:?}"),
                }
            }
        })
        .await
        .expect("sync timeout");
    });
}
