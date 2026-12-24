//! Local app lock. The verifier and failure count share one OS credential.
use crate::ChatError;
use argon2::{Algorithm, Argon2, Params, Version};
use keyring::Entry;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use uuid::Uuid;
use zeroize::Zeroizing;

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

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum Verifier {
    /// OWASP Argon2id (m=65536 KiB, t=3, p=1) with 16-byte CSPRNG salt.
    Argon2id {
        kdf: String,
        salt: [u8; 16],
        hash: [u8; 32],
    },
    /// Legacy PBKDF2-HMAC-SHA256 (600,000 iterations), upgraded on successful unlock.
    Pbkdf2(Uuid, [u8; 32]),
}

#[derive(Default, Serialize, Deserialize)]
struct Policy {
    options: Options,
    verifier: Option<Verifier>,
    failures: u8,
}

impl std::fmt::Debug for Policy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Policy")
            .field("pin_enabled", &self.options.pin)
            .field("has_verifier", &self.verifier.is_some())
            .field("failures", &self.failures)
            .finish()
    }
}

pub fn valid_pin(pin: &str) -> bool {
    pin.len() == 6 && pin.bytes().all(|b| b.is_ascii_digit())
}

pub fn valid_passphrase(phrase: &str) -> bool {
    let len = phrase.chars().count();
    (8..=128).contains(&len) && !phrase.chars().any(|c| c.is_control())
}

/// Accepts either a classic 6-digit PIN or an 8..=128 character passphrase.
pub fn valid_secret(secret: &str) -> bool {
    valid_pin(secret) || valid_passphrase(secret)
}

fn derive_pbkdf2(pin: &str, salt: Uuid) -> [u8; 32] {
    pbkdf2::pbkdf2_hmac_array::<pbkdf2::sha2::Sha256, 32>(pin.as_bytes(), salt.as_bytes(), 600_000)
}

fn derive_argon2id(secret: &str, salt: &[u8; 16]) -> Result<[u8; 32], ChatError> {
    let params = Params::new(65_536, 3, 1, Some(32)).map_err(|_| ChatError::Storage)?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = [0u8; 32];
    argon2
        .hash_password_into(secret.as_bytes(), salt, &mut out)
        .map_err(|_| ChatError::Storage)?;
    Ok(out)
}

fn new_verifier(secret: &str) -> Result<Verifier, ChatError> {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|_| ChatError::Storage)?;
    let hash = derive_argon2id(secret, &salt)?;
    Ok(Verifier::Argon2id {
        kdf: "argon2id".into(),
        salt,
        hash,
    })
}

impl Verifier {
    fn verify(&self, secret: &str) -> Result<bool, ChatError> {
        match self {
            Verifier::Argon2id { kdf, salt, hash } => {
                if kdf != "argon2id" {
                    return Err(ChatError::Storage);
                }
                let actual = derive_argon2id(secret, salt)?;
                Ok(bool::from(actual.ct_eq(hash)))
            }
            Verifier::Pbkdf2(salt, expected) => {
                Ok(bool::from(derive_pbkdf2(secret, *salt).ct_eq(expected)))
            }
        }
    }

    fn is_legacy(&self) -> bool {
        matches!(self, Verifier::Pbkdf2(_, _))
    }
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
        let raw = Zeroizing::new(entry.get_password().map_err(|_| ChatError::Storage)?);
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
        let encoded = Zeroizing::new(serde_json::to_string(self).map_err(|_| ChatError::Storage)?);
        entry.set_password(&encoded).map_err(|_| ChatError::Storage)
    }
}

fn entry() -> Result<Entry, ChatError> {
    let service = "org.federra.screen-lock";
    #[cfg(target_os = "macos")]
    let service = if crate::SANDBOX_PREVIEW {
        "org.federra.sandbox-preview.screen-lock"
    } else {
        service
    };
    Entry::new(service, "local-v1").map_err(|_| ChatError::Storage)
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
    load_at(&entry()?, &marker()?)
}

fn load_at(item: &Entry, file: &std::path::Path) -> Result<Option<(Options, u8)>, ChatError> {
    match item.get_password() {
        Ok(raw) => {
            let policy = Policy::decode(&raw)?;
            Ok(Some((policy.options, policy.failures)))
        }
        Err(keyring::Error::NoEntry) => match std::fs::read(file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Ok(b) if b == b"1" => Ok(Some((Options::default(), 0))),
            _ => Err(ChatError::Storage),
        },
        _ => Err(ChatError::Storage),
    }
}

fn disable(item: &Entry, file: &std::path::Path) -> Result<(), ChatError> {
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
    } else if valid_secret(pin) {
        Some(new_verifier(pin)?)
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
        let _guard = change_guard(&file)?;
        match entry.get_password() {
            Ok(s) if Policy::decode(&s)?.exhausted() => return Err(ChatError::Storage),
            Ok(_) | Err(keyring::Error::NoEntry) => {}
            Err(_) => return Err(ChatError::Storage),
        }
        if next.is_none() {
            return disable(&entry, &file);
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

fn change_guard(file: &std::path::Path) -> Result<std::fs::File, ChatError> {
    let guard = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(file.with_file_name("screen-policy.lock"))
        .map_err(|_| ChatError::Storage)?;
    guard.try_lock().map_err(|_| ChatError::InUse)?;
    Ok(guard)
}

pub fn verify(pin: &str) -> Result<Attempt, ChatError> {
    if !valid_secret(pin) {
        return Err(ChatError::Storage);
    }
    let _guard = change_guard(&marker()?)?;
    check(&entry()?, pin)
}

fn check(entry: &Entry, pin: &str) -> Result<Attempt, ChatError> {
    let mut policy = Policy::read(entry)?;
    if policy.exhausted() {
        return Ok(Attempt::Erase);
    }
    let verifier = policy.verifier.as_ref().ok_or(ChatError::Storage)?;
    let success = verifier.verify(pin)?;
    if success && verifier.is_legacy() {
        // Transparently upgrade legacy PBKDF2 verifiers to Argon2id on successful unlock.
        policy.verifier = Some(new_verifier(pin)?);
    }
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
    finish_pending_erase_at(
        &entry()?,
        &marker()?,
        crate::store::erase_local_profiles,
        clear_sounds,
    )
}

#[cfg(feature = "desktop")]
fn finish_pending_erase_at(
    item: &Entry,
    file: &std::path::Path,
    erase_profiles: impl FnOnce() -> Result<(), ChatError>,
    clear_sounds: impl FnOnce() -> std::io::Result<()>,
) -> Result<bool, ChatError> {
    if !load_at(item, file)?
        .is_some_and(|(o, failures)| o.pin && o.limit != 0 && failures >= o.limit)
    {
        return Ok(false);
    }
    let _guard = change_guard(file)?;
    if !Policy::read(item)?.exhausted() {
        return Err(ChatError::Storage);
    }
    erase_profiles()?;
    clear_sounds().map_err(|_| ChatError::Storage)?;
    disable(item, file)?;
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
            verifier: Some(Verifier::Pbkdf2(salt, derive_pbkdf2("384217", salt))),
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

    #[test]
    fn argon2id_passphrase_and_legacy_pbkdf2_upgrade_work_seamlessly() {
        assert!(valid_secret("123456"));
        assert!(valid_secret("correct-horse-battery-staple"));
        assert!(!valid_secret("short"));
        assert!(!valid_secret("bad\npassphrase"));

        let entry = Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        // 1. Legacy PBKDF2 JSON format decodes cleanly and upgrades to Argon2id on unlock.
        let salt = Uuid::new_v4();
        let legacy = Policy {
            options: Options {
                pin: true,
                limit: 3,
                ..Default::default()
            },
            verifier: Some(Verifier::Pbkdf2(salt, derive_pbkdf2("654321", salt))),
            failures: 0,
        };
        legacy.save(&entry).unwrap();
        assert!(Policy::read(&entry).unwrap().verifier.unwrap().is_legacy());
        assert!(matches!(check(&entry, "654321"), Ok(Attempt::Accepted)));
        assert!(!Policy::read(&entry).unwrap().verifier.unwrap().is_legacy());
        assert!(matches!(check(&entry, "654321"), Ok(Attempt::Accepted)));
        assert!(matches!(check(&entry, "000000"), Ok(Attempt::Denied(1))));

        // 2. New alphanumeric passphrase verifier uses Argon2id and never leaks in Debug.
        let phrase_policy = Policy {
            options: Options {
                pin: true,
                limit: 0,
                ..Default::default()
            },
            verifier: Some(new_verifier("S3cure!Passphrase#2026").unwrap()),
            failures: 0,
        };
        let debug = format!("{phrase_policy:?}");
        assert!(!debug.contains("S3cure"));
        phrase_policy.save(&entry).unwrap();
        assert!(matches!(
            check(&entry, "S3cure!Passphrase#2026"),
            Ok(Attempt::Accepted)
        ));
        assert!(matches!(
            check(&entry, "WrongPassphrase123"),
            Ok(Attempt::Denied(1))
        ));
    }

    #[test]
    fn passphrase_supports_full_lock_and_synthetic_auto_erasure_lifecycle() {
        // Uses isolated MockCredential only — never touches user keychain or profile files.
        let entry = Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        let secret = "My-Strong!Passphrase-2026";
        assert!(valid_secret(secret));
        let policy = Policy {
            options: Options {
                pin: true,
                limit: 3,
                ..Default::default()
            },
            verifier: Some(new_verifier(secret).unwrap()),
            failures: 0,
        };
        policy.save(&entry).unwrap();

        assert!(matches!(check(&entry, secret), Ok(Attempt::Accepted)));
        assert_eq!(Policy::read(&entry).unwrap().failures, 0);
        assert!(matches!(
            check(&entry, "wrong-phrase-1"),
            Ok(Attempt::Denied(1))
        ));
        assert!(matches!(
            check(&entry, "wrong-phrase-2"),
            Ok(Attempt::Denied(2))
        ));
        assert!(matches!(
            check(&entry, "wrong-phrase-3"),
            Ok(Attempt::Erase)
        ));
        // Once exhausted, even the correct passphrase remains terminal (Erase).
        assert!(matches!(check(&entry, secret), Ok(Attempt::Erase)));
        assert!(Policy::read(&entry).unwrap().exhausted());
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn pending_erase_retries_across_starts_and_preserves_unrelated_files() {
        use std::fs;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let marker = root.join("screen-lock");
        let mock =
            || Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        let lock = mock();
        Policy {
            options: Options {
                pin: true,
                limit: 3,
                ..Default::default()
            },
            verifier: Some(new_verifier("synthetic-passphrase").unwrap()),
            failures: 2,
        }
        .save(&lock)
        .unwrap();
        fs::write(&marker, b"2").unwrap();
        let index = mock();
        let ids = [Uuid::nil(), Uuid::new_v4()];
        index
            .set_password(&serde_json::json!({"current":ids[0],"parked":[ids[1]]}).to_string())
            .unwrap();
        let devices = [mock(), mock()];
        let folders = [Uuid::new_v4(), Uuid::new_v4()];
        for (entry, folder) in devices.iter().zip(folders) {
            entry.set_password(&serde_json::json!({
                "homeserver":"https://example.org", "folder":folder, "passphrase":Uuid::new_v4(),
                "session":{"user_id":"@alice:example.org","device_id":"TEST","access_token":"fixture"}
            }).to_string()).unwrap();
            let dir = root.join(folder.to_string());
            fs::create_dir(&dir).unwrap();
            for name in [
                "matrix-sdk-state.sqlite3",
                "matrix-sdk-crypto.sqlite3",
                "media",
            ] {
                fs::write(dir.join(name), b"fixture").unwrap();
            }
        }
        let audio = root.join("sound");
        fs::write(&audio, b"sound").unwrap();
        let policy = root.join(crate::security::CONFIG_FILE);
        fs::write(
            &policy,
            br#"{"allow_insecure_http":true,"allow_unverified_devices":true}"#,
        )
        .unwrap();
        assert!(crate::security::load_danger_zone_from(&policy).any_enabled());
        let unrelated = root.join("export");
        fs::write(&unrelated, b"keep").unwrap();
        let restart = || {
            finish_pending_erase_at(
                &lock,
                &marker,
                || {
                    crate::store::erase_profiles(root, &index, |id| {
                        ids.iter()
                            .position(|slot| *slot == id)
                            .map(|i| &devices[i])
                            .ok_or(ChatError::Storage)
                    })
                },
                || fs::remove_file(&audio),
            )
        };

        assert!(!restart().unwrap());
        assert!(devices.iter().all(|e| e.get_password().is_ok()));
        assert!(matches!(check(&lock, "incorrect"), Ok(Attempt::Erase)));
        // Simulate a blocked second profile. The first is gone, the retry manifest survives.
        let parked = root.join(folders[1].to_string());
        let moved = root.join("moved");
        fs::rename(&parked, &moved).unwrap();
        fs::write(&parked, b"obstruction").unwrap();
        assert!(restart().is_err());
        assert!(!root.join(folders[0].to_string()).exists());
        assert!(matches!(
            devices[0].get_password(),
            Err(keyring::Error::NoEntry)
        ));
        assert!(devices[1].get_password().is_ok() && index.get_password().is_ok());
        assert!(marker.exists() && Policy::read(&lock).unwrap().exhausted());
        fs::remove_file(&parked).unwrap();
        fs::rename(&moved, &parked).unwrap();
        assert!(restart().unwrap());
        assert!(!parked.exists() && !marker.exists() && !audio.exists());
        assert!(!crate::security::load_danger_zone_from(&policy).any_enabled());
        for item in [&lock, &index, &devices[0], &devices[1]] {
            assert!(matches!(item.get_password(), Err(keyring::Error::NoEntry)));
        }
        assert!(!restart().unwrap());
        assert_eq!(fs::read(unrelated).unwrap(), b"keep");
    }

    #[test]
    fn exact_018_pbkdf2_json_payload_migrates_cleanly_to_argon2id() {
        let entry = Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        let salt = Uuid::new_v4();
        let digest = derive_pbkdf2("246810", salt);
        // Exact JSON shape written by Federra 0.1.8.
        let v018_json = serde_json::json!({
            "options": { "pin": true, "away": 0, "idle": 5, "limit": 3 },
            "verifier": [salt, digest],
            "failures": 1
        })
        .to_string();
        entry.set_password(&v018_json).unwrap();
        let decoded = Policy::read(&entry).unwrap();
        assert_eq!(decoded.failures, 1);
        assert!(decoded.verifier.as_ref().unwrap().is_legacy());
        assert!(matches!(check(&entry, "246810"), Ok(Attempt::Accepted)));
        let upgraded = Policy::read(&entry).unwrap();
        assert_eq!(upgraded.failures, 0);
        assert!(!upgraded.verifier.as_ref().unwrap().is_legacy());
    }
}
