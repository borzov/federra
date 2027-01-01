<div align="center">
  <img src="ios/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon.png" alt="" width="88" height="88">
  <h1>Federra</h1>
  <p><strong>Your conversations. Your server. Your freedom.</strong></p>
  <p>A fast, easy-to-use native Matrix messenger for macOS, Windows and iOS.</p>
  <p><a href="#getting-started">Get started</a> · <a href="#screenshots">Screenshots</a> · <a href="docs/guide.ru.md">Руководство на русском</a> · <a href="ROADMAP.md">Roadmap</a></p>
</div>

[![Federra on macOS showing a group chat with Alpine photos, a trail map and a reply with reactions](docs/screenshots/chat.png)](docs/screenshots/chat.png)

Sign in with your existing [Matrix](https://matrix.org/) account and keep your rooms and contacts. Federra works with your own homeserver, a community server or a public one.

You can chat in encrypted rooms, send voice messages, run polls and find shared files. Federra is still in early development.

**Direct calls between Federra clients.** Update both devices. When the caller’s server lacks Matrix sticky events, Federra uses an encrypted invitation and device-to-device confirmation in one-to-one chats. Keep both apps open. If the caller uses a different LiveKit service, check its address before sharing a temporary OpenID token. The approval expires with the call. This compatibility mode requires both devices to be signed by their owners.

**Native call preview on macOS 0.2.1.** Call from an encrypted direct chat or join a group call using the phone or camera button. In a group, each participant joins from the chat. Group calls require Matrix 2.0 sticky events and a LiveKit service URL. Use the chat button to minimize the call and return from the chat banner. Click your preview to move it. In a group, pin a speaker from the participant list or a video tile. Closing the window ends the call. You can answer a video call with audio only, turn on your camera later, and select the microphone, speakers or camera in Devices. Click Share window to send one window without system audio. Stop sharing from the call or chat without disconnecting. See the [native call tests](docs/calls-0.2.1.ru.md).

**Native call preview on iPhone 0.2.1.** Use the phone menu in an encrypted chat with LiveKit. Answer an incoming video call with or without your camera. Tap or drag your preview to move it, pin someone in a group, or expand a shared screen. Choose **More** to switch cameras or audio output. **Share** sends only the Federra window, including any chat or photo you open. App audio stays private. Return from the chat banner or stop sharing there. Leaving the app stops sharing and turns off your camera. Locking Federra ends the call.

**Call preview on Windows.** Start a voice or video call in an encrypted chat on a MatrixRTC server with LiveKit. Federra opens Element Call in the default Windows browser. Confirm only if you trust Element Call 0.30.2 with your Matrix ID, device and room information, participant list and call encryption keys. After consent, Federra fetches the separate embedded release from GitHub and checks its SHA-256 before serving it on loopback. Screen sharing depends on browser support. See the [test results and remaining limitations](docs/calls-0.2.0.ru.md).

## What you can do

- **Pick up where you left off.** Each room keeps its own draft. On desktop, search chats, authors, messages and filenames in one place. Search runs locally unless you explicitly include your server for unencrypted rooms.
- **Organize a busy inbox.** Spot unread mentions and muted rooms in the desktop chat list. Filter direct messages, groups and unread rooms. Pin important messages, group rooms into folders and archive quiet conversations.
- **Bring related chats together.** Open Spaces to search a server’s directory, paste a Matrix link or review invitations. Create an open or invite-only Space and add chats or subspaces. Each chat keeps its own access rules. Listing an open Space on your home server is optional.
- **Work through a connection drop.** Read cached history and keep track of queued messages. Review failed sends and retry them when you reconnect.
- **Plan together.** Start a thread, run a poll, react with emoji or share a voice note, photo, file or location. Find shared attachments in the room gallery.
- **Choose what others see.** Mark a room read privately or share a receipt with its members. Choose how much message content appears in notifications.
- **Manage encrypted conversations.** Verify devices with emoji or QR codes, review sessions and recover room keys from an existing backup. Encryption depends on the room's settings.

## Screenshots

The macOS windows below use a fictional account and sample conversations. Open any screenshot to see it at full resolution.

| Dark mode & multi-select | Global search | Appearance settings |
| --- | --- | --- |
| [![A shared file and a reply selected for copying or deletion in a dark chat](docs/screenshots/selection.png)](docs/screenshots/selection.png) | [![Global search across chats and messages in the left sidebar](docs/screenshots/search.png)](docs/screenshots/search.png) | [![Separate Settings window with Appearance selected and controls for read receipts, fonts and chat colors](docs/screenshots/appearance.png)](docs/screenshots/appearance.png) |

On desktop, drag over text to copy part of a message. To copy several messages in conversation order, hover over a bubble, choose **… → Select**, mark the messages and click **Copy**.

## Security

To report a vulnerability privately, follow the [security policy](SECURITY.md).

Federra renders chats natively. On macOS and iOS, Federra handles media keys and LiveKit access in the app. Calls on Windows load Element Call in the default browser. That web client runs JavaScript and receives call data and encryption keys after confirmation. Federra uses the Matrix Rust SDK for Olm, Megolm, cross-signing and key backup. Existing rooms may be unencrypted. Check the room header before sending sensitive information.

- **Device trust.** The default policy shares keys with devices signed by their owner (`IdentityBasedStrategy`) and accepts cross-signed or legacy sender sessions (`CrossSignedOrLegacy`). Automatic historical room-key forwarding and history sharing on invite are disabled. Verify your own devices with emoji or QR, and verify contacts with SAS emoji directly from their Member Profile.
- **Room and message warnings.** Desktop and iOS check remembered identities for locally known joined members. Device inspection covers up to 64 other members. Missing data prevents a positive assessment. A message sent without encryption in a now-encrypted room gets its own label. Text edits must match the sender, original event and message protection.
- **Security exceptions.** Desktop **Settings → Security → Danger Zone** can allow unsigned devices or HTTP for explicitly configured loopback servers. Both exceptions default to off, apply across accounts and take effect for newly opened clients. Automatic discovery still requires HTTPS. The SDK uses `rustls` with `aws-lc-rs`. Matrix password login requests do not follow redirects. Full local erasure resets the exceptions.
- **Storage and session access.** New profiles use a random 256-bit secret for SDK storage. `Saved`, `Policy` and `BackupDraft` redact secrets in debug output. Federra encrypts private records including notification settings, backup setup and revocation state. If saving revocation fails, Federra tries to create an empty marker in that device’s directory to prevent offline reopening. Session credentials use the OS credential store. On iOS, existing device and index entries migrate in place to `AfterFirstUnlockThisDeviceOnly`.
- **App Lock.** Desktop supports system authentication, a six-digit PIN or an 8–128 character passphrase. Both input formats count toward an enabled erasure limit. A successful legacy PIN unlock upgrades its verifier to Argon2id (`m=64 MiB, t=3, p=1`). Keep a verified device and recovery key available before upgrading. Version 0.1.8 may fail to read migrated records. iOS uses device authentication and a privacy cover.
- **Recovery keys.** The Copy button requests a local-only pasteboard on Apple platforms and disables Windows clipboard history and roaming. iOS expires the item after 60 seconds. Keep the desktop app running for one minute so it can clear matching text. Other clipboard tools may retain copies.
- **External content.** Federra strips directional controls from display names, mentions, device names, filenames and notifications. It checks link schemes and warns about internationalized domains. Photos, stickers and Opus voice clips play inside Federra. Packaged macOS builds also play MP4 videos. iOS uses QuickLook. Opening a downloaded file in an external desktop app requires confirmation.
- **Release checks.** The shared Rust library uses `#![forbid(unsafe_code)]`. CI runs `cargo deny --locked --features desktop check` and `cargo deny --locked --workspace --all-features check`. The optional macOS `--distribution` workflow requires notarization and Gatekeeper acceptance of the app mounted from the final DMG. Check the release notes for the signing status of each download.

## Getting started

[Download Federra for Apple Silicon Macs or Windows x64](https://github.com/borzov/federra/releases/latest). The macOS app is signed with Developer ID and has not been notarized by Apple. The Windows installer is unsigned. Your system may warn you or block the app.

### Build from source

The desktop interface uses [GPUI Kit](https://github.com/longbridge/gpui-kit), the iOS interface uses SwiftUI, and both use the [Matrix Rust SDK](https://github.com/matrix-org/matrix-rust-sdk) for sync, storage and encryption. Federra supports English, Russian, German, French, Spanish, Brazilian Portuguese, Italian, Polish, Dutch, Japanese and Simplified Chinese. On desktop, select a language in General settings and restart the app. iOS follows the system’s app language setting. English is the fallback.

Translations live in [locales](locales). Keep the same keys and placeholders in each catalog. Cargo generates typed Rust functions at build time. For SwiftUI, [the resource map](ios/localization.json) links the same keys to native string identifiers. Run `ios/prepare.sh` after changing translations to regenerate the Xcode project and its resources. Apple packaging requires Python 3.

| Target | Requirements | Build |
| --- | --- | --- |
| macOS | Stable Rust and Xcode with Swift 6.2 or newer | `cargo run --locked --features desktop --bin federra` |
| Windows x64 | Stable Rust with MSVC, Windows SDK, CMake and NASM | `cargo run --locked --features desktop --bin federra` |
| iOS 17+ simulator | Apple Silicon Mac, Rust, Xcode and XcodeGen | Follow the [iOS instructions](#ios-simulator) |

```sh
git clone https://github.com/borzov/federra.git
cd federra
cargo run --locked --features desktop --bin federra
```

For desktop screen lock, use a packaged build. Both packaging scripts install the FederraAuth helper next to the executable. Running the main binary alone cannot unlock an already protected profile. See the [shared rules and storage notes](docs/shared-core.ru.md) in Russian.

For an intermediate macOS build to install, set `MACOS_SIGN_IDENTITY` to the existing Developer ID Application identity, set a new `BUILD_NUMBER` and run `bash scripts/package-macos.sh --signed-local`. This creates `target/release/Federra.app` and a DMG in `target/dist` without Apple notarization. Keep the same signing team and bundle identifier across updates so Keychain can recognize the app.

Reserve `--release` for ad hoc packaging tests and `--sandbox` for [isolated Sandbox tests](docs/app-sandbox.ru.md). The Sandbox build has its own profile and Keychain entries.

For a public macOS image, set `BUILD_NUMBER`, `MACOS_SIGN_IDENTITY` and `MACOS_NOTARY_PROFILE`, then run `bash scripts/package-macos.sh --distribution`.

All macOS release modes save the original executable in `target/symbols/federra-<UUID>` before stripping local symbols from the bundled copy and compressing the DMG with LZFSE. Archive the matching executable privately before cleaning `target` so you can resolve addresses in crash reports.

On Windows, install NSIS 3 and run `./scripts/package-windows.ps1` in PowerShell for an unsigned test installer. For a signed build, set `WINDOWS_CERT_THUMBPRINT` and `WINDOWS_TIMESTAMP_URL` and pass `-Sign` with SignTool on PATH.

### iOS simulator

```sh
rustup target add aarch64-apple-ios-sim
ios/prepare.sh
open ios/Federra.xcodeproj
```

Use Xcode 26 or later for LiveKit Swift 2.21.0. The preparation script copies the same package pins used on macOS. Select the Federra scheme and an iOS simulator in Xcode. Run the app with ⌘R or run the iOS tests with ⌘U. Device builds need signing. Background push delivery requires [additional configuration](docs/guide.ru.md#фоновые-уведомления-ios).

### First sign-in

1. Enter your full Matrix ID, such as `@alex:example.org`. Leave the server field blank for discovery or enter the HTTPS address of your homeserver.
2. Check the server address before entering your password. For Matrix SSO, choose browser sign-in. On desktop, select **Sign in with OIDC** if your server supports Matrix OAuth with dynamic client registration.
3. Keep a verified device and your recovery key available. For encrypted rooms, verify your new device and restore the key backup if prompted. Messages whose keys are unavailable may remain unreadable.

### Desktop shortcuts

| Action | macOS | Windows |
| --- | --- | --- |
| Quick chat search | ⌘ K | Ctrl K |
| Search the current room | ⌘ F | Ctrl F |
| Global search across all chats | ⌘ ⇧ F | Ctrl Shift F |
| Insert link | ⌘ ⇧ K | Ctrl Shift K |
| New chat | ⌘ N | Ctrl N |
| Previous / next chat | ⌥ ↑ / ⌥ ↓ | Alt ↑ / Alt ↓ |
| Settings | ⌘ , | Ctrl , |
| Lock Federra | ⌘ L | Ctrl L |
| Keyboard shortcuts | ⌘ / | Ctrl / |
| Send / insert a line break | Enter / Shift Enter | Enter / Shift Enter |
| Close a menu or cancel selection | Esc | Esc |

## Development

See the [contribution guide](CONTRIBUTING.md), [changelog](CHANGELOG.md) and [release process](docs/releases.md).

```sh
cargo fmt --all -- --check
cargo test --locked --lib
cargo test --locked --features desktop-tests --all-targets
cargo clippy --locked -p federra-bindgen --all-targets -- -D warnings
cargo clippy --locked --features desktop-tests --all-targets -- -D warnings
```

On macOS, also run `cargo clippy --locked -p federra-macos-menu --all-targets -- -D warnings`, `bash scripts/test-package-macos.sh` and `python3 -B -m unittest discover -s tests`. The App Store tests substitute a local CLI and never modify the listing.

With Docker running, run `bash scripts/test-synapse.sh` for encrypted messaging, reconnection, device verification and history recovery. Then run `bash scripts/test-federation.sh` for communication between two isolated homeservers. The second test reuses the Synapse image downloaded by the first.

Run `bash scripts/test-matrixrtc.sh` to check transport discovery, group permissions, the widget bridge and hangup on an isolated Synapse. This test uses a placeholder media service and needs no camera or microphone.

On macOS, run `bash scripts/test-matrixrtc-media.sh --native-desktop` for two temporary Federra profiles and `bash scripts/test-matrixrtc-native.sh --sticky` for synthetic media. Both tests require Docker and a graphical session. Run them one at a time.

Refresh the four screenshots on macOS after changing the interface and before tagging a release. Run these commands from the repository root in a graphical session. Federra uses bundled sample data and skips account restoration. It captures a chat, message selection in dark mode, global search and the Appearance section of Settings. When macOS presents the frame, the capture includes the native window and shadow. If the window is hidden or capture fails, Federra saves the rendered content directly. macOS may request Screen Recording permission.

```sh
for lang in ru en; do
    ELEMENT_LANGUAGE="$lang" cargo run --locked --features desktop-tests --bin federra -- --screenshots
    sips -m "/System/Library/ColorSync/Profiles/sRGB Profile.icc" docs/screenshots/{chat,selection,search,appearance}.png
    cp docs/screenshots/{chat,selection,search,appearance}.png "media/screenshots/macos/$lang/"
done
swift scripts/compose-appstore-screenshots.swift
```

The loop keeps English captures in the README and uses each locale’s captures for its own store listing. Review each image at full resolution before committing.

For implementation details, see the [migration notes](MIGRATION.md) and [roadmap](ROADMAP.md). The [interactive prototype](prototype/README.md) includes planned features.

## Credits

Federra is an independent Matrix client. [Element Web](https://github.com/element-hq/element-web) and [Element X iOS](https://github.com/element-hq/element-x-ios) informed its feature set. Icons are from [Lucide](prototype/LUCIDE-LICENSE). Sample landscapes come from [Unsplash](https://unsplash.com/) and portraits from [Random User](https://randomuser.me/).

## License

Federra is free to use, modify and share under the [MIT License](LICENSE). Third-party libraries and assets retain their own licenses.
