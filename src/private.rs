//! SDK custom values bypass the typed state store's encryption.
use super::*;
use matrix_sdk_store_encryption::StoreCipher;

const WRAPPED: &[u8] = b"federra.private-key.v1";
const PREFIX: &[u8] = b"FDR1:";

pub(crate) struct Records<'a> {
    pub client: &'a Client,
    pub store: &'a store::Store,
}

pub(crate) struct OwnedRecords {
    revocation_marker: Option<std::path::PathBuf>,
    client: Client,
    entry: Arc<std::sync::Mutex<keyring::Entry>>,
    record_lock: Arc<tokio::sync::Mutex<()>>,
    cipher: Arc<tokio::sync::OnceCell<StoreCipher>>,
}

impl OwnedRecords {
    async fn cipher(&self) -> Result<&StoreCipher, ChatError> {
        self.cipher
            .get_or_try_init(|| async {
                let pass = store::record_password_from(&self.entry)?;
                let db = self.client.state_store();
                if let Some(bytes) = db
                    .get_custom_value(WRAPPED)
                    .await
                    .map_err(|_| ChatError::Storage)?
                {
                    return StoreCipher::import(&pass, &bytes).map_err(|_| ChatError::Storage);
                }
                let cipher = StoreCipher::new().map_err(|_| ChatError::Storage)?;
                let bytes = cipher.export(&pass).map_err(|_| ChatError::Storage)?;
                db.set_custom_value_no_read(WRAPPED, bytes)
                    .await
                    .map_err(|_| ChatError::Storage)?;
                let saved = db
                    .get_custom_value(WRAPPED)
                    .await
                    .map_err(|_| ChatError::Storage)?
                    .ok_or(ChatError::Storage)?;
                StoreCipher::import(&pass, &saved).map_err(|_| ChatError::Storage)
            })
            .await
    }

    pub async fn persist_revocation(&self) -> Result<(), ChatError> {
        self.persist_lock(sync::REVOKED).await
    }

    pub async fn persist_lock(&self, marker: &[u8]) -> Result<(), ChatError> {
        if self.write_flag(marker).await.is_ok() {
            return Ok(());
        }
        // No keychain or SQLite access needed. The empty file belongs to this
        // device directory only and is removed with it on explicit deletion.
        let path = self.revocation_marker.as_ref().ok_or(ChatError::Storage)?;
        let path = if marker == sync::REAUTH {
            path.with_file_name("reauth")
        } else {
            path.clone()
        };
        match std::fs::File::create_new(path) {
            Ok(file) => file.sync_all().map_err(|_| ChatError::Storage),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(_) => Err(ChatError::Storage),
        }
    }

    async fn write_flag(&self, key: &[u8]) -> Result<(), ChatError> {
        let _guard = self.record_lock.lock().await;
        let cipher = self.cipher().await?;
        let sealed = seal(cipher, key, b"true")?;
        if open(cipher, key, &sealed)? != b"true" {
            return Err(ChatError::Storage);
        }
        self.client
            .state_store()
            .set_custom_value_no_read(key, sealed)
            .await
            .map_err(|_| ChatError::Storage)
    }
}

impl Session {
    pub(crate) fn records(&self) -> Records<'_> {
        Records {
            client: &self.client,
            store: &self.store,
        }
    }

    pub(crate) fn owned_records(&self) -> OwnedRecords {
        OwnedRecords {
            revocation_marker: self.store.revocation_marker.get().cloned(),
            client: self.client.clone(),
            entry: self.store.entry.clone(),
            record_lock: self.store.record_lock.clone(),
            cipher: self.store.cipher.clone(),
        }
    }
}

fn seal(cipher: &StoreCipher, key: &[u8], data: &[u8]) -> Result<Vec<u8>, ChatError> {
    let mut bytes = PREFIX.to_vec();
    bytes.extend(
        cipher
            .encrypt_value(&(key, data))
            .map_err(|_| ChatError::Storage)?,
    );
    Ok(bytes)
}

fn open(cipher: &StoreCipher, key: &[u8], bytes: &[u8]) -> Result<Vec<u8>, ChatError> {
    let (name, data): (Vec<u8>, Vec<u8>) = cipher
        .decrypt_value(bytes.strip_prefix(PREFIX).ok_or(ChatError::Storage)?)
        .map_err(|_| ChatError::Storage)?;
    if name != key {
        return Err(ChatError::Storage);
    }
    Ok(data)
}

impl Records<'_> {
    async fn cipher(&self) -> Result<&StoreCipher, ChatError> {
        self.store
            .cipher
            .get_or_try_init(|| async {
                let pass = self.store.record_password()?;
                let db = self.client.state_store();
                if let Some(bytes) = db
                    .get_custom_value(WRAPPED)
                    .await
                    .map_err(|_| ChatError::Storage)?
                {
                    return StoreCipher::import(&pass, &bytes).map_err(|_| ChatError::Storage);
                }
                let cipher = StoreCipher::new().map_err(|_| ChatError::Storage)?;
                let bytes = cipher.export(&pass).map_err(|_| ChatError::Storage)?;
                db.set_custom_value_no_read(WRAPPED, bytes)
                    .await
                    .map_err(|_| ChatError::Storage)?;
                let saved = db
                    .get_custom_value(WRAPPED)
                    .await
                    .map_err(|_| ChatError::Storage)?
                    .ok_or(ChatError::Storage)?;
                StoreCipher::import(&pass, &saved).map_err(|_| ChatError::Storage)
            })
            .await
    }

    pub async fn read(&self, key: &[u8]) -> Result<Option<Vec<u8>>, ChatError> {
        let _guard = self.store.record_lock.lock().await;
        let Some(raw) = self
            .client
            .state_store()
            .get_custom_value(key)
            .await
            .map_err(|_| ChatError::Storage)?
        else {
            return Ok(None);
        };
        if raw.starts_with(PREFIX) {
            return open(self.cipher().await?, key, &raw).map(Some);
        }
        // Keep the original JSON bytes, including fields from other client versions.
        serde_json::from_slice::<serde::de::IgnoredAny>(&raw).map_err(|_| ChatError::Storage)?;
        self.replace(key, &raw).await?;
        Ok(Some(raw))
    }

    pub async fn write(&self, key: &[u8], data: &[u8]) -> Result<(), ChatError> {
        let _guard = self.store.record_lock.lock().await;
        self.replace(key, data).await
    }

    pub async fn read_flag(&self, key: &[u8]) -> Result<bool, ChatError> {
        let _guard = self.store.record_lock.lock().await;
        let Some(raw) = self
            .client
            .state_store()
            .get_custom_value(key)
            .await
            .map_err(|_| ChatError::Storage)?
        else {
            return Ok(false);
        };
        if raw.starts_with(PREFIX) {
            let plain = open(self.cipher().await?, key, &raw)?;
            return Ok(plain == b"true" || plain == [1]);
        }
        if raw == [1] || raw == b"true" {
            self.replace(key, b"true").await?;
            return Ok(true);
        }
        Err(ChatError::Storage)
    }

    #[cfg(test)]
    pub async fn write_flag(&self, key: &[u8]) -> Result<(), ChatError> {
        let _guard = self.store.record_lock.lock().await;
        self.replace(key, b"true").await
    }

    pub async fn remove(&self, key: &[u8]) -> Result<(), ChatError> {
        let _guard = self.store.record_lock.lock().await;
        self.client
            .state_store()
            .remove_custom_value(key)
            .await
            .map_err(|_| ChatError::Storage)?;
        Ok(())
    }

    async fn replace(&self, key: &[u8], data: &[u8]) -> Result<(), ChatError> {
        let cipher = self.cipher().await?;
        let sealed = seal(cipher, key, data)?;
        if open(cipher, key, &sealed)? != data {
            return Err(ChatError::Storage);
        }
        self.client
            .state_store()
            .set_custom_value_no_read(key, sealed)
            .await
            .map_err(|_| ChatError::Storage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_record_round_trip() {
        let cipher = StoreCipher::new().unwrap();
        let data = br#"{"id":"private-marker-183","unknown":true}"#;
        let sealed = seal(&cipher, b"prefs", data).unwrap();
        assert!(!sealed.windows(7).any(|s| s == b"private"));
        assert_eq!(open(&cipher, b"prefs", &sealed).unwrap(), data);
        assert!(open(&cipher, b"other", &sealed).is_err());
        assert!(open(&StoreCipher::new().unwrap(), b"prefs", &sealed).is_err());
    }
}
