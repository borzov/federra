//! The legacy device keeps its original keychain item. Only opaque slot IDs go in the index.
use super::*;

#[derive(Default, Serialize, Deserialize)]
struct Slots {
    current: Uuid,
    parked: Vec<Uuid>,
}

fn entry(name: &str) -> Result<Entry, ChatError> {
    Entry::new("org.element-native.matrix", name).map_err(|_| ChatError::Storage)
}
fn device(id: Uuid) -> Result<Entry, ChatError> {
    if id.is_nil() {
        entry("active-device")
    } else {
        entry(&id.to_string())
    }
}
fn index() -> Result<Entry, ChatError> {
    entry("device-index-v1")
}

impl Slots {
    fn read(index: &Entry) -> Result<Self, ChatError> {
        match index.get_password() {
            Ok(s) => serde_json::from_str(&s).map_err(|_| ChatError::Storage),
            Err(keyring::Error::NoEntry) => Ok(Self::default()),
            _ => Err(ChatError::Storage),
        }
    }
    fn save(&self, index: &Entry) -> Result<(), ChatError> {
        index
            .set_password(&serde_json::to_string(self).map_err(|_| ChatError::Storage)?)
            .map_err(|_| ChatError::Storage)
    }
    fn park(&mut self, index: &Entry) -> Result<(), ChatError> {
        self.parked.push(self.current);
        self.current = Uuid::new_v4();
        self.save(index)
    }
    fn activate(
        &mut self,
        index: &Entry,
        current: &Entry,
        target: &Entry,
        id: Uuid,
    ) -> Result<(), ChatError> {
        if read(current)?.is_some() {
            return Err(ChatError::Existing);
        }
        if read(target)?.is_none() {
            return Err(ChatError::Storage);
        }
        self.select(index, id)
    }
    fn select(&mut self, index: &Entry, id: Uuid) -> Result<(), ChatError> {
        let pos = self
            .parked
            .iter()
            .position(|v| *v == id)
            .ok_or(ChatError::Storage)?;
        self.current = self.parked.remove(pos);
        self.save(index)
    }
}

impl Store {
    pub(super) fn select_current(&mut self) -> Result<(), ChatError> {
        let id = Slots::read(&index()?)?.current;
        if !id.is_nil() {
            self.entry = Arc::new(std::sync::Mutex::new(device(id)?));
        }
        Ok(())
    }
}

#[derive(Clone, uniffi::Record)]
pub struct LocalAccount {
    pub slot: String,
    pub label: String,
}

#[uniffi::export]
pub fn saved_accounts() -> Result<Vec<LocalAccount>, ChatError> {
    Slots::read(&index()?)?
        .parked
        .into_iter()
        .map(|id| {
            let saved = read(&device(id)?)?.ok_or(ChatError::Storage)?;
            Ok(LocalAccount {
                slot: id.to_string(),
                label: format!(
                    "{} · {}",
                    saved.session.meta.user_id, saved.session.meta.device_id
                ),
            })
        })
        .collect()
}

#[uniffi::export]
pub fn select_account(slot: String) -> Result<(), ChatError> {
    let store = Store::open()?;
    let index = index()?;
    let id = Uuid::parse_str(&slot).map_err(|_| ChatError::Storage)?;
    let current = store.entry.lock().map_err(|_| ChatError::Storage)?;
    Slots::read(&index)?.activate(&index, &current, &device(id)?, id)
}

#[uniffi::export]
impl Session {
    pub fn pause_account(&self) -> Result<(), ChatError> {
        let index = index()?;
        let mut slots = Slots::read(&index)?;
        let saved = self.store.saved()?.ok_or(ChatError::Storage)?;
        if read(&device(slots.current)?)?.is_none_or(|d| d.folder != saved.folder) {
            return Err(ChatError::Existing);
        }
        self.runtime
            .block_on(notifications::suspend(&self.client))?;
        slots.park(&index)?;
        if let Some(feed) = self.feed.get() {
            feed.stop();
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selecting_an_account_does_not_replace_an_active_device_or_restore_missing_keys() {
        let mock =
            || Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        let index = mock();
        let current = mock();
        let target = mock();
        let mut slots = Slots::default();
        slots.park(&index).unwrap();
        let runtime = Runtime::new().unwrap();
        let (server, client) = runtime.block_on(async {
            let server = matrix_sdk::test_utils::mocks::MatrixMockServer::new().await;
            let client = server.client_builder().build().await;
            (server, client)
        });
        let saved = Saved {
            session: client.matrix_auth().session().unwrap(),
            homeserver: server.uri(),
            folder: Uuid::new_v4(),
            passphrase: Uuid::new_v4().to_string(),
        };
        saved.save(&current).unwrap();
        saved.save(&target).unwrap();
        assert!(
            slots
                .activate(&index, &current, &target, Uuid::nil())
                .is_err()
        );
        assert_eq!(read(&current).unwrap().unwrap().folder, saved.folder);
        current.delete_credential().unwrap();
        assert!(
            slots
                .activate(&index, &current, &mock(), Uuid::nil())
                .is_err()
        );
        assert_ne!(Slots::read(&index).unwrap().current, Uuid::nil());
        slots
            .activate(&index, &current, &target, Uuid::nil())
            .unwrap();
        assert_eq!(Slots::read(&index).unwrap().current, Uuid::nil());
        assert_eq!(read(&target).unwrap().unwrap().folder, saved.folder);
    }
    #[test]
    fn switching_never_reuses_a_parked_device() {
        let index = Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        let mut slots = Slots::read(&index).unwrap();
        assert_eq!(slots.current, Uuid::nil());
        slots.park(&index).unwrap();
        let other = slots.current;
        assert_ne!(other, Uuid::nil());
        slots.park(&index).unwrap();
        let mut slots = Slots::read(&index).unwrap();
        assert!(slots.select(&index, Uuid::new_v4()).is_err());
        slots.select(&index, Uuid::nil()).unwrap();
        let slots = Slots::read(&index).unwrap();
        assert_eq!(slots.current, Uuid::nil());
        assert_eq!(slots.parked, [other]);
        index.set_password("broken").unwrap();
        assert!(Slots::read(&index).is_err());
    }
}
