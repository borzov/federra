//! Security policy, Danger Zone risk confirmations, and Matrix E2EE trust shields.
use crate::{ChatError, Session, tr};
use futures_util::{StreamExt, stream};
use matrix_sdk::{Room, RoomMemberships};
use matrix_sdk_crypto::{
    CollectStrategy, DecryptionSettings, IdentityState, RoomIdentityProvider, TrustRequirement,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Opt-in security relaxations. Every field defaults to `false` (strictest mode).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct DangerZoneSettings {
    /// Relax E2EE device trust from `IdentityBasedStrategy` + `CrossSignedOrLegacy`
    /// to `AllDevices` + `Untrusted`.
    #[serde(default)]
    pub allow_unverified_devices: bool,
    /// Permit plain `http://` homeserver connections (for local/dev testing only).
    #[serde(default)]
    pub allow_insecure_http: bool,
}

impl DangerZoneSettings {
    pub fn collect_strategy(&self) -> CollectStrategy {
        if self.allow_unverified_devices {
            CollectStrategy::AllDevices
        } else {
            CollectStrategy::IdentityBasedStrategy
        }
    }

    pub fn decryption_settings(&self) -> DecryptionSettings {
        DecryptionSettings {
            sender_device_trust_requirement: if self.allow_unverified_devices {
                TrustRequirement::Untrusted
            } else {
                TrustRequirement::CrossSignedOrLegacy
            },
        }
    }

    pub fn https_only(&self) -> bool {
        !self.allow_insecure_http
    }

    pub fn any_enabled(&self) -> bool {
        self.allow_unverified_devices || self.allow_insecure_http
    }

    pub fn notice(&self) -> Option<&'static str> {
        match (self.allow_unverified_devices, self.allow_insecure_http) {
            (false, false) => None,
            (true, false) => Some(tr(
                "Разрешена передача ключей неподписанным устройствам",
                "Key sharing with unsigned devices allowed",
            )),
            (false, true) => Some(tr("Разрешён локальный HTTP", "Local HTTP allowed")),
            (true, true) => Some(tr(
                "Разрешены локальный HTTP и передача ключей неподписанным устройствам",
                "Local HTTP and key sharing with unsigned devices allowed",
            )),
        }
    }

    pub fn is_enabled(&self, option: DangerOption) -> bool {
        match option {
            DangerOption::AllowUnverifiedDevices => self.allow_unverified_devices,
            DangerOption::AllowInsecureHttp => self.allow_insecure_http,
        }
    }

    pub fn set(&mut self, option: DangerOption, enabled: bool) {
        match option {
            DangerOption::AllowUnverifiedDevices => self.allow_unverified_devices = enabled,
            DangerOption::AllowInsecureHttp => self.allow_insecure_http = enabled,
        }
    }
}

/// Every Danger Zone relaxation requires explicit user confirmation with a risk warning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum DangerOption {
    AllowUnverifiedDevices,
    AllowInsecureHttp,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct DangerWarning {
    pub title: String,
    pub summary: String,
    pub risks: Vec<String>,
    pub confirm_label: String,
}

#[uniffi::export]
pub fn danger_warning(option: DangerOption) -> DangerWarning {
    match option {
        DangerOption::AllowUnverifiedDevices => DangerWarning {
            title: tr(
                "Разрешить отправку ключей неверифицированным устройствам?",
                "Allow sharing keys with unverified devices?",
            )
            .into(),
            summary: tr(
                "По умолчанию Federra использует строгий режим доверия (MSC4153): ключи шифрования отправляются только устройствам, подписанным кросс-подписью их владельца, а автоматическая пересылка исторических ключей отключена.",
                "By default, Federra enforces strict device trust (MSC4153): room keys are only shared with devices cross-signed by their owner, and automatic historical key forwarding is disabled.",
            )
            .into(),
            risks: vec![
                tr(
                    "Скомпрометированный или вредоносный сервер может незаметно подмешать чужое неподписанное устройство в список устройств собеседника и получить ключи новых сообщений.",
                    "A compromised or malicious homeserver could silently inject an unsigned device into a contact's device list and receive keys for new messages.",
                )
                .into(),
                tr(
                    "Клиент начнёт расшифровывать сообщения от неподписанных устройств без криптографического подтверждения авторства.",
                    "The client will decrypt messages from unsigned devices without cryptographic proof of device ownership.",
                )
                .into(),
                tr(
                    "Изменение вступит в силу при следующем входе или перезапуске Federra.",
                    "This change takes effect on the next sign-in or restart of Federra.",
                )
                .into(),
            ],
            confirm_label: tr(
                "Понимаю риски, ослабить защиту E2EE",
                "I understand the risks, relax E2EE trust",
            )
            .into(),
        },
        DangerOption::AllowInsecureHttp => DangerWarning {
            title: tr(
                "Разрешить незашифрованные HTTP-подключения?",
                "Allow unencrypted HTTP connections?",
            )
            .into(),
            summary: tr(
                "HTTP доступен только для явно указанного локального сервера (localhost, 127.0.0.1 или [::1]). Автоматический поиск сервера всегда требует HTTPS.",
                "HTTP is limited to explicit local servers (localhost, 127.0.0.1 or [::1]). Automatic discovery always requires HTTPS.",
            )
            .into(),
            risks: vec![
                tr(
                    "Логин, пароль, токены доступа и метаданные комнат (кто с кем и когда общается) могут быть перехвачены в открытом виде в сети (MITM).",
                    "Passwords, access tokens, and room metadata can be intercepted in plaintext on the network (MITM).",
                )
                .into(),
                tr(
                    "Активный злоумышленник в сети сможет подменить ответы сервера, списки ключей устройств и вложения в незашифрованных чатах.",
                    "An active network attacker could tamper with server responses, device key lists, and unencrypted room attachments.",
                )
                .into(),
                tr(
                    "Не используйте этот режим для публичных серверов и реальных переписок.",
                    "Never enable this mode for public servers or real conversations.",
                )
                .into(),
            ],
            confirm_label: tr(
                "Понимаю риски, разрешить HTTP",
                "I understand the risks, allow HTTP",
            )
            .into(),
        },
    }
}

pub(crate) const CONFIG_FILE: &str = "security.json";

fn config_path() -> Result<PathBuf, ChatError> {
    Ok(dirs::data_local_dir()
        .ok_or(ChatError::Storage)?
        .join("ElementNative")
        .join(CONFIG_FILE))
}

pub(crate) fn load_danger_zone_from(path: &Path) -> DangerZoneSettings {
    // Fail closed: any missing, unreadable, or malformed config reverts to strictest defaults.
    let Ok(bytes) = std::fs::read(path) else {
        return DangerZoneSettings::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub(crate) fn save_danger_zone_to(
    path: &Path,
    settings: DangerZoneSettings,
) -> Result<(), ChatError> {
    if let Some(parent) = path.parent() {
        crate::private_dir(parent).map_err(|_| ChatError::Storage)?;
    }
    let data = serde_json::to_vec_pretty(&settings).map_err(|_| ChatError::Storage)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, data).map_err(|_| ChatError::Storage)?;
    std::fs::rename(&tmp, path).map_err(|_| ChatError::Storage)?;
    Ok(())
}

static DANGER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(feature = "desktop")]
pub(crate) fn reset_danger_zone(root: &Path) -> Result<(), ChatError> {
    let _guard = DANGER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match std::fs::remove_file(root.join(CONFIG_FILE)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ChatError::Storage),
    }
}

pub(crate) fn update_danger_zone_at(
    path: &Path,
    option: DangerOption,
    enabled: bool,
) -> Result<DangerZoneSettings, ChatError> {
    let _guard = DANGER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut current = load_danger_zone_from(path);
    current.set(option, enabled);
    save_danger_zone_to(path, current)?;
    Ok(current)
}

#[uniffi::export]
pub fn load_danger_zone() -> DangerZoneSettings {
    let _guard = DANGER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    config_path()
        .map(|path| load_danger_zone_from(&path))
        .unwrap_or_default()
}

#[uniffi::export]
pub fn save_danger_zone(settings: DangerZoneSettings) -> Result<(), ChatError> {
    let _guard = DANGER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = config_path()?;
    save_danger_zone_to(&path, settings)
}

#[uniffi::export]
pub fn update_danger_zone(
    option: DangerOption,
    enabled: bool,
) -> Result<DangerZoneSettings, ChatError> {
    let path = config_path()?;
    update_danger_zone_at(&path, option, enabled)
}

/// Visual trust indicator ("shield") for an encrypted room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum TrustShield {
    #[default]
    Unencrypted,
    /// Complete check: all other room members and their devices are verified via cross-signing.
    Verified,
    /// Complete check: all other members' devices are cross-signed by their owners (no violations).
    CrossSigned,
    /// Inspection could not cover all members/devices (SDK error, unsynced members, or large room).
    Incomplete,
    /// At least one member has an unsigned/unverified device or no published identity.
    UnverifiedDevices,
    /// At least one previously verified member changed their cryptographic identity.
    IdentityChanged,
    /// A remembered, personally unverified master key changed.
    PinChanged,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct RoomTrust {
    pub shield: TrustShield,
    pub unsigned_users: Vec<String>,
    pub detail: String,
}

impl RoomTrust {
    fn apply_changes(&mut self, states: &[(String, IdentityState)]) {
        let mut lines = Vec::new();
        for (state, shield) in [
            (
                IdentityState::VerificationViolation,
                TrustShield::IdentityChanged,
            ),
            (IdentityState::PinViolation, TrustShield::PinChanged),
        ] {
            let ids: Vec<_> = states
                .iter()
                .filter(|(_, s)| *s == state)
                .map(|(id, _)| sanitize_display_text(id))
                .collect();
            if !ids.is_empty() {
                if lines.is_empty() {
                    self.shield = shield;
                }
                lines.push(format!(
                    "{} · {}",
                    trust_detail_with(shield, Default::default()),
                    ids.join(", ")
                ));
            }
        }
        if !lines.is_empty() {
            lines.push(tr(
                "До отправки откройте профиль контакта в Element под тем же аккаунтом. Начните проверку и сверьте эмодзи лично или по знакомому каналу связи.",
                "Before sending, open the contact’s profile in Element using the same account. Start verification and compare emoji in person or over a known channel."
            ).into());
            self.detail = lines.join("\n");
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MemberTrust {
    pub verified: bool,
    pub violation: bool,
    pub has_identity: bool,
    pub has_unsigned_device: bool,
}

pub(crate) const MAX_INSPECTED_MEMBERS: usize = 64;

pub(crate) fn classify_room_trust(
    encrypted: bool,
    members: &[MemberTrust],
    incomplete: bool,
) -> TrustShield {
    if !encrypted {
        return TrustShield::Unencrypted;
    }
    // Critical security warnings always take precedence, even during partial inspection.
    if members.iter().any(|m| m.violation) {
        return TrustShield::IdentityChanged;
    }
    if members
        .iter()
        .any(|m| !m.has_identity || m.has_unsigned_device)
    {
        return TrustShield::UnverifiedDevices;
    }
    // Never claim Verified or CrossSigned when data is missing, errored, or truncated.
    if incomplete || members.is_empty() {
        return TrustShield::Incomplete;
    }
    if members.iter().all(|m| m.verified) {
        return TrustShield::Verified;
    }
    TrustShield::CrossSigned
}

pub(crate) fn trust_detail_with(shield: TrustShield, danger: DangerZoneSettings) -> String {
    match shield {
        TrustShield::Unencrypted => String::new(),
        TrustShield::Verified => tr(
            "Все собеседники и их устройства подтверждены",
            "All participants and their devices are verified",
        )
        .into(),
        TrustShield::CrossSigned => tr(
            "Сквозное шифрование · устройства подписаны владельцами",
            "End-to-end encrypted · devices are cross-signed by their owners",
        )
        .into(),
        TrustShield::Incomplete => tr(
            "Сквозное шифрование · проверка устройств неполная (часть данных недоступна или слишком большая комната)",
            "End-to-end encrypted · device verification incomplete (unavailable data or large room)",
        )
        .into(),
        TrustShield::UnverifiedDevices => {
            if danger.allow_unverified_devices {
                tr(
                    "Внимание: в чате есть неподписанные устройства, а в Опасной зоне разрешена отправка им ключей",
                    "Warning: unsigned devices detected while Danger Zone allows sharing keys with them",
                )
                .into()
            } else {
                tr(
                    "В чате есть неподписанные устройства — ключи им не отправляются в строгом режиме",
                    "Unsigned devices detected — keys are withheld in strict mode",
                )
                .into()
            }
        }
        TrustShield::PinChanged => tr("Изменился запомненный ключ", "Remembered key changed").into(),
        TrustShield::IdentityChanged => tr(
            "Изменился ранее проверенный ключ",
            "Previously verified key changed",
        )
        .into(),
    }
}

// An empty SDK device list is insufficient evidence, even for a verified identity.
fn has_unsigned_device(mut trusted: impl Iterator<Item = bool>) -> Option<bool> {
    Some(!trusted.next()? || trusted.any(|device| !device))
}

pub(crate) async fn inspect_room_trust(session: &Session, room: &Room) -> RoomTrust {
    let encrypted = room.encryption_state().is_encrypted();
    if !encrypted {
        return RoomTrust::default();
    }
    let client = &session.client;
    let danger = session.active_security_settings();
    let me = client.user_id();
    let expected_others = room
        .joined_members_count()
        .saturating_sub(u64::from(me.is_some()));
    let Ok(members) = room.members_no_sync(RoomMemberships::JOIN).await else {
        let shield = classify_room_trust(true, &[], true);
        return RoomTrust {
            unsigned_users: Vec::new(),
            shield,
            detail: trust_detail_with(shield, danger),
        };
    };
    let others: Vec<_> = members
        .into_iter()
        .filter(|member| me != Some(member.user_id()))
        .collect();
    let mut incomplete = me.is_none()
        || (others.len() as u64) != expected_others
        || others.len() > MAX_INSPECTED_MEMBERS;
    // Check every known identity locally. Only the more expensive device
    // inspection is capped. Never cache evidence for a positive shield.
    let identities: Vec<_> =
        stream::iter(others.iter().enumerate().map(|(i, member)| async move {
            let uid = member.user_id();
            let lookup = session
                .feed
                .get()
                .filter(|_| i >= MAX_INSPECTED_MEMBERS)
                .map(|feed| {
                    feed.room_cache
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .identity_lookup(uid)
                })
                .unwrap_or_default();
            let state = lookup
                .get_or_init(|| async {
                    room.user_identity(uid).await.map(|id| room.state_of(&id))
                })
                .await;
            (uid.to_string(), state.clone())
        }))
        .buffered(8)
        .collect()
        .await;
    let encryption = client.encryption();
    let mut unsigned_users = Vec::new();
    let mut states = Vec::with_capacity(others.len().min(MAX_INSPECTED_MEMBERS));
    // Cap per-room inspection so large rooms never block the UI, marking status Incomplete instead of Verified.
    for (member, (_, identity)) in others.iter().zip(&identities).take(MAX_INSPECTED_MEMBERS) {
        let uid = member.user_id();
        // RoomIdentityProvider folds store errors into missing identities.
        if identity.is_none() && encryption.get_user_identity(uid).await.is_err() {
            incomplete = true;
            continue;
        }
        let has_identity = identity.is_some();
        let verified = matches!(identity, Some(IdentityState::Verified));
        let violation = matches!(identity, Some(IdentityState::VerificationViolation));
        let unsigned = encryption
            .get_user_devices(uid)
            .await
            .ok()
            .and_then(|devices| {
                // IdentityBasedStrategy checks the owner's signature independently of
                // whether we personally verified the owner or locally trusted a device.
                has_unsigned_device(devices.devices().map(|d| d.is_cross_signed_by_owner()))
            });
        if unsigned.is_none() {
            incomplete = true;
            // Keep known identity violations even when the device list is unavailable.
            if !has_identity {
                continue;
            }
        }
        if unsigned == Some(true) {
            unsigned_users.push(uid.to_string());
        }
        states.push(MemberTrust {
            verified,
            violation,
            has_identity,
            has_unsigned_device: unsigned.unwrap_or(false),
        });
    }
    let shield = classify_room_trust(true, &states, incomplete);
    let mut trust = RoomTrust {
        unsigned_users,
        shield,
        detail: trust_detail_with(shield, danger),
    };
    let known: Vec<_> = identities
        .into_iter()
        .filter_map(|(id, state)| Some((id, state?)))
        .collect();
    trust.apply_changes(&known);
    trust
}

#[uniffi::export]
impl Session {
    /// Policy used to build this client, independent of pending preference changes.
    pub fn active_security_settings(&self) -> DangerZoneSettings {
        self.store.danger
    }

    pub fn room_trust(&self, room_id: String) -> Result<RoomTrust, ChatError> {
        let room = self.room(&room_id)?;
        Ok(self.runtime.block_on(inspect_room_trust(self, &room)))
    }
}

/// Strips Unicode bidirectional override/isolate controls and control characters
/// to prevent filename, sender-name, and room-title spoofing (Trojan Source / RLO).
#[uniffi::export]
pub fn sanitize_display_text(input: &str) -> String {
    input
        .chars()
        .filter_map(|c| {
            if matches!(
                c,
                '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
            ) {
                None
            } else if matches!(c, '\r' | '\n' | '\t') {
                Some(' ')
            } else if c.is_control() {
                None
            } else {
                Some(c)
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LinkInspection {
    pub safe: bool,
    pub punycode_host: Option<String>,
    pub suspicious_homograph: bool,
    pub warning: Option<String>,
}

/// Inspects a URL for unsafe schemes and IDN / punycode homograph spoofing.
#[uniffi::export]
pub fn inspect_link(url: &str) -> LinkInspection {
    if !crate::formatting::safe_link(url) {
        return LinkInspection {
            safe: false,
            punycode_host: None,
            suspicious_homograph: false,
            warning: Some(
                tr(
                    "Ссылка отклонена: небезопасная схема или символы.",
                    "Link blocked: unsafe scheme or characters.",
                )
                .into(),
            ),
        };
    }
    let Ok(parsed) = url::Url::parse(url) else {
        return LinkInspection {
            safe: false,
            punycode_host: None,
            suspicious_homograph: false,
            warning: None,
        };
    };
    let Some(host) = parsed.host_str() else {
        return LinkInspection {
            safe: true,
            punycode_host: None,
            suspicious_homograph: false,
            warning: None,
        };
    };
    let is_idn = host
        .split('.')
        .any(|label| label.to_ascii_lowercase().starts_with("xn--"));
    if is_idn {
        let puny = host.to_owned();
        let warning = format!(
            "{}\n{puny}",
            tr(
                "Внимание: домен использует интернациональные символы (IDN/Punycode) и может имитировать другой сайт. Реальный адрес:",
                "Warning: this domain uses internationalized characters (IDN/Punycode) and may spoof another site. Actual host:",
            )
        );
        return LinkInspection {
            safe: true,
            punycode_host: Some(puny),
            suspicious_homograph: true,
            warning: Some(warning),
        };
    }
    LinkInspection {
        safe: true,
        punycode_host: None,
        suspicious_homograph: false,
        warning: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn danger_zone_defaults_are_strict_and_fail_closed() {
        let defaults = DangerZoneSettings::default();
        assert!(!defaults.allow_unverified_devices);
        assert!(!defaults.allow_insecure_http);
        assert!(!defaults.any_enabled());
        assert_eq!(
            defaults.collect_strategy(),
            CollectStrategy::IdentityBasedStrategy
        );
        assert!(matches!(
            defaults
                .decryption_settings()
                .sender_device_trust_requirement,
            TrustRequirement::CrossSignedOrLegacy
        ));
        assert!(defaults.https_only());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("security.json");
        assert_eq!(load_danger_zone_from(&path), DangerZoneSettings::default());

        // Corrupted JSON must fail closed to strict defaults.
        std::fs::write(&path, b"{not-valid-json").unwrap();
        assert_eq!(load_danger_zone_from(&path), DangerZoneSettings::default());
    }

    #[test]
    fn danger_zone_persists_and_relaxes_only_selected_controls() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("security.json");

        let mut settings = DangerZoneSettings::default();
        settings.set(DangerOption::AllowUnverifiedDevices, true);
        assert_eq!(settings.collect_strategy(), CollectStrategy::AllDevices);
        assert!(matches!(
            settings
                .decryption_settings()
                .sender_device_trust_requirement,
            TrustRequirement::Untrusted
        ));
        assert!(settings.https_only());

        save_danger_zone_to(&path, settings).unwrap();
        let loaded = load_danger_zone_from(&path);
        assert_eq!(loaded, settings);
        assert!(loaded.is_enabled(DangerOption::AllowUnverifiedDevices));
        assert!(!loaded.is_enabled(DangerOption::AllowInsecureHttp));

        // Sequential per-option updates never overwrite sibling flags and restore strict mode.
        let both = update_danger_zone_at(&path, DangerOption::AllowInsecureHttp, true).unwrap();
        assert!(both.allow_unverified_devices);
        assert!(both.allow_insecure_http);
        let only_http =
            update_danger_zone_at(&path, DangerOption::AllowUnverifiedDevices, false).unwrap();
        assert!(!only_http.allow_unverified_devices);
        assert!(only_http.allow_insecure_http);
        let strict = update_danger_zone_at(&path, DangerOption::AllowInsecureHttp, false).unwrap();
        assert_eq!(strict, DangerZoneSettings::default());
        assert_eq!(load_danger_zone_from(&path), DangerZoneSettings::default());
    }

    #[test]
    fn every_danger_option_has_a_complete_risk_warning() {
        for option in [
            DangerOption::AllowUnverifiedDevices,
            DangerOption::AllowInsecureHttp,
        ] {
            let warning = danger_warning(option);
            assert!(!warning.title.trim().is_empty());
            assert!(!warning.summary.trim().is_empty());
            assert!(warning.risks.len() >= 2);
            assert!(warning.risks.iter().all(|r| !r.trim().is_empty()));
            assert!(!warning.confirm_label.trim().is_empty());
        }
    }

    #[test]
    fn missing_devices_are_distinct_from_a_trusted_set() {
        assert_eq!(has_unsigned_device([].into_iter()), None);
        assert_eq!(has_unsigned_device([true, true].into_iter()), Some(false));
        assert_eq!(has_unsigned_device([true, false].into_iter()), Some(true));
        assert_eq!(has_unsigned_device([false, true].into_iter()), Some(true));
    }

    #[test]
    fn changed_keys_beyond_device_limit_identify_each_contact_and_prioritize_verified() {
        let mut trust = RoomTrust {
            shield: TrustShield::Incomplete,
            ..Default::default()
        };
        let mut changes = Vec::new();
        for i in 0..=MAX_INSPECTED_MEMBERS {
            changes.push((format!("@user{i}:example.org"), IdentityState::Pinned));
        }
        changes.push(("@pinned:example.org".into(), IdentityState::PinViolation));
        trust.apply_changes(&changes);
        assert_eq!(trust.shield, TrustShield::PinChanged);
        changes.push((
            "@verified:example.org".into(),
            IdentityState::VerificationViolation,
        ));
        trust.apply_changes(&changes);
        assert_eq!(trust.shield, TrustShield::IdentityChanged);
        assert!(trust.detail.contains("@pinned:example.org"));
        assert!(trust.detail.contains("@verified:example.org"));
        assert!(!trust.detail.contains("@user0:"));
        assert!(trust.detail.contains("Element"));
    }

    #[test]
    fn trust_shield_classification_never_claims_positive_trust_on_incomplete_data() {
        assert_eq!(
            classify_room_trust(false, &[], false),
            TrustShield::Unencrypted
        );
        assert_eq!(
            classify_room_trust(false, &[], true),
            TrustShield::Unencrypted
        );
        assert_eq!(
            classify_room_trust(true, &[], false),
            TrustShield::Incomplete
        );
        // SDK error or unsynced members must never produce CrossSigned or Verified.
        assert_eq!(
            classify_room_trust(true, &[], true),
            TrustShield::Incomplete
        );

        let verified = MemberTrust {
            verified: true,
            violation: false,
            has_identity: true,
            has_unsigned_device: false,
        };
        let cross_signed = MemberTrust {
            verified: false,
            violation: false,
            has_identity: true,
            has_unsigned_device: false,
        };
        let unsigned = MemberTrust {
            verified: false,
            violation: false,
            has_identity: true,
            has_unsigned_device: true,
        };
        let violated = MemberTrust {
            verified: false,
            violation: true,
            has_identity: true,
            has_unsigned_device: false,
        };

        assert_eq!(
            classify_room_trust(true, &[verified, verified], false),
            TrustShield::Verified
        );
        // Large room or partial SDK error with verified subset must report Incomplete, never Verified.
        let large_subset = vec![verified; MAX_INSPECTED_MEMBERS];
        assert_eq!(
            classify_room_trust(true, &large_subset, true),
            TrustShield::Incomplete
        );
        assert_eq!(
            classify_room_trust(true, &[verified, cross_signed], false),
            TrustShield::CrossSigned
        );
        assert_eq!(
            classify_room_trust(true, &[verified, cross_signed], true),
            TrustShield::Incomplete
        );
        // Real security problems always override Incomplete.
        assert_eq!(
            classify_room_trust(true, &[verified, unsigned], true),
            TrustShield::UnverifiedDevices
        );
        assert_eq!(
            classify_room_trust(true, &[verified, unsigned, violated], true),
            TrustShield::IdentityChanged
        );
        assert_eq!(
            classify_room_trust(true, &[verified, unsigned, violated], false),
            TrustShield::IdentityChanged
        );

        // Danger Zone relaxation must be accurately reflected in the detail message.
        let strict_msg = trust_detail_with(
            TrustShield::UnverifiedDevices,
            DangerZoneSettings::default(),
        );
        let relaxed_msg = trust_detail_with(
            TrustShield::UnverifiedDevices,
            DangerZoneSettings {
                allow_unverified_devices: true,
                allow_insecure_http: false,
            },
        );
        assert_ne!(strict_msg, relaxed_msg);
        assert!(
            !trust_detail_with(TrustShield::Incomplete, DangerZoneSettings::default()).is_empty()
        );
    }

    #[test]
    fn sanitize_display_text_strips_bidi_overrides_and_control_characters() {
        // Classic RLO filename spoofing: "invoice_gpj.exe" visually rendered as "invoice_exe.jpg".
        let spoofed = "invoice_\u{202e}gpj.exe";
        assert_eq!(sanitize_display_text(spoofed), "invoice_gpj.exe");

        let isolates = "\u{2066}Admin\u{2069}\u{200f}\u{061c}\x00\nLine2";
        assert_eq!(sanitize_display_text(isolates), "Admin Line2");
    }

    #[test]
    fn inspect_link_flags_idn_homographs_and_blocks_unsafe_schemes() {
        let clean = inspect_link("https://matrix.org/docs");
        assert!(clean.safe);
        assert!(!clean.suspicious_homograph);
        assert!(clean.warning.is_none());

        // Cyrillic 'а' (U+0430) in "аpple.com" -> punycode "xn--pple-43d.com".
        let homograph = inspect_link("https://\u{0430}pple.com/login");
        assert!(homograph.safe);
        assert!(homograph.suspicious_homograph);
        assert_eq!(homograph.punycode_host.as_deref(), Some("xn--pple-43d.com"));
        assert!(homograph.warning.is_some());

        let raw_puny = inspect_link("https://xn--pple-43d.com/login");
        assert!(raw_puny.suspicious_homograph);

        let js = inspect_link("javascript:alert(1)");
        assert!(!js.safe);
    }
}
