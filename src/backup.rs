//! First-time setup only. Never reset an existing recovery key.
use super::*;
use matrix_sdk::encryption::{BackupDownloadStrategy, EncryptionSettings};
use matrix_sdk::ruma::{
    api::client::backup::get_latest_backup_info,
    events::{EventContentFromType, secret_storage::key::SecretStorageKeyEventContent},
};
use matrix_sdk_crypto::secret_storage::SecretStorageKey;

#[cfg(test)]
pub(super) fn client_builder() -> matrix_sdk::ClientBuilder {
    client_builder_with(crate::security::DangerZoneSettings::default())
}

pub(super) fn client_builder_with(
    danger: crate::security::DangerZoneSettings,
) -> matrix_sdk::ClientBuilder {
    // An invitation alone does not grant consent to share encrypted history.
    Client::builder()
        .with_enable_share_history_on_invite(false)
        .with_room_key_recipient_strategy(danger.collect_strategy())
        .with_decryption_settings(danger.decryption_settings())
        .with_encryption_settings(EncryptionSettings {
            auto_enable_cross_signing: true,
            backup_download_strategy: BackupDownloadStrategy::AfterDecryptionFailure,
            ..Default::default()
        })
}

#[derive(uniffi::Object)]
pub struct BackupDraft {
    session: Arc<Session>,
    key: SecretStorageKey,
}

impl std::fmt::Debug for BackupDraft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupDraft")
            .field("key", &"[REDACTED]")
            .finish()
    }
}

const PENDING: &[u8] = b"org.element-native.backup-setup.v1";
static SETUP: std::sync::Mutex<()> = std::sync::Mutex::new(());

// Save only Matrix's public key description. Resuming requires the user's original key.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Pending {
    id: String,
    description: serde_json::Value,
    version: Option<String>,
}

impl Pending {
    fn new(key: &SecretStorageKey) -> Result<Self, ChatError> {
        Ok(Self {
            id: key.key_id().to_owned(),
            description: serde_json::to_value(key.event_content())
                .map_err(|_| ChatError::Storage)?,
            version: None,
        })
    }

    async fn read(
        client: &Client,
        records: Option<&private::Records<'_>>,
    ) -> Result<Option<Self>, ChatError> {
        let bytes = match records {
            Some(records) => records.read(PENDING).await?,
            None => client
                .state_store()
                .get_custom_value(PENDING)
                .await
                .map_err(|_| ChatError::Storage)?,
        };
        bytes
            .map(|bytes| serde_json::from_slice(&bytes).map_err(|_| ChatError::Storage))
            .transpose()
    }

    pub(super) async fn save(
        &self,
        client: &Client,
        records: Option<&private::Records<'_>>,
    ) -> Result<(), ChatError> {
        let bytes = serde_json::to_vec(self).map_err(|_| ChatError::Storage)?;
        match records {
            Some(records) => records.write(PENDING, &bytes).await?,
            None => {
                client
                    .state_store()
                    .set_custom_value(PENDING, bytes)
                    .await
                    .map_err(|_| ChatError::Storage)?;
            }
        }
        Ok(())
    }

    fn key(&self, input: &str) -> Result<SecretStorageKey, ChatError> {
        let raw =
            serde_json::value::to_raw_value(&self.description).map_err(|_| ChatError::Storage)?;
        let content = SecretStorageKeyEventContent::from_parts(
            &format!("m.secret_storage.key.{}", self.id),
            &raw,
        )
        .map_err(|_| ChatError::Storage)?;
        SecretStorageKey::from_account_data(input, content).map_err(|_| ChatError::Recovery)
    }

    async fn connect(
        &mut self,
        client: &Client,
        records: Option<&private::Records<'_>>,
    ) -> Result<(), ChatError> {
        let encryption = client.encryption();
        let current = version(client).await?;
        if self.version.is_some() && self.version != current {
            return Err(ChatError::BackupExists);
        }
        encryption.wait_for_e2ee_initialization_tasks().await;
        let active = encryption.backups().are_enabled().await;
        if current.is_some() != active {
            return Err(ChatError::BackupSetup);
        }
        if self.version.is_none() {
            if !active {
                if default_key(client).await?.is_some() {
                    return Err(ChatError::BackupExists);
                }
                encryption
                    .recovery()
                    .enable_backup()
                    .await
                    .map_err(|_| ChatError::BackupSetup)?;
            }
            self.version = Some(version(client).await?.ok_or(ChatError::BackupSetup)?);
            self.save(client, records).await?;
        }
        Ok(())
    }

    async fn finish(
        &self,
        client: &Client,
        records: Option<&private::Records<'_>>,
        key: &SecretStorageKey,
    ) -> Result<(), ChatError> {
        let encryption = client.encryption();
        match default_key(client).await? {
            Some(id) if id != self.id => return Err(ChatError::BackupExists),
            Some(_) => {
                // The server accepted the last write but its response was lost.
                encryption
                    .secret_storage()
                    .open_secret_store(&key.to_base58())
                    .await
                    .map_err(|_| ChatError::BackupSetup)?;
            }
            None => {
                encryption
                    .recovery()
                    .enable()
                    .with_key(key)
                    .await
                    .map_err(|_| ChatError::BackupSetup)?;
            }
        }
        Self::clear(client, records).await
    }

    async fn clear(
        client: &Client,
        records: Option<&private::Records<'_>>,
    ) -> Result<(), ChatError> {
        match records {
            Some(records) => records.remove(PENDING).await?,
            None => {
                client
                    .state_store()
                    .remove_custom_value(PENDING)
                    .await
                    .map_err(|_| ChatError::Storage)?;
            }
        }
        Ok(())
    }
}

async fn version(client: &Client) -> Result<Option<String>, ChatError> {
    match client
        .send(get_latest_backup_info::v3::Request::new())
        .await
    {
        Ok(info) => Ok(Some(info.version)),
        Err(e) if matches!(e.client_api_error_kind(), Some(ErrorKind::NotFound)) => Ok(None),
        Err(_) => Err(ChatError::Network),
    }
}

async fn default_key(client: &Client) -> Result<Option<String>, ChatError> {
    client
        .encryption()
        .secret_storage()
        .fetch_default_key_id()
        .await
        .map_err(|_| ChatError::Network)?
        .map(|raw| {
            raw.deserialize()
                .map(|k| k.key_id)
                .map_err(|_| ChatError::BackupExists)
        })
        .transpose()
}

async fn check_empty(client: &Client) -> Result<(), ChatError> {
    if default_key(client).await?.is_some() || version(client).await?.is_some() {
        return Err(ChatError::BackupExists);
    }
    Ok(())
}

#[uniffi::export]
impl Session {
    pub fn prepare_backup(self: Arc<Self>) -> Result<Arc<BackupDraft>, ChatError> {
        self.runtime.block_on(async {
            if Pending::read(&self.client, Some(&self.records()))
                .await?
                .is_some()
            {
                return Err(ChatError::BackupPending);
            }
            check_empty(&self.client).await
        })?;
        Ok(Arc::new(BackupDraft {
            session: self,
            key: SecretStorageKey::new(),
        }))
    }

    /// Only offer an existing recovery key. Never create or reset a backup here.
    pub fn needs_recovery(&self) -> Result<bool, ChatError> {
        self.runtime.block_on(async {
            if Pending::read(&self.client, Some(&self.records()))
                .await?
                .is_some()
            {
                return Ok(true);
            }
            let encryption = self.client.encryption();
            encryption.wait_for_e2ee_initialization_tasks().await;
            if encryption.backups().are_enabled().await {
                return Ok(false);
            }
            Ok(default_key(&self.client).await?.is_some())
        })
    }

    pub fn recover_keys(&self, key: String) -> Result<(), ChatError> {
        let key = key.trim();
        if key.is_empty() {
            return Err(ChatError::Recovery);
        }
        let _guard = SETUP.try_lock().map_err(|_| ChatError::InUse)?;
        self.runtime.block_on(async {
            let records = self.records();
            let pending = Pending::read(&self.client, Some(&records)).await?;
            if let Some(mut pending) = pending
                && default_key(&self.client).await?.is_none()
            {
                let key = pending.key(key)?;
                pending.connect(&self.client, Some(&records)).await?;
                pending.finish(&self.client, Some(&records), &key).await?;
                return self.upload().await;
            }
            // A published key can also belong to a newer setup on another device.
            // Only a successful SDK recovery may supersede our unfinished draft.
            self.client
                .encryption()
                .recovery()
                .recover(key)
                .await
                .map_err(|_| ChatError::Recovery)?;
            Pending::clear(&self.client, Some(&records)).await
        })
    }

    pub fn wait_for_backup(&self) -> Result<(), ChatError> {
        self.runtime.block_on(async {
            if Pending::read(&self.client, Some(&self.records()))
                .await?
                .is_some()
            {
                return Err(ChatError::BackupPending);
            }
            self.upload().await
        })
    }
}

impl Session {
    pub fn backup_exists(&self) -> Result<bool, ChatError> {
        self.runtime.block_on(async {
            if Pending::read(&self.client, Some(&self.records()))
                .await?
                .is_some()
            {
                return Err(ChatError::BackupPending);
            }
            Ok(version(&self.client).await?.is_some())
        })
    }

    async fn upload(&self) -> Result<(), ChatError> {
        let backups = self.client.encryption().backups();
        if !backups.are_enabled().await {
            return Err(ChatError::BackupInactive);
        }
        backups
            .wait_for_steady_state()
            .await
            .map_err(|_| ChatError::BackupUpload)
    }
}

impl BackupDraft {
    pub(super) async fn start(&self) -> Result<Pending, ChatError> {
        let client = &self.session.client;
        let records = self.session.records();
        let mut pending = if let Some(pending) = Pending::read(client, Some(&records)).await? {
            if pending.id != self.key.key_id() {
                return Err(ChatError::BackupExists);
            }
            pending
        } else {
            check_empty(client).await?;
            let pending = Pending::new(&self.key)?;
            pending.save(client, Some(&records)).await?;
            pending
        };
        pending.connect(client, Some(&records)).await?;
        Ok(pending)
    }
}

#[uniffi::export]
impl BackupDraft {
    pub fn key(&self) -> String {
        self.key.to_base58()
    }

    /// Call after the user has stored the key.
    pub fn enable(&self) -> Result<(), ChatError> {
        let _guard = SETUP.try_lock().map_err(|_| ChatError::InUse)?;
        self.session.runtime.block_on(async {
            let records = self.session.records();
            self.start()
                .await?
                .finish(&self.session.client, Some(&records), &self.key)
                .await
        })
    }
}

#[uniffi::export]
impl Session {
    pub fn export_key_file(&self, passphrase: String) -> Result<Vec<u8>, ChatError> {
        let file = tempfile::NamedTempFile::new().map_err(|_| ChatError::Storage)?;
        self.export_room_keys(file.path().to_owned(), passphrase)?;
        std::fs::read(file.path()).map_err(|_| ChatError::Storage)
    }

    pub fn import_key_file(&self, data: Vec<u8>, passphrase: String) -> Result<u64, ChatError> {
        let file = tempfile::NamedTempFile::new().map_err(|_| ChatError::Storage)?;
        std::fs::write(file.path(), data).map_err(|_| ChatError::Storage)?;
        self.import_room_keys(file.path().to_owned(), passphrase)
    }
}

impl Session {
    pub fn export_room_keys(
        &self,
        path: std::path::PathBuf,
        passphrase: String,
    ) -> Result<(), ChatError> {
        if passphrase.trim().is_empty() {
            return Err(ChatError::Recovery);
        }
        self.runtime.block_on(async {
            self.client
                .encryption()
                .export_room_keys(path.clone(), &passphrase, |_| true)
                .await
                .map_err(|_| ChatError::Storage)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            }
            Ok(())
        })
    }

    pub fn import_room_keys(
        &self,
        path: std::path::PathBuf,
        passphrase: String,
    ) -> Result<u64, ChatError> {
        if passphrase.trim().is_empty() {
            return Err(ChatError::Recovery);
        }
        self.runtime.block_on(async {
            let result = self
                .client
                .encryption()
                .import_room_keys(path, &passphrase)
                .await
                .map_err(|_| ChatError::Recovery)?;
            Ok(result.imported_count as u64)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matrix_sdk::test_utils::mocks::MatrixMockServer;

    #[test]
    fn interrupted_setup_uses_only_public_metadata_and_refuses_a_replaced_version() {
        Runtime::new().unwrap().block_on(async {
            let server = MatrixMockServer::new().await;
            let client = server.client_builder().build().await;
            client
                .encryption()
                .wait_for_e2ee_initialization_tasks()
                .await;
            let key = SecretStorageKey::new();
            let mut pending = Pending::new(&key).unwrap();
            pending.version = Some("older".to_owned());
            pending.save(&client, None).await.unwrap();
            let stored = client
                .state_store()
                .get_custom_value(PENDING)
                .await
                .unwrap()
                .unwrap();
            let json: serde_json::Value = serde_json::from_slice(&stored).unwrap();
            let expected = serde_json::json!({
                "id":key.key_id(),
                "description":key.event_content(),
                "version":"older"
            });
            assert!(json == expected);
            let mut pending = Pending::read(&client, None).await.unwrap().unwrap();
            assert!(pending.key(&key.to_base58()).is_ok());
            assert!(pending.key(&SecretStorageKey::new().to_base58()).is_err());
            server
                .mock_room_keys_version()
                .exists()
                .expect(1..)
                .mount()
                .await;
            server
                .mock_add_room_keys_version()
                .ok()
                .expect(0)
                .mount()
                .await;
            assert!(matches!(
                pending.connect(&client, None).await,
                Err(ChatError::BackupExists)
            ));
            server.verify_and_reset().await;
        });
    }
}
