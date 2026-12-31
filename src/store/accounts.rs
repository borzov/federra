//! The legacy device keeps its original keychain item. Only opaque slot IDs go in the index.
use super::*;

#[derive(Default, Serialize, Deserialize)]
struct Slots {
    current: Uuid,
    parked: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    order: Vec<Uuid>,
}

const LEGACY: &str = "org.element-native.matrix";

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "ios")]
mod ios_keychain {
    use keyring::credential::CredentialApi;
    use security_framework::{
        access_control::{ProtectionMode, SecAccessControl},
        passwords::{
            PasswordOptions, delete_generic_password, get_generic_password,
            set_generic_password_options,
        },
    };

    #[derive(Debug)]
    struct ThisDeviceOnlyCredential {
        service: String,
        account: String,
    }

    impl CredentialApi for ThisDeviceOnlyCredential {
        fn set_password(&self, password: &str) -> keyring::Result<()> {
            self.set_secret(password.as_bytes())
        }

        fn set_secret(&self, secret: &[u8]) -> keyring::Result<()> {
            let mut opts = PasswordOptions::new_generic_password(&self.service, &self.account);
            let ac = SecAccessControl::create_with_protection(
                Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly),
                0,
            )
            .map_err(|e| keyring::Error::PlatformFailure(Box::new(e)))?;
            opts.set_access_control(ac);
            set_generic_password_options(secret, opts)
                .map_err(|e| keyring::Error::PlatformFailure(Box::new(e)))
        }

        fn get_password(&self) -> keyring::Result<String> {
            let bytes = self.get_secret()?;
            String::from_utf8(bytes).map_err(|e| keyring::Error::BadEncoding(e.into_bytes()))
        }

        fn get_secret(&self) -> keyring::Result<Vec<u8>> {
            match get_generic_password(&self.service, &self.account) {
                Ok(bytes) => Ok(bytes),
                Err(e) if e.code() == -25300 => Err(keyring::Error::NoEntry),
                Err(e) => Err(keyring::Error::PlatformFailure(Box::new(e))),
            }
        }

        fn delete_credential(&self) -> keyring::Result<()> {
            match delete_generic_password(&self.service, &self.account) {
                Ok(()) => Ok(()),
                Err(e) if e.code() == -25300 => Err(keyring::Error::NoEntry),
                Err(e) => Err(keyring::Error::PlatformFailure(Box::new(e))),
            }
        }

        fn as_any(&self) -> &dyn std::any::Any {
            self
        }

        fn debug_fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            std::fmt::Debug::fmt(self, f)
        }
    }

    pub(super) fn entry(service: &str, name: &str) -> keyring::Entry {
        keyring::Entry::new_with_credential(Box::new(ThisDeviceOnlyCredential {
            service: service.to_owned(),
            account: name.to_owned(),
        }))
    }
}

#[cfg(test)]
mod handoff;

fn entry(name: &str) -> Result<Entry, ChatError> {
    #[cfg(test)]
    if let Some(mock) = handoff::mock(name) {
        return Ok(mock);
    }
    #[cfg(target_os = "macos")]
    let service = macos::service(name)?;
    #[cfg(not(target_os = "macos"))]
    let service = LEGACY;
    #[cfg(target_os = "ios")]
    return Ok(ios_keychain::entry(service, name));
    #[cfg(not(target_os = "ios"))]
    Entry::new(service, name).map_err(|_| ChatError::Storage)
}

pub(super) fn owns_folder(folder: Uuid) -> Result<bool, ChatError> {
    let slots = Slots::read(&index()?)?;
    for id in std::iter::once(slots.current).chain(slots.parked) {
        if read(&device(id)?)?.is_some_and(|saved| saved.folder == folder) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn current() -> Result<(Uuid, Entry), ChatError> {
    let id = Slots::read(&index()?)?.current;
    Ok((id, device(id)?))
}

fn device(id: Uuid) -> Result<Entry, ChatError> {
    if id.is_nil() {
        entry("active-device")
    } else {
        entry(&id.to_string())
    }
}
fn rename(entry: &Entry, name: &str) -> Result<(), ChatError> {
    let mut saved = read(entry)?.ok_or(ChatError::Storage)?;
    saved.alias = crate::sanitize_display_text(name)
        .trim()
        .chars()
        .take(64)
        .collect();
    saved.save(entry)
}

pub(super) fn index() -> Result<Entry, ChatError> {
    entry("device-index-v1")
}

#[derive(Clone, uniffi::Record)]
pub struct AccountSummary {
    pub slot: String,
    pub user: String,
    pub device: String,
    pub name: String,
    pub unread: Option<u64>,
    pub muted: bool,
    pub expired: bool,
}

#[derive(Default)]
pub(super) struct AccountManager {
    muted: std::sync::Mutex<std::collections::HashSet<Uuid>>,
    // All clients sharing device.lock must also share the owner of each open database.
    live: std::sync::Mutex<std::collections::HashMap<Uuid, std::sync::Weak<Session>>>,
}

impl Slots {
    fn ordered(&self) -> Vec<Uuid> {
        let mut ids = std::collections::HashSet::from([self.current]);
        ids.extend(&self.parked);
        self.order
            .iter()
            .copied()
            .chain([self.current])
            .chain(self.parked.iter().copied())
            .filter(|id| ids.remove(id))
            .collect()
    }

    fn reorder(&mut self, first: Uuid, second: Uuid) -> Result<(), ChatError> {
        self.order = self.ordered();
        let pos = |id| {
            self.order
                .iter()
                .position(|v| *v == id)
                .ok_or(ChatError::Storage)
        };
        let (a, b) = (pos(first)?, pos(second)?);
        self.order.swap(a, b);
        Ok(())
    }

    fn profiles(
        &self,
        mut load: impl FnMut(Uuid) -> Result<Option<Saved>, ChatError>,
    ) -> Vec<AccountSummary> {
        self.ordered()
            .into_iter()
            .filter_map(|id| {
                let saved = load(id).ok()??;
                let meta = saved.session.meta;
                Some(AccountSummary {
                    slot: id.to_string(),
                    unread: None,
                    muted: false,
                    expired: false,
                    name: if saved.alias.is_empty() {
                        meta.user_id.localpart().to_owned()
                    } else {
                        saved.alias
                    },
                    user: meta.user_id.to_string(),
                    device: meta.device_id.to_string(),
                })
            })
            .collect()
    }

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
    fn swap(&mut self, index: &Entry, target: Uuid) -> Result<(), ChatError> {
        self.order = self.ordered();
        let parked = self
            .parked
            .iter_mut()
            .find(|id| **id == target)
            .ok_or(ChatError::Storage)?;
        std::mem::swap(&mut self.current, parked);
        self.save(index)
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
    pub(super) fn handle_expired(
        &self,
        index: &Entry,
        forget: bool,
    ) -> Result<LocalAccount, ChatError> {
        let mut slots = Slots::read(index)?;
        if slots.current != self.slot {
            return Err(ChatError::Existing);
        }
        let saved = self.saved()?.ok_or(ChatError::Storage)?;
        let account = LocalAccount {
            slot: self.slot.to_string(),
            label: saved.session.meta.user_id.to_string(),
        };
        if forget {
            self.forget()?;
        } else {
            slots.park(index)?;
        }
        Ok(account)
    }
}

#[cfg(feature = "desktop")]
impl Store {
    fn expired_action(
        &self,
        forget: bool,
        reauth: bool,
    ) -> Result<(LocalAccount, bool), ChatError> {
        if reauth && !forget {
            let saved = self.saved()?.ok_or(ChatError::Storage)?;
            return Ok((
                LocalAccount {
                    slot: self.slot.to_string(),
                    label: saved.session.meta.user_id.to_string(),
                },
                false,
            ));
        }
        Ok((self.handle_expired(&index()?, forget)?, !forget))
    }
}

#[cfg(feature = "desktop")]
impl LockedDevice {
    pub fn handle_expired(&self, forget: bool) -> Result<(LocalAccount, bool), ChatError> {
        self.store.expired_action(forget, self.reauth)
    }
}

#[uniffi::export]
impl Session {
    pub fn requires_reauthentication(&self) -> Result<bool, ChatError> {
        let marker = self
            .store
            .revocation_marker
            .get()
            .ok_or(ChatError::Storage)?;
        let marked = marker.try_exists().map_err(|_| ChatError::Storage)?;
        let reauth = !marked
            && !self
                .runtime
                .block_on(self.records().read_flag(sync::REVOKED))?;
        if reauth
            && !marker
                .with_file_name("reauth")
                .try_exists()
                .map_err(|_| ChatError::Storage)?
            && !self
                .runtime
                .block_on(self.records().read_flag(sync::REAUTH))?
        {
            return Err(ChatError::Storage);
        }
        Ok(reauth)
    }
}

#[cfg(feature = "desktop")]
impl Session {
    pub fn handle_expired(&self, forget: bool) -> Result<(LocalAccount, bool), ChatError> {
        let reauth = self.requires_reauthentication()?;
        self.stop_sending();
        self.store.expired_action(forget, reauth)
    }

    pub fn notification_sessions(&self) -> Result<Vec<(Arc<Session>, NoticeSettings)>, ChatError> {
        Ok(self
            .store
            .notice_profiles()?
            .into_iter()
            .map(|p| (p.session, p.settings))
            .collect())
    }
}

#[derive(uniffi::Record)]
pub struct NoticeProfile {
    pub session: Arc<Session>,
    pub settings: NoticeSettings,
}

#[uniffi::export]
pub fn saved_notice_profiles(
    active: Option<Arc<Session>>,
) -> Result<Vec<NoticeProfile>, ChatError> {
    match active {
        Some(s) => s.store.notice_profiles(),
        None => Store::open()?.notice_profiles(),
    }
}

impl Store {
    pub(crate) fn remember_delivery(&self, delivery: Delivery) {
        let mut muted = self
            .accounts
            .muted
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if delivery == Delivery::Off {
            muted.insert(self.slot);
        } else {
            muted.remove(&self.slot);
        }
    }

    fn open_slot(&self, slot: Uuid) -> Result<Arc<Session>, ChatError> {
        let mut live = self.accounts.live.lock().map_err(|_| ChatError::Storage)?;
        if let Some(session) = live.get(&slot).and_then(std::sync::Weak::upgrade) {
            return Ok(session);
        }
        let store = Store {
            accounts: self.accounts.clone(),
            danger: self.danger,
            root: self.root.clone(),
            slot,
            entry: Arc::new(std::sync::Mutex::new(device(slot)?)),
            record_lock: Default::default(),
            cipher: Default::default(),
            retired: Default::default(),
            revocation_marker: Default::default(),
            _lock: self._lock.try_clone().map_err(|_| ChatError::Storage)?,
        };
        let session = restore_device(store)?.ok_or(ChatError::Storage)?;
        session.feed.set_background(true, || Ok(()))?;
        live.insert(slot, Arc::downgrade(&session));
        Ok(session)
    }

    /// Share the process lock, never the device key, SQLite directory or token callbacks.
    fn notice_profiles(&self) -> Result<Vec<NoticeProfile>, ChatError> {
        let slots = Slots::read(&index()?)?;
        let mut sessions = Vec::new();
        let mut seen = std::collections::HashSet::from([self.slot]);
        for slot in slots.parked {
            if !seen.insert(slot) {
                continue;
            }
            // A revoked or missing device must not block other accounts.
            if let Ok(session) = self.open_slot(slot)
                && let Ok(settings) = session.notice_settings()
                && settings.delivery != Delivery::Off
                && !settings.tag.is_empty()
            {
                sessions.push(NoticeProfile { session, settings });
            }
        }
        Ok(sessions)
    }
}

impl Session {
    pub fn switch_device(self: &Arc<Self>, target: &Session) -> Result<(), ChatError> {
        self.flush_drafts()?;
        if !Arc::ptr_eq(&self.store.accounts, &target.store.accounts) {
            return Err(ChatError::Storage);
        }
        let mut live = self
            .store
            .accounts
            .live
            .lock()
            .map_err(|_| ChatError::Storage)?;
        let index = index()?;
        let mut slots = Slots::read(&index)?;
        if slots.current != self.store.slot
            || target.store.slot == self.store.slot
            || !live
                .get(&target.store.slot)
                .is_some_and(|s| std::ptr::eq(s.as_ptr(), target))
        {
            return Err(ChatError::Storage);
        }
        let saved = target.store.saved()?.ok_or(ChatError::Storage)?;
        let marker = target.store.bind_revocation_marker(saved.folder);
        if marker
            != target
                .store
                .root
                .join(saved.folder.to_string())
                .join("revoked")
            || marker.try_exists().map_err(|_| ChatError::Storage)?
        {
            return Err(ChatError::Revoked);
        }
        self.feed
            .set_background(true, || slots.swap(&index, target.store.slot))?;
        target.feed.set_background(false, || Ok(()))?;
        live.insert(self.store.slot, Arc::downgrade(self));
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
    let slots = Slots::read(&index()?)?;
    Ok(slots
        .profiles(|id| {
            if id == slots.current {
                Ok(None)
            } else {
                read(&device(id)?)
            }
        })
        .into_iter()
        .map(|p| LocalAccount {
            slot: p.slot,
            label: format!("{} · {}", p.user, p.device),
        })
        .collect())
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
    pub fn account_slot(&self) -> String {
        self.store.slot.to_string()
    }

    pub fn account_profiles(&self) -> Result<Vec<AccountSummary>, ChatError> {
        let slots = Slots::read(&index()?)?;
        if slots.current != self.store.slot {
            return Err(ChatError::Existing);
        }
        let mut expired = std::collections::HashSet::new();
        let mut rows = slots.profiles(|id| {
            let saved = read(&device(id)?)?;
            if let Some(record) = &saved
                && self
                    .store
                    .root
                    .join(record.folder.to_string())
                    .join("revoked")
                    .try_exists()
                    .unwrap_or(true)
            {
                expired.insert(id);
            }
            Ok(saved)
        });
        let live = self
            .store
            .accounts
            .live
            .lock()
            .map_err(|_| ChatError::Storage)?;
        let muted = self
            .store
            .accounts
            .muted
            .lock()
            .map_err(|_| ChatError::Storage)?;
        for row in &mut rows {
            let id = Uuid::parse_str(&row.slot).map_err(|_| ChatError::Storage)?;
            row.expired = expired.contains(&id);
            if row.expired {
                continue;
            }
            row.muted = muted.contains(&id);
            let session = live.get(&id).and_then(std::sync::Weak::upgrade);
            // Never open a database or start a parked send queue to populate a badge.
            let source = if id == slots.current {
                Some(self)
            } else {
                session
                    .as_deref()
                    .filter(|s| !row.muted && s.feed.get().is_some())
            };
            row.unread = source.map(|s| {
                s.client
                    .joined_rooms()
                    .iter()
                    .filter(|r| !r.is_space())
                    .fold(0u64, |sum, r| {
                        sum.saturating_add(r.unread_notification_counts().notification_count)
                    })
            });
        }
        Ok(rows)
    }

    pub fn reorder_accounts(&self, first: String, second: String) -> Result<(), ChatError> {
        let _guard = self
            .store
            .accounts
            .live
            .lock()
            .map_err(|_| ChatError::Storage)?;
        let index = index()?;
        let mut slots = Slots::read(&index)?;
        if slots.current != self.store.slot {
            return Err(ChatError::Existing);
        }
        slots.reorder(
            Uuid::parse_str(&first).map_err(|_| ChatError::Storage)?,
            Uuid::parse_str(&second).map_err(|_| ChatError::Storage)?,
        )?;
        slots.save(&index)
    }

    pub fn rename_account(&self, slot: String, name: String) -> Result<(), ChatError> {
        let id = Uuid::parse_str(&slot).map_err(|_| ChatError::Storage)?;
        let live = self
            .store
            .accounts
            .live
            .lock()
            .map_err(|_| ChatError::Storage)?;
        let slots = Slots::read(&index()?)?;
        if slots.current != self.store.slot || !(id == slots.current || slots.parked.contains(&id))
        {
            return Err(ChatError::Existing);
        }
        // Serialize the read-modify-write with token rotation, including on parked clients.
        let other = live.get(&id).and_then(std::sync::Weak::upgrade);
        let entry = if id == slots.current {
            self.store.entry.clone()
        } else if let Some(s) = other {
            s.store.entry.clone()
        } else {
            Arc::new(std::sync::Mutex::new(device(id)?))
        };
        let guard = entry.lock().map_err(|_| ChatError::Storage)?;
        rename(&guard, &name)
    }

    /// Manual selection is independent of notification delivery and room membership.
    pub fn open_account(&self, slot: String) -> Result<Arc<Session>, ChatError> {
        let id = Uuid::parse_str(&slot).map_err(|_| ChatError::Storage)?;
        let slots = Slots::read(&index()?)?;
        if slots.current != self.store.slot || id == slots.current || !slots.parked.contains(&id) {
            return Err(ChatError::Existing);
        }
        self.store.open_slot(id)
    }

    /// Inactive sign-out must never replace or log out the foreground device.
    pub fn logout_parked(&self, slot: String) -> Result<(), ChatError> {
        let target = self.open_account(slot)?;
        let id = target.store.slot;
        target.logout()?;
        let mut live = self
            .store
            .accounts
            .live
            .lock()
            .map_err(|_| ChatError::Storage)?;
        live.remove(&id);
        let index = index()?;
        let mut slots = Slots::read(&index)?;
        slots.parked.retain(|v| *v != id);
        slots.order.retain(|v| *v != id);
        slots.save(&index)
    }

    /// Mobile has a single foreground sync consumer.
    pub fn activate_account(&self, active: Arc<Session>) -> Result<(), ChatError> {
        active.switch_device(self)?;
        active.stop_sending();
        Ok(())
    }

    /// Called only after membership and the user's confirmation have been checked.
    pub fn activate_notice(
        &self,
        active: Option<Arc<Session>>,
        tag: String,
    ) -> Result<(), ChatError> {
        self.require_notice_tag(&tag)?;
        if let Some(current) = active {
            self.activate_account(current)
        } else {
            let index = index()?;
            let mut slots = Slots::read(&index)?;
            self.feed.set_background(false, || {
                slots.activate(
                    &index,
                    &device(slots.current)?,
                    &device(self.store.slot)?,
                    self.store.slot,
                )
            })
        }
    }

    pub fn pause_account(&self) -> Result<(), ChatError> {
        self.flush_drafts()?;
        if self.switch_blocked() {
            return Err(ChatError::Call);
        }
        let index = index()?;
        let mut slots = Slots::read(&index)?;
        let saved = self.store.saved()?.ok_or(ChatError::Storage)?;
        if slots.current != self.store.slot
            || read(&device(slots.current)?)?.is_none_or(|d| d.folder != saved.folder)
        {
            return Err(ChatError::Existing);
        }
        self.feed.set_background(true, || slots.park(&index))?;
        self.stop_sending();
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
            alias: String::new(),
            oauth_client_id: None,
            session: client.matrix_auth().session().unwrap(),
            homeserver: server.uri(),
            folder: Uuid::new_v4(),
            passphrase: generate_db_passphrase().unwrap(),
        };
        saved.save(&current).unwrap();
        saved.save(&target).unwrap();
        let other = Uuid::new_v4();
        let mut mixed = Slots::read(&index).unwrap();
        mixed.parked.extend([mixed.current, other, Uuid::nil()]);
        let profiles = mixed.profiles(|id| {
            if id == other {
                return Err(ChatError::Storage);
            }
            read(&target)
        });
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].slot, mixed.current.to_string());
        assert_eq!(profiles[1].slot, Uuid::nil().to_string());
        assert_eq!(profiles[0].user, saved.session.meta.user_id.as_str());
        rename(&target, "  Work\nTest  ").unwrap();
        assert_eq!(read(&target).unwrap().unwrap().alias, "Work Test");
        assert_eq!(read(&current).unwrap().unwrap().alias, "");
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
    fn swapping_live_devices_preserves_both_slots_and_rejects_stale_targets() {
        let index = Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        let mut slots = Slots::default();
        slots.park(&index).unwrap();
        let other = slots.current;
        assert!(slots.reorder(Uuid::nil(), Uuid::new_v4()).is_err());
        slots.reorder(Uuid::nil(), other).unwrap();
        slots.swap(&index, Uuid::nil()).unwrap();
        assert!(slots.swap(&index, Uuid::nil()).is_err());
        let mut saved = Slots::read(&index).unwrap();
        assert_eq!(saved.current, Uuid::nil());
        assert_eq!(saved.parked, [other]);
        saved.swap(&index, other).unwrap();
        assert_eq!(Slots::read(&index).unwrap().parked, [Uuid::nil()]);
        assert_eq!(Slots::read(&index).unwrap().ordered(), [Uuid::nil(), other]);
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

#[cfg(feature = "desktop")]
pub(crate) fn erase_local_profiles() -> Result<(), ChatError> {
    let store = Store::open()?;
    erase_profiles(&store.root, &index()?, device)
}

#[cfg(feature = "desktop")]
pub(crate) fn erase_profiles<E: std::borrow::Borrow<Entry>>(
    root: &std::path::Path,
    index: &Entry,
    device: impl Fn(Uuid) -> Result<E, ChatError>,
) -> Result<(), ChatError> {
    let slots = Slots::read(index)?;
    let entries = std::iter::once(slots.current)
        .chain(slots.parked)
        .map(device)
        .collect::<Result<Vec<_>, _>>()?;
    // Remove data first so each remaining credential is a retry manifest.
    for entry in entries {
        let entry = entry.borrow();
        if let Some(saved) = read(entry)? {
            remove_local_folder(root, saved.folder)?;
            entry.delete_credential().map_err(|_| ChatError::Storage)?;
        }
    }
    if cleanup_pending() {
        return Err(ChatError::Storage);
    }
    crate::security::reset_danger_zone(root)?;
    match index.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        _ => Err(ChatError::Storage),
    }
}

#[cfg(any(feature = "desktop", test))]
fn remove_local_folder(root: &std::path::Path, folder: Uuid) -> Result<(), ChatError> {
    let path = root.join(folder.to_string());
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path).map_err(|_| ChatError::Storage),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(ChatError::Storage),
    }
}

#[test]
fn erase_is_scoped_and_retryable() {
    let root = tempfile::tempdir().unwrap();
    let folder = Uuid::new_v4();
    let path = root.path().join(folder.to_string());
    fs::create_dir(&path).unwrap();
    fs::write(path.join("history"), "fixture").unwrap();
    let other = root.path().join(Uuid::new_v4().to_string());
    fs::create_dir(&other).unwrap();
    remove_local_folder(root.path(), folder).unwrap();
    remove_local_folder(root.path(), folder).unwrap();
    assert!(!path.exists() && other.exists());
}
