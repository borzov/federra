//! Local app lock. The verifier and failure count share one OS credential.
use crate::ChatError;
use keyring::Entry;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Options {
    pub pin: bool,
    pub away: u32,
    pub idle: u32,
    pub limit: u8,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            pin: false,
            away: 0,
            idle: 5,
            limit: 0,
        }
    }
}

impl Options {
    pub fn should_lock(
        &self,
        away: Option<std::time::Duration>,
        idle: Option<std::time::Duration>,
    ) -> bool {
        away.is_some_and(|t| t.as_secs() >= u64::from(self.away) * 60)
            || self.idle != 0 && idle.is_some_and(|t| t.as_secs() >= u64::from(self.idle) * 60)
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Policy {
    options: Options,
    verifier: Option<(Uuid, [u8; 32])>,
    failures: u8,
}

pub fn valid_pin(pin: &str) -> bool {
    pin.len() == 6 && pin.bytes().all(|b| b.is_ascii_digit())
}

fn derive(pin: &str, salt: Uuid) -> [u8; 32] {
    pbkdf2::pbkdf2_hmac_array::<pbkdf2::sha2::Sha256, 32>(pin.as_bytes(), salt.as_bytes(), 600_000)
}

impl Policy {
    fn exhausted(&self) -> bool {
        self.options.pin
            && matches!(self.options.limit, 3 | 5)
            && self.failures >= self.options.limit
    }
    fn record(&mut self, success: bool) {
        self.failures = if success {
            0
        } else {
            self.failures.saturating_add(1)
        };
    }
    fn read(entry: &Entry) -> Result<Self, ChatError> {
        let raw = entry.get_password().map_err(|_| ChatError::Storage)?;
        Self::decode(&raw)
    }
    fn decode(raw: &str) -> Result<Self, ChatError> {
        let policy: Self = serde_json::from_str(raw).map_err(|_| ChatError::Storage)?;
        if policy.options.pin != policy.verifier.is_some()
            || !matches!(policy.options.limit, 0 | 3 | 5)
            || (!policy.options.pin && policy.options.limit != 0)
        {
            return Err(ChatError::Storage);
        }
        Ok(policy)
    }
    fn save(&self, entry: &Entry) -> Result<(), ChatError> {
        entry
            .set_password(&serde_json::to_string(self).map_err(|_| ChatError::Storage)?)
            .map_err(|_| ChatError::Storage)
    }
}

fn entry() -> Result<Entry, ChatError> {
    Entry::new("org.federra.screen-lock", "local-v1").map_err(|_| ChatError::Storage)
}

fn marker() -> Result<std::path::PathBuf, ChatError> {
    Ok(dirs::data_local_dir()
        .ok_or(ChatError::Storage)?
        .join("ElementNative")
        .join("screen-lock"))
}

pub fn load() -> Result<Option<Options>, ChatError> {
    Ok(load_with_failures()?.map(|(options, _)| options))
}

pub fn load_with_failures() -> Result<Option<(Options, u8)>, ChatError> {
    // Removing a preferences file must not disable a PIN or reset its counter.
    let item = entry()?;
    match item.get_password() {
        Ok(raw) => {
            let policy = Policy::decode(&raw)?;
            Ok(Some((policy.options, policy.failures)))
        }
        Err(keyring::Error::NoEntry) => match std::fs::read(marker()?) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Ok(b) if b == b"1" => Ok(Some((Options::default(), 0))),
            _ => Err(ChatError::Storage),
        },
        _ => Err(ChatError::Storage),
    }
}

fn disable() -> Result<(), ChatError> {
    let file = marker()?;
    let item = entry()?;
    match std::fs::remove_file(file) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err(ChatError::Storage),
    }
    match item.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        _ => Err(ChatError::Storage),
    }
}

pub fn prepare(
    next: Option<Options>,
    pin: &str,
) -> Result<impl FnOnce() -> Result<(), ChatError> + use<>, ChatError> {
    let options = next.unwrap_or_default();
    let entry = entry()?;
    let verifier = if !options.pin {
        None
    } else if valid_pin(pin) {
        let salt = Uuid::new_v4();
        Some((salt, derive(pin, salt)))
    } else if pin.is_empty() {
        Some(Policy::read(&entry)?.verifier.ok_or(ChatError::Storage)?)
    } else {
        return Err(ChatError::Storage);
    };
    if !matches!(options.limit, 0 | 3 | 5) || (!options.pin && options.limit != 0) {
        return Err(ChatError::Storage);
    }
    Ok(move || {
        let file = marker()?;
        let _guard = change_guard()?;
        match entry.get_password() {
            Ok(s) if Policy::decode(&s)?.exhausted() => return Err(ChatError::Storage),
            Ok(_) | Err(keyring::Error::NoEntry) => {}
            Err(_) => return Err(ChatError::Storage),
        }
        if next.is_none() {
            return disable();
        }
        Policy {
            options,
            verifier,
            failures: 0,
        }
        .save(&entry)?;
        // The credential is authoritative. The marker also locks earlier builds.
        let _ = std::fs::write(file, b"2");
        Ok(())
    })
}

pub enum Attempt {
    Accepted,
    Denied(u8),
    Erase,
}

fn change_guard() -> Result<std::fs::File, ChatError> {
    let guard = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(marker()?.with_file_name("screen-policy.lock"))
        .map_err(|_| ChatError::Storage)?;
    guard.try_lock().map_err(|_| ChatError::InUse)?;
    Ok(guard)
}

pub fn verify(pin: &str) -> Result<Attempt, ChatError> {
    if !valid_pin(pin) {
        return Err(ChatError::Storage);
    }
    let _guard = change_guard()?;
    check(&entry()?, pin)
}

fn check(entry: &Entry, pin: &str) -> Result<Attempt, ChatError> {
    let mut policy = Policy::read(entry)?;
    if policy.exhausted() {
        return Ok(Attempt::Erase);
    }
    let (salt, expected) = policy.verifier.ok_or(ChatError::Storage)?;
    let success = bool::from(derive(pin, salt).ct_eq(&expected));
    policy.record(success);
    policy.save(entry)?;
    Ok(if success {
        Attempt::Accepted
    } else if policy.exhausted() {
        Attempt::Erase
    } else {
        Attempt::Denied(policy.failures)
    })
}

// Only a persisted, exhausted policy can authorize cleanup. A process restart
// releases open SQLite files and stops background refresh before revoking keys.
#[cfg(feature = "desktop")]
pub fn finish_pending_erase(
    clear_sounds: impl FnOnce() -> std::io::Result<()>,
) -> Result<bool, ChatError> {
    if !load()?.is_some_and(|o| o.pin && o.limit != 0) || !Policy::read(&entry()?)?.exhausted() {
        return Ok(false);
    }
    let _guard = change_guard()?;
    if !Policy::read(&entry()?)?.exhausted() {
        return Err(ChatError::Storage);
    }
    crate::store::erase_local_profiles()?;
    clear_sounds().map_err(|_| ChatError::Storage)?;
    disable()?;
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persisted_pin_checks_survive_restart_and_exhaustion_is_terminal() {
        let entry = Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        let salt = Uuid::new_v4();
        let policy = Policy {
            options: Options {
                pin: true,
                limit: 3,
                ..Default::default()
            },
            verifier: Some((salt, derive("384217", salt))),
            failures: 1,
        };
        policy.save(&entry).unwrap();
        assert!(matches!(check(&entry, "384217"), Ok(Attempt::Accepted)));
        assert_eq!(Policy::read(&entry).unwrap().failures, 0);
        assert!(matches!(check(&entry, "000000"), Ok(Attempt::Denied(1))));
        assert!(matches!(check(&entry, "000000"), Ok(Attempt::Denied(2))));
        assert!(matches!(check(&entry, "000000"), Ok(Attempt::Erase)));
        assert!(matches!(check(&entry, "384217"), Ok(Attempt::Erase)));
    }
    #[test]
    fn threshold_is_opt_in_and_counts_only_submitted_codes() {
        let mut policy = Policy::default();
        assert!(!policy.exhausted());
        assert!(!valid_pin("12"));
        assert!(!valid_pin("abc123"));
        assert!(valid_pin("000321"));
        for limit in [0, 3, 5] {
            policy.options.pin = true;
            policy.options.limit = limit;
            policy.failures = 0;
            for n in 1..=5 {
                policy.record(false);
                assert_eq!(policy.exhausted(), limit != 0 && n >= limit);
            }
            policy.record(true);
            assert_eq!(policy.failures, 0);
        }
    }
}
