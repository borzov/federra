<div align="center">
  <img src="ios/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon.png" alt="" width="88" height="88">
  <h1>Federra</h1>
  <p><strong>Your conversations. Your server. Your freedom.</strong></p>
  <p>A fast, easy-to-use native Matrix messenger for macOS, Windows and iOS.</p>
  <p><a href="#getting-started">Get started</a> · <a href="#screenshots">Screenshots</a> · <a href="docs/guide.ru.md">Руководство на русском</a> · <a href="ROADMAP.md">Roadmap</a></p>
</div>

![Federra on macOS with a group trip, a shared trail map, a quoted reply and reactions](docs/screenshots/chat.png)

We’re building Federra to make everyday conversations feel fast and simple. Development is still at an early stage, and we’re actively working on new features and improvements. You can already chat in encrypted rooms, send voice messages, run polls and find shared files without leaving the conversation.

Federra works with your existing [Matrix](https://matrix.org/) account. Sign in to a server you run, join your community's server or use a public homeserver. Keep your rooms and contacts when you switch clients.

Live calls are still in development.

## What you can do

- **Pick up where you left off.** Each room keeps its own draft. On desktop, search chats, authors, messages and filenames in one place. Search runs locally unless you explicitly include your server for unencrypted rooms.
- **Organize a busy inbox.** Filter direct messages, groups and unread rooms. Pin important messages, group rooms into folders, browse Spaces and archive quiet conversations.
- **Work through a connection drop.** Read cached history and keep track of queued messages. Review failed sends and retry them when you reconnect.
- **Plan together.** Start a thread, run a poll, react with emoji or share a voice note, photo, file or location. Find shared attachments in the room gallery.
- **Choose what others see.** Mark a room read privately or share a receipt with its members. Choose how much message content appears in notifications.
- **Manage encrypted conversations.** Verify devices with emoji or QR codes, review sessions and recover room keys from an existing backup. Encryption depends on the room's settings.

## Security

Federra is a native Matrix client without Electron, Chromium, a JavaScript runtime, or embedded third-party widgets. Its defaults prioritize end-to-end encryption integrity and local data protection:

- **End-to-end encryption & strict device trust (MSC4153).** Powered by `matrix-sdk` (`vodozemac`, Olm/Megolm) with cross-signing, interactive SAS/QR verification, and Secret Storage key backups. Automatic historical room-key forwarding (`automatic-room-key-forwarding`) is disabled at build time. By default, Federra shares room keys only with devices cross-signed by their owner (`IdentityBasedStrategy`), requires cross-signed or legacy sender sessions (`CrossSignedOrLegacy`), and disables automatic history sharing on invite. Room trust shields (computed in the shared Rust core and shown in the desktop header) highlight verified rooms, identity changes, unsigned devices, and report `Incomplete` when the participant or device list is empty, data is unavailable, or more than 64 other participants need inspection. Confirmed warnings take priority over incomplete results.
- **Explicit Danger Zone.** Relaxing strict defaults (allowing unverified E2EE devices or plain `http://` for local development) is off by default, fails closed on missing or corrupted config, and requires confirming a risk warning in **Settings → Security → Danger Zone** on desktop (shared Rust API exported for iOS). Exceptions apply to all profiles on the device. Each Matrix client keeps its original policy until a new session starts. Desktop settings indicate when a restart is needed. The room shield reflects the policy of the active client.
- **Transport & post-quantum readiness.** HTTPS (`https_only(true)`) and disabled login redirects are enforced by default over `rustls` with `aws-lc-rs` (which supports hybrid post-quantum TLS `X25519MLKEM768` when negotiated with the homeserver). Federra does not implement custom cryptography; future post-quantum E2EE (MLS / PQ-Olm) will follow standardized Matrix SDK releases while maintaining compatibility with Element and federated servers.
- **Local storage, Keychain & App Lock.** Local SQLite databases are encrypted at rest; new profiles use 256-bit OS CSPRNG keys wrapped in `Zeroizing<String>` (existing pre-0.1.9 profiles remain compatible), and sensitive custom store records (`backup-setup`, `revoked` state, private preferences) are encrypted via `Records`. Credentials are stored in the OS keychain (`AccessibleAfterFirstUnlockThisDeviceOnly` on iOS, local login keychain on macOS), and `Saved`, `Policy`, and `BackupDraft` redact sensitive fields in `Debug` output. Desktop App Lock supports system auth, 6-digit PINs, or 8–128 character passphrases hashed with Argon2id (`m=64 MiB, t=3, p=1`, transparently upgrading legacy PBKDF2 PINs) plus optional auto-erasure; iOS uses Face ID / Touch ID / device passcode with a dedicated `UIWindow` privacy cover when inactive or locked. Copying a recovery key uses concealed/local-only pasteboard flags and auto-clears after 60 seconds.
- **Phishing & untrusted media defenses.** Unicode BiDi override/isolate controls are stripped from room titles, sender names, filenames, and notifications. Links are sanitized and checked for IDN/Punycode homographs with a warning showing the real punycode host before opening. Photos, stickers, Opus voice clips, and (in packaged macOS `.app` builds) MP4 videos play inside Federra, while iOS uses native `QuickLook`; handing other file types to an external desktop app requires confirmation after magic-byte validation.
- **Platform & supply-chain hardening.** The shared Rust library uses `#![forbid(unsafe_code)]`. Signed macOS `--distribution` builds use Hardened Runtime (`--options runtime`), minimal entitlements (`audio-input` only), notarization, and Gatekeeper verification (`spctl --assess`). Dependency advisories and licenses are checked via `deny.toml` (`cargo deny check`).

## Screenshots

These are native macOS windows rendered with a fictional account and local sample data. Select an image to see it at full resolution.

| Select messages in dark mode | Adjust appearance and text size |
| --- | --- |
| [![Two messages selected for copying in a dark conversation](docs/screenshots/selection.png)](docs/screenshots/selection.png) | [![Appearance controls in a left-hand panel](docs/screenshots/appearance.png)](docs/screenshots/appearance.png) |

On desktop, drag over part of a message to copy the text. To copy several messages, hover over a bubble, open **… → Select** and mark the messages you want. Federra copies them in conversation order.

## Getting started

[Download Federra for Apple Silicon Macs](https://github.com/borzov/federra/releases/latest). The app is ad hoc signed and has not been notarized by Apple. macOS may block it from opening.

### Build from source

The desktop interface uses [GPUI Kit](https://github.com/longbridge/gpui-kit), the iOS interface uses SwiftUI, and both use the [Matrix Rust SDK](https://github.com/matrix-org/matrix-rust-sdk) for sync, storage and encryption. English and Russian are available.

| Target | Requirements | Build |
| --- | --- | --- |
| macOS | Stable Rust and Xcode | `cargo run --locked --features desktop --bin federra` |
| Windows x64 | Stable Rust with MSVC, Windows SDK, CMake and NASM | `cargo run --locked --features desktop --bin federra` |
| iOS 17+ simulator | Apple Silicon Mac, Rust, Xcode and XcodeGen | Follow the [iOS instructions](#ios-simulator) |

```sh
git clone https://github.com/borzov/federra.git
cd federra
cargo run --locked --features desktop --bin federra
```

For desktop screen lock, use a packaged build. Both packaging scripts install the FederraAuth helper next to the executable. Running the main binary alone cannot unlock an already protected profile. See the [shared rules and storage notes](docs/shared-core.ru.md) in Russian.

For a local macOS app and disk image, run `bash scripts/package-macos.sh --release`. This creates an ad hoc signed build in `target/dist` without Apple notarization. To sign the app locally with Developer ID, set `MACOS_SIGN_IDENTITY` and run `bash scripts/package-macos.sh --signed-local`. This skips notarization. Keep the same signing team and bundle identifier across updates so Keychain can recognize the app.

On Windows, install NSIS 3 and run `./scripts/package-windows.ps1` in PowerShell to build a per-user installer.

### iOS simulator

```sh
rustup target add aarch64-apple-ios-sim
ios/prepare.sh
open ios/Federra.xcodeproj
```

Select the Federra scheme and an iOS simulator in Xcode. Run the app with ⌘R or run the iOS tests with ⌘U. Device builds need signing. Background push delivery requires [additional configuration](docs/guide.ru.md#фоновые-уведомления-ios).

### First sign-in

1. Enter your full Matrix ID, such as `@alex:example.org`. Leave the server field blank for discovery or enter the HTTPS address of your homeserver.
2. Check the server address before entering your password. For Matrix SSO, choose browser sign-in. On desktop, select **Sign in with OIDC** if your server supports Matrix OAuth with dynamic client registration.
3. Keep a verified device and your recovery key available. For encrypted rooms, verify your new device and restore the key backup if prompted. Messages whose keys are unavailable may remain unreadable.

### Desktop shortcuts

| Action | macOS | Windows |
| --- | --- | --- |
| Find a chat | ⌘ K | Ctrl K |
| Search the current room | ⌘ F | Ctrl F |
| New chat | ⌘ N | Ctrl N |
| Settings | ⌘ , | Ctrl , |
| Send / insert a line break | Enter / Shift Enter | Enter / Shift Enter |
| Close a menu or cancel selection | Esc | Esc |

## Development

See the [changelog](CHANGELOG.md) and [release process](docs/releases.md).

```sh
cargo test --locked --features desktop-tests --all-targets
cargo clippy --locked --features desktop-tests,bindings --all-targets -- -D warnings
```

Run `bash scripts/test-synapse.sh` with Docker for an isolated Matrix integration test. It exercises encrypted messaging, reconnection, device verification and history recovery.

Refresh the three screenshots on macOS after changing the interface and before tagging a release. Run the following from the repository root in a graphical session. The capture opens a test window, writes PNGs to `docs/screenshots/` and quits. It skips account restoration and uses only the bundled fixtures. Review the images alongside the UI changes.

```sh
cargo run --locked --features desktop-tests --bin federra -- --screenshots
```

For implementation details, see the [migration notes](MIGRATION.md) and [roadmap](ROADMAP.md). The [interactive prototype](prototype/README.md) includes planned features.

## Credits

Federra is an independent Matrix client. [Element Web](https://github.com/element-hq/element-web) and [Element X iOS](https://github.com/element-hq/element-x-ios) informed its feature set. Icons are from [Lucide](prototype/LUCIDE-LICENSE). Sample landscapes come from [Unsplash](https://unsplash.com/) and portraits from [Random User](https://randomuser.me/).

## License

Federra is free to use, modify and share under the [MIT License](LICENSE). Third-party libraries and assets retain their own licenses.
