# App Store Review Readiness Audit — Federra 0.1.10 (macOS & iOS)

## 1) Executive Summary

- **App purpose:** Native Matrix messenger for macOS (Rust + GPUI) and iOS (SwiftUI + Matrix Rust SDK) supporting E2EE chats, threads, polls, voice messages, device & contact SAS verification, Spaces, folders, and local search.
- **Top 3 approval risks (status):**
  1. ~~Placeholder Bundle ID~~ → **Resolved:** Registered Universal Bundle ID `com.borzov.Federra` (`M52XKRAHF7`, Team `4C524G83X7`) with Push Notifications capability; updated [ios/project.yml](../ios/project.yml) and [scripts/package-macos.sh](../scripts/package-macos.sh).
  2. ~~UGC / Privacy Policy / EULA compliance (Guidelines 1.2 & 5.1.1)~~ → **Resolved:** Published Privacy Policy, Terms of Use (explicit zero-tolerance + 24-hour moderation escalation to `max@borzov.com`), and Support pages at `https://borzov.github.io/FederraApp/`; added affirmative unchecked-by-default Terms acceptance gate before sign-in/registration on both macOS and iOS.
  3. **Remaining pre-submit actions (require Apple ID web login / Matrix demo credentials):**
     - Create the App Store Connect app record once for `com.borzov.Federra` (via App Store Connect web UI or `asc web auth login && asc web apps create`), then run `scripts/asc-configure-appstore.sh <APP_ID>`.
     - Provision a Mac Installer Distribution certificate (`3rd Party Mac Developer Installer`) if uploading a `.pkg` for Mac App Store, and provide a demo Matrix account in App Review Notes.
- **Top 3 fast wins (already prepared in 0.1.10):**
  1. Canonical `asc metadata` packages for `en-US` and `ru` are ready and validated (`metadata/macos/`, `metadata/ios/`) with zero pricing/free words (Guideline 2.3.7).
  2. Required macOS `Info.plist` keys (`LSApplicationCategoryType`, `LSMinimumSystemVersion`, `NSHumanReadableCopyright`, `MACOS_BUNDLE_ID` override) and complete 4-key `PrivacyInfo.xcprivacy` manifests (`packaging/`, `ios/Resources/`) are in place.
  3. Fresh, high-resolution, sRGB-calibrated screenshots for both README and Mac App Store (`2560×1600`, opaque PNG) are generated in `docs/screenshots/`.

---

## 2) Risk Register (Prioritized)

| Priority | Area | Finding | Why Review Might Reject | Evidence | Recommendation | Effort | Confidence |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **P0** | Account / Signing | Placeholder Bundle ID `org.example.ElementNative` | Apple rejects `org.example.*` and requires a registered Bundle ID under team `4C524G83X7` | `ios/project.yml:34`, `scripts/package-macos.sh:95`, `asc bundle-ids list` | Register `com.borzov.Federra` (Universal) in Developer Portal & App Store Connect; pass `MACOS_BUNDLE_ID=com.borzov.Federra` and update `ios/project.yml` | S | High |
| **P0** | Content / UGC | Missing published Privacy Policy & Terms/EULA on Login (Guideline 1.2 & 5.1.1) | Messaging apps with public rooms / UGC require accessible Privacy Policy, Terms with zero-tolerance statement, blocking, reporting, and 24-hour abuse handling | `docs/privacy-policy.ru.md:3`, `src/account/login.rs`, `ios/Messenger.swift` | Finalize & publish HTTPS Privacy Policy + Terms of Use (en + ru); add links & affirmative acceptance before sign-in/registration, and specify support/escalation contact in App Review Notes | M | High |
| **P0** | Technical / macOS | Mac App Store `.pkg` packaging uses `--sandbox` patch + `sandbox.entitlements` | Guideline 2.4.5 requires App Sandbox and Guideline 2.5.1 bans private AppKit selectors (`gpui_platform_macos 0.3.0` requires `packaging/gpui-macos.patch`) | `scripts/package-macos.sh`, `scripts/build-sandbox-macos.sh`, `packaging/gpui-macos.patch` | Sign sandboxed release with `3rd Party Mac Developer Application` + `sandbox.entitlements`, then wrap with `productbuild --sign "3rd Party Mac Developer Installer"` | M | High |
| **P1** | Privacy / Legal | Encryption Export Compliance (`ITSAppUsesNonExemptEncryption`) not declared | Matrix uses E2EE (Olm/Megolm) + TLS; App Store Connect blocks submission until encryption compliance is answered | `ios/Info.plist`, `scripts/package-macos.sh` | Submit BIS public open-source notification (EAR 742.15(b)) or complete App Store Connect Export Compliance questionnaire and set `ITSAppUsesNonExemptEncryption` accordingly | S | High |
| **P1** | Account | Reviewer test account required (Guideline 2.1) | Login-gated apps without working demo credentials and sample rooms are rejected for incomplete review access | `src/account/login.rs`, `ios/Messenger.swift` | Provision a dedicated Matrix test account on a reachable HTTPS homeserver with sample encrypted + unencrypted rooms and include credentials in App Review Notes | S | High |
| **P1** | Account | SSO / OIDC account deletion fallback (Guideline 5.1.1(v)) | In-app account deletion supports password UIAA; servers requiring browser/SSO UIAA return `UnsupportedAuth` | `src/account/deletion.rs`, `ios/AccountDeletion.swift:52` | Document password-based test account in Review Notes and display server account-management guidance when `UnsupportedAuth` occurs | S | Med |
| **P1** | Privacy | Mac App Store PrivacyInfo `UserDefaults` check | `packaging/PrivacyInfo.xcprivacy` declares `FileTimestamp` + `DiskSpace`; GPUI reads `NSUserDefaults` on macOS | `packaging/PrivacyInfo.xcprivacy`, `docs/privacy-review.ru.md:37` | Run Xcode Privacy Report on final `.xcarchive` / `.app`; add `NSPrivacyAccessedAPICategoryUserDefaults` (`CA92.1`) if flagged by App Store Connect static scan | S | Med |
| **P2** | Availability | Storefront restriction (`UKR` excluded) | Maintainer release policy requires excluding Ukraine (`UKR`) before every submission | `docs/releases.md:27` | Configure territory availability explicitly in App Store Connect before clicking Submit | S | High |
| **P2** | Permissions | `com.apple.security.network.server` justification in Mac App Store | Sandbox entitlement `network.server` is reviewed closely; Federra only binds `127.0.0.1` for OAuth/SSO browser callback | `packaging/sandbox.entitlements:10`, `src/store/server/sso.rs` | Explain loopback-only Matrix SSO/OIDC callback in App Review Notes (see Section 5 below) | S | High |

---

## 3) Detailed Findings

### Privacy & Data Handling
- **What we verified:** Both [packaging/PrivacyInfo.xcprivacy](../packaging/PrivacyInfo.xcprivacy) and [ios/Resources/PrivacyInfo.xcprivacy](../ios/Resources/PrivacyInfo.xcprivacy) now contain all four required top-level keys (`NSPrivacyTracking=false`, `NSPrivacyTrackingDomains=[]`, `NSPrivacyCollectedDataTypes=[]`, `NSPrivacyAccessedAPITypes`), with zero third-party analytics or tracking SDKs in `Cargo.toml`.
- **Action before submit:** Replace the draft banner in [docs/privacy-policy.ru.md](privacy-policy.ru.md), publish English + Russian versions at permanent HTTPS URLs, and update `privacyPolicyUrl` in `metadata/macos/app-info/*.json` and `metadata/ios/app-info/*.json`.

### Permissions & Entitlements
- **iOS (`ios/project.yml`):** All four runtime permission descriptions (`NSLocationWhenInUseUsageDescription`, `NSMicrophoneUsageDescription`, `NSFaceIDUsageDescription`, `NSCameraUsageDescription`) are clear, specific, and localized via `scripts/localize.py` across all 11 languages.
- **macOS (`scripts/package-macos.sh` & `packaging/sandbox.entitlements`):** `NSMicrophoneUsageDescription` is localized in all 11 `.lproj/InfoPlist.strings`. `LSApplicationCategoryType` (`public.app-category.social-networking`), `LSMinimumSystemVersion` (`13.0`), and `NSHumanReadableCopyright` are now injected. Sandboxed smoke test (`scripts/package-macos.sh --sandbox && scripts/test-sandbox-macos.sh --run`) passes with zero private AppKit selectors (`scripts/check-appkit.sh`).

### Monetization
- **Status:** No IAP, subscriptions, ads, or external payment prompts exist. Metadata (`metadata/macos/`, `metadata/ios/`) and screenshots contain no "Free" / pricing terms (Guideline 2.3.7 compliant).

### Account & Authentication
- **Sign in with Apple (Guideline 4.8):** Federra connects to user-chosen Matrix homeservers (password, Matrix SSO, Matrix OIDC) and does not integrate consumer third-party social login SDKs (Google/Facebook/Twitter); note this clearly in App Review Notes.
- **Account deletion (Guideline 5.1.1(v)):** Implemented natively on both desktop (`Settings → Account → Delete account`) and iOS ([ios/AccountDeletion.swift](../ios/AccountDeletion.swift)).

### Content / UGC & Safety (Guideline 1.2)
- **Existing protections:** User blocking (`src/organize.rs`, `ios/OrganizationView.swift`, synced via `m.ignored_user_list` with instant local removal of blocked users' messages), content reporting (`Report` for user, message, or room), link homograph / unsafe scheme inspection (`src/security.rs`, `ios/Tests/PrivacyTests.swift`), and directional control stripping.
- **Remaining gap:** Add Terms of Use / EULA acceptance with zero-tolerance clause before sign-in/registration and publish a support/moderation contact email with a 24-hour response commitment for publisher-operated services.

### Technical Stability & Performance
- **Verified on 0.1.10:**
  - `cargo test --features desktop-tests`: 309 passed, 0 failed.
  - `cargo clippy --all-targets --features desktop-tests -- -D warnings` & `--features desktop`: 0 warnings.
  - `cargo check --lib --locked` (iOS shared core): 0 warnings.
  - `cargo fmt --check`: clean.
  - `scripts/package-macos.sh --sandbox && scripts/test-sandbox-macos.sh --run`: `Sandbox storage, Keychain, loopback and window OK`.

---

## 4) Reviewer Experience Checklist

- [x] **Install & launch:** Opens cleanly inside App Sandbox (`--sandbox-smoke` verified).
- [x] **First-run clarity:** Clear Matrix ID + server discovery login flow; localized in 11 languages.
- [x] **Required permissions:** Microphone, Camera (iOS QR), Location (iOS optional), Face ID (iOS optional) requested only on explicit user action, never on launch.
- [x] **Core feature access:** Encrypted messaging, threads, polls, reactions, voice notes, search, folders, Spaces, SAS verification, key backup, chat export.
- [x] **Blocking & reporting:** Instant local filtering on block; message/user/room reporting with explicit disclosure.
- [x] **Account deletion:** In-app permanent Matrix account deactivation with password confirmation.
- [ ] **Publisher URLs & demo credentials:** Pending final Privacy Policy URL, Terms/EULA link, and dedicated App Review test account.

---

## 5) Suggested App Review Notes (Ready to Paste)

```text
Thank you for reviewing Federra!

ABOUT FEDERRA
Federra is an open-source, native client for the decentralized Matrix protocol (matrix.org). Users connect to their own self-hosted Matrix homeserver, an organization server, or any public Matrix server. Federra does not include third-party social login SDKs, ads, tracking, or in-app purchases.

TEST ACCOUNT
Homeserver: https://<your-test-homeserver.example>
Matrix ID: @reviewer:<your-test-homeserver.example>
Password: <provide-demo-password>

HOW TO TEST KEY FEATURES
1. Sign in with the Matrix ID and password above. Sample encrypted and unencrypted rooms are pre-populated.
2. Open a chat to send text, emoji, replies (double-click any message), reactions, polls, or inline voice messages (microphone permission is requested only when clicking the mic icon).
3. Use Cmd+Shift+F (macOS) to test local Global Search across chats, authors, and filenames.
4. Right-click any message to inspect Edit History, Event Source JSON, or select multiple messages (Shift+Click) to copy or bulk-delete your own messages.
5. Open Chat Header "..." -> Export chat to export history as TXT, HTML, or JSON, or open Chat Info -> Member Profile to test interactive SAS emoji verification, user blocking, and reporting.
6. Open Settings (Cmd+,) -> Account -> Delete account to inspect the in-app account deletion flow (please do not delete the shared demo account if testing on multiple platforms, or use a throwaway account).

SANDBOX ENTITLEMENTS (macOS)
- com.apple.security.network.server: Used strictly to bind a temporary localhost (127.0.0.1 / ::1) callback listener during Matrix SSO / OIDC browser sign-in, and closed immediately upon completion or cancellation.
- com.apple.security.device.audio-input: Used only when the user explicitly starts recording a voice message.
- com.apple.security.files.user-selected.read-write: Used via standard NSOpenPanel / NSSavePanel when attaching files, choosing avatars, exporting chat history, or exporting/importing encrypted E2EE room key files.

ENCRYPTION
Federra implements standard end-to-end encryption (Olm / Megolm) via the Matrix Rust SDK and TLS via rustls.

PUBLIC INFORMATION & LEGAL
Website: https://borzov.github.io/FederraApp/
Privacy Policy: https://borzov.github.io/FederraApp/privacy.html
Terms of Use (zero-tolerance policy & 24-hour abuse escalation): https://borzov.github.io/FederraApp/terms.html
Support: https://borzov.github.io/FederraApp/support.html (max@borzov.com)
```

---

## 6) App Store Connect Submission Commands (`asc`)

Once `com.borzov.Federra` is registered and the Privacy Policy URL + test account are finalized:

```bash
# 1. Validate canonical metadata locally
asc metadata validate --dir ./metadata/macos --output table
asc metadata validate --dir ./metadata/ios --output table

# 2. Preview & push metadata (replace APP_ID after creating app in App Store Connect)
asc metadata push --app "APP_ID" --version "0.1.10" --platform MAC_OS --dir "./metadata/macos" --dry-run --output table
asc metadata push --app "APP_ID" --version "0.1.10" --platform IOS --dir "./metadata/ios" --dry-run --output table

# 3. Verify storefront availability excludes Ukraine (UKR) per docs/releases.md before submission
```
