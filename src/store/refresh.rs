//! Serialize token replacement with local logout. A late callback must never recreate a device.
use super::*;
use std::sync::{Mutex, Weak};

impl Store {
    pub(super) fn saved(&self) -> Result<Option<Saved>, ChatError> {
        let entry = self.entry.lock().map_err(|_| ChatError::Storage)?;
        read(&entry)
    }

    pub(super) fn save(&self, saved: &Saved) -> Result<(), ChatError> {
        let entry = self.entry.lock().map_err(|_| ChatError::Storage)?;
        saved.save(&entry)
    }

    pub(super) fn track_tokens(&self, client: &Client, folder: Uuid) -> Result<(), ChatError> {
        let entry = Arc::downgrade(&self.entry);
        let reload = entry.clone();
        client
            .set_session_callbacks(
                Box::new(move |_| {
                    let entry = reload.upgrade().ok_or(ChatError::Storage)?;
                    let guard = entry.lock().map_err(|_| ChatError::Storage)?;
                    Ok(read(&guard)?
                        .filter(|s| s.folder == folder)
                        .ok_or(ChatError::Storage)?
                        .session
                        .tokens)
                }),
                Box::new(move |client| {
                    if let Err(error) = persist(&entry, folder, &client) {
                        // SDK keeps the rotated tokens in memory even if the keychain is locked.
                        let entry = entry.clone();
                        let client = client.downgrade();
                        tokio::spawn(retry_save(entry, folder, client));
                        return Err(error.into());
                    }
                    Ok(())
                }),
            )
            .map_err(|_| ChatError::Storage)
    }
}

fn persist(entry: &Weak<Mutex<Entry>>, folder: Uuid, client: &Client) -> Result<(), ChatError> {
    let Some(entry) = entry.upgrade() else {
        return Ok(());
    };
    let guard = entry.lock().map_err(|_| ChatError::Storage)?;
    let Some(mut saved) = read(&guard)?.filter(|s| s.folder == folder) else {
        return Ok(());
    };
    // Read under the same lock so an older retry cannot overwrite a newer rotation.
    saved.session.tokens = client.session_tokens().ok_or(ChatError::Storage)?;
    saved.save(&guard)
}

async fn retry_save(entry: Weak<Mutex<Entry>>, folder: Uuid, client: matrix_sdk::WeakClient) {
    for delay in [1, 3, 10, 30] {
        tokio::time::sleep(Duration::from_secs(delay)).await;
        let Some(client) = client.get() else { return };
        if persist(&entry, folder, &client).is_ok() {
            return;
        }
    }
    eprintln!(
        "{}",
        crate::tr(
            "Не удалось сохранить обновлённую сессию. После перезапуска может потребоваться вход.",
            "Could not save your updated session. Sign-in may be required after restarting."
        )
    );
}
