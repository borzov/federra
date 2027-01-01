# Changelog

All notable changes to Federra are documented here using [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

## [0.2.2] - 2027-01-01

### Added

- On desktop and iPhone, open a Matrix Space directly after creation, add chats and subspaces, invite people and manage roles. Leaving a Space keeps your chats.
- Find Spaces in a selected server’s directory and preview Matrix links before joining. Owners can list an open Space on their home server separately.

### Changed

- Browse Spaces in a dedicated section on desktop and iPhone. Choose who can join while creating a Space, start its first chat and return to the updated list. New chats default to Space members where supported.
- Search for Spaces by name, Matrix address or link in one field. Review invitations, withdraw requests to join and manage linked chats, visibility and member roles from the Space.

### Fixed

- Register the Federra application ID consistently for the Windows process, Start menu shortcut and notifications.
- Use the registered Federra identifier for direct macOS downloads and open notification settings for the running app. macOS may ask for permissions again after the change.
- Allow a local macOS notification icon check without opening a chat, signing in or sending a message.
- Keep the macOS window controls and chat list in place when opening media, previews, attachments or discussions and during downloads.
- Show version 0.2.2 in the application and installer for this release branch.
- Pause automatic read receipts while a full-screen call covers the conversation on iPhone.
- Keep chat names, previews and folder assignments current when a sync arrives during a chat list refresh.
- Reuse the local message index when refining a completed search on iPhone.
- Close the desktop creation form after a group is created, even if the chat list fails to refresh.
- Speed up scrolling and keyboard navigation through combined local and server search results on desktop.
- Hide quick reply, mark as read and mute actions on new desktop notifications while Federra is locked.
- Remove a background account’s desktop notifications when signing out of that account.
- Keep the outgoing bubble moving through fast delivery confirmations without flashing the older-history indicator.
- Keep the macOS chat list visible beside room profiles and support reversible trackpad navigation in profiles and compact chats.
- Return from the gallery to the originating chat or profile, send locations from the composer, and move cache clearing below the gallery.
- Fit photos before zooming and keep zoom, save, full screen and close controls accessible in narrow macOS windows.
- Preserve the visible timeline when resizing between split and compact macOS windows.
- Restore a recent same-account conversation immediately and wait 100 ms before showing loading placeholders on a cache miss.
- Align message selectors in one column and show how many of the selected messages are yours to delete.
- Keep poll actions visible and scroll to each added answer up to the 20-option limit.
- Display the current room notification mode on its own row and allow profile action labels to wrap.
- Preserve a pending reply when swiping back from a compact chat and leave modal controls in charge of their own gestures.

## [0.2.1] - 2026-12-31

### Added

- See membership changes and call invitations in chat history on Mac and iPhone. Each invitation appears once, even after restoring encrypted history.
- Check the small macOS app icons against the current Federra artwork during packaging tests.
- On macOS, make and answer direct calls or join group calls in a native window on compatible Matrix 2.0 servers. Return from another chat without losing your draft. Press ⌘⇧M to toggle the microphone or ⌘⇧V to toggle the camera. See the other person and your own preview, answer video calls with audio only, and switch devices during a call. Share a single window with or without your camera. System audio stays private. Move your preview with a click, pin a participant, expand a shared window and stop sharing directly from chat.
- On iPhone, make encrypted native voice, video and group calls on compatible Matrix 2.0 servers. Answer with or without the camera, move the preview, pin participants, expand a shared screen and return from chat. Share only Federra without app audio.
- Preview MatrixRTC voice and video calls in encrypted direct chats and groups through Element Call in a compatible browser on Windows.
- Open the chat, mute or unmute the microphone, and request focus for the existing browser tab from the Windows call bar.
- Register a separate optional iOS VoIP channel and match CallKit answers to encrypted invitations from the active account.
- On iOS, keep push notifications enabled for saved accounts and confirm before switching from a notification. Reply, mark a message read privately or mute a chat from a system banner. Message previews stay in the unlocked app.
- Verify contacts on iOS by comparing seven emoji and transfer encrypted room keys with a passphrase through Files.
- Customize the iOS theme, chat background, message size and read receipt display. Manage notification keywords and check the size of cached chat media before clearing it.
- Mark visible chats read privately on iOS after half a second at the end of the conversation. Sharing typing status and public read receipts is opt-in for each account on the device.
- Find existing chats and contacts on iOS, select several people for a private encrypted group, and confirm before joining a room by address.
- Tap an iOS chat title to browse shared media, copy Matrix links, manage members and notifications, and review room addresses, access, history visibility and encryption.
- Search cached messages and files across iOS chats by text, sender and day. Server search is opt-in and limited to unencrypted rooms.
- Select messages on iOS to forward them in conversation order or delete your own after confirmation. Inspect cached edits and event JSON, and export local chat history as TXT, HTML or JSON.
- Review and reorder up to ten attachments on iOS, caption each file, paste images, and choose whether to forward a caption.
- Record voice messages beside the iOS composer and listen or seek before sending.
- Format text and insert emoji in iOS chats and threads, swipe to reply, toggle individual reactions, and create polls from the attachment menu.
- On iOS, browse messages grouped by author and day, jump to unread messages, see who shared a read receipt, and open older pins from the conversation header.
- Switch between Chats and Settings on iOS, filter chats by folder, see room and contact photos, and swipe to mark a chat unread or read privately, change favourites, archive or mute.
- Click individual reaction pills directly to toggle your reaction, use the `+` trigger inside the quick-reaction bar, insert emojis directly from a composer emoji picker, and double-click a message row to start a quick reply.
- Configure privacy-by-default toggles in General settings for sending typing indicators and publishing public read receipts on auto-read, and mark chats as unread (`m.marked_unread`) from the sidebar right-click or chat header menus.
- Copy canonical `matrix.to` share links for rooms, member profiles, and your own account, with instant visual confirmation feedback across Matrix IDs, recovery keys, messages, and room IDs.
- Open native macOS menus (`NativeMenu`) uniformly across chat headers, sidebar chat right-clicks, global search scope, Security, Room Settings, notification sounds, and wallpaper color pickers.
- Record voice messages inline in the composer bar without hiding the conversation, scrub voice playback by clicking or dragging across the waveform, and see descriptive captions below SAS verification emojis on desktop.
- View a strictly single-line pinned message bar that loads cached and remote pinned previews without showing `0 of N`, jumps directly to remote pinned messages, and shows unread counts on the jump-to-bottom button.
- Verify contacts interactively with SAS emojis directly from their Member Profile, and manage synced custom notification keyword rules (`m.rule.keyword`) in Notifications settings.
- Select contiguous message ranges with `Shift+Click` and bulk-delete selected own messages with inline confirmation, inspect message edit history and raw event JSON source, export chat history as TXT, HTML, or JSON, and manually export or import passphrase-protected E2EE room key files in Key Backup settings.

### Changed

- On desktop, watch outgoing text move from the composer into a message bubble. The microphone gives way to a blue send button as you type. Chat selection and settings transitions are smoother, and reselecting the open chat keeps its history visible.
- On iOS, edit your display name directly in your profile, review room roles separately from Matrix permissions, and expand messages in history. The attachment sheet now shows the system photo library and preserves selection order for review.
- Show times for today's chats, weekdays for recent conversations and dates for older chats. Align day labels in shared media with the gallery grid.

- On iOS, open a compact message action panel with a long press, find participants in a full-screen mention picker and format a draft without losing the selection.
- See group authors, quotes and delivery times in the conversation, open a room or contact profile from its header, and browse media by day. The attachment sheet shows recent room media separately from the system photo picker.
- Start on iOS with the Federra raven and choose sign-in or registration. Review the Matrix server before entering credentials.
- Open chat actions from one menu, jump from a reply to its source and browse room details, members by role, pins and access rules. Shared media uses a two-column grid grouped by day.
- Review the active profile, appearance, storage, devices and call permissions on iOS.
- After consent, Federra downloads Element Call 0.30.2 from GitHub and verifies it before use. On macOS and Windows, Federra rechecks the cached copy after restarting to avoid another download.
- Reuse message indexes while scrolling on iOS and keep the current selection when new messages arrive.
- Replace the mobile bottom tab bar in the desktop sidebar with a compact macOS profile footer, surface custom chat folders directly in the sidebar tab strip, and enforce a `420×480` minimum main window size.
- Redesign file attachment bubbles with compact Telegram-style spacing, human-readable file sizes, and guaranteed visible file extensions even when long filenames truncate.
- Improve macOS dark mode and outgoing bubble contrast across polls (with inline End Poll confirmation), location cards, thread reply pills, undecrypted notices, and elevated popovers, menus, modals, bubbles, and avatars.
- Separate Quick Search (`⌘K`) from Insert Link (`⌘⇧K`), expand the macOS menu bar (`⌘L`, `⌘W`, `⌥↑`/`⌥↓`, `⌘/`), add Cyrillic shortcut fallbacks, match Global Search (`⌘⇧F`) typography to the chat list, and unify Escape/Enter focus behavior across dialogs and overlays.
- Present Sign Out and Danger Zone confirmations as centered sheets over Settings, enforce destructive styling with Cancel across confirmation dialogs, keep Lock Screen edits when system authentication is cancelled, and preserve Login form state on inline errors.
- Refine the Chat Info inspector alignment and quick actions, Thread panel header and composer, Mention Picker avatars without debounce flicker, Photo Lightbox macOS chrome and Quick Look (`Space`) dismiss, voice playback stability, Forward and Poll sheets, Global Search filter indicators, Settings appearance live-sync, and smooth mid-flight hover transitions.

### Fixed

- Offer the other homeserver’s verified call service with consent when a federated direct call fails to get a local grant.
- Show later group senders alongside confirmed readers without inferring a public read receipt.
- Open a direct conversation from a member profile in one click on desktop and close the profile when the chat is ready.
- Clear unread call invitations and hangups at the visible end of a chat on Mac and iPhone without advancing past new messages.
- Audit macOS notification icons and refresh stale registrations of archived copies without deleting apps.
- On iPhone, find history recovery, backups and key file transfer together under Settings → Encryption.
- Center the iPhone startup indicator and respect Reduce Motion while opening chats.
- Match LiveKit room aliases across call service versions and distinguish authorization, connection and media key failures on Mac and iPhone.
- Keep the saved Matrix device locked during reauthentication and distinguish temporary failures from revoked sessions on iPhone.
- Show names in chat previews for Matrix mentions, with a space before the next word.
- Keep the last message visible above the iPhone keyboard in chats and threads as the editor grows, without jumping to the end while reading earlier messages.
- On Mac and iPhone, identify the host when a call server certificate fails validation and distinguish expired certificates from network failures and incompatible call settings.
- Restore history from Settings on iPhone after choosing Later. On iPhone and desktop, distinguish the Matrix recovery key from the password for a key file and confirm the password before exporting.
- Avoid re-entering SwiftUI layout when switching between the iOS keyboard, emoji, formatting and mentions. Keep the key-source information button within the timestamp height.

- Keep long iOS chat titles clear of toolbar controls and fetch earlier messages as the conversation scrolls or when the first page is too short.
- Show available Matrix profile photos and names in the iOS account picker and conversations. Request media previews automatically and show contact activity only when available.
- Recheck the active chat and app lock before opening a notification on iOS. A duplicate response no longer dismisses a newer preview.
- Stop sharing the Federra window when the iOS call view closes and ignore late CallKit callbacks after cancellation or an account switch.
- Save a numbered copy of desktop attachments when the destination exists. Report download and save failures separately and retry after token renewal.
- Preserve newer edits during a send and surface failed draft writes and deletions with an option to retry before switching profiles.
- Keep iOS account activation off the main actor and clear thread loading warnings after a successful refresh.

- Show saved accounts on the iOS sign-in screen and release the previous session when switching accounts after opening a chat.
- Pressing `Enter` in the `@mention` autocomplete inserts the selected mention without sending the message.
- Multiline pinned messages stay compact on a single line in the pinned bar without overlapping the timeline or getting stuck expanded.
- Cancelling account deletion on desktop returns to the Account section of the Settings window.
- Retry profile cleanup on startup if Windows kept database files open when you removed the device.

## [0.1.9] - 2026-12-24

### Added

- See who is typing in the desktop chat header and spot unread mentions and muted chats in the chat list. Find messages by date or author and choose where to search.
- Use Federra in German, French, Spanish, Brazilian Portuguese, Italian, Polish, Dutch, Japanese or Simplified Chinese. If no preferred language is supported, Federra now uses English.
- Block users across chats and manage the synced list in account settings. Report a user, message or room after checking what the server administrators will receive.
- Request permanent Matrix account deletion from account settings on desktop and iOS. Servers that require password confirmation are supported.

### Changed

- Refine desktop menus, keyboard navigation and room settings. On macOS, respect increased contrast and reduced transparency.
- Reduce the macOS download size and the disk space used by the installed app.

### Security

- Show changed contact keys and affected Matrix IDs on desktop and iOS. Check remembered keys beyond the 64-member device inspection limit.
- Preserve message protection in history, replies and previews. Only apply text edits with matching sender, original event and protection level.
- Explain encrypted send failures and offer device verification or key recovery. Retrying uses the existing queue entry.
- Restrict optional HTTP to explicit loopback servers. Clear security exceptions during full local erasure and retain a fallback revocation marker if encrypted storage fails.
- Upgrade desktop PIN verification to Argon2id after successful unlock. Accept passphrases of 8–128 characters. Both valid input formats count toward an enabled erasure limit.
- Migrate iOS session credentials in place, restrict recovery key copying and filter misleading display names and unsafe links.
- Check desktop dependency policy in CI and stop public macOS packaging if Gatekeeper rejects the app on the final disk image.

**Before upgrading from 0.1.8**, keep a verified device and your recovery key available. Older builds may be unable to read the upgraded lock verifier or encrypted backup setup records.

## [0.1.8] - 2026-12-23

### Added

- Format desktop messages with keyboard shortcuts or an optional selection toolbar. Drafts and edits preserve rich text, including lists, links and spoilers.
- Choose from four group read receipt layouts and hover to see who read a message. Direct chats use checkmarks.
- Choose subtle, expressive or disabled desktop animations. On macOS, Reduce Motion takes precedence.
- Desktop Security settings with a six-digit PIN, separate background and idle timers, and optional all-account local erasure after three or five failed attempts. Erasure is off by default.
- Room settings for aliases, directory visibility, encryption, access rules, history and notifications. macOS can play a custom WAV per room.
- Five desktop chat wallpaper patterns, independent background and pattern colors and a solid option. Outgoing bubbles use a light mint surface in the light theme.
- Optional desktop screen lock with system authentication, manual locking, sleep and inactivity protection. Locked sessions hide notification text and reject quick actions.

### Changed

- Desktop settings and room settings share a sidebar layout. On macOS, the chat header incorporates the window controls.
- Create polls from the attachment menu. The voice recording button switches to Send when you type.
- Desktop and iOS use the same Rust rules for chat filters, title matching, draft completion and notification routing. Title matching trims the query and recognizes canonically equivalent Unicode.
- Federra protects notification preferences, push registration records and thread references with a per-profile key on first access. Earlier clients may be unable to read migrated records.
- Desktop playback uses a private directory. Startup retries cleanup of interrupted playback and retired profiles.

## [0.1.7] - 2026-12-22

### Added

- Optional Face ID, Touch ID or device passcode protection on iOS. The app switcher hides conversations and open sheets. Notification and link navigation waits for unlock.
- VoiceOver actions for replies and reactions. At accessibility text sizes the composer places attachment controls above the text field.
- On iOS, swipe right on a chat to change its favorite status or left to archive it. Tap the revealed action to confirm.

### Changed

- iOS notification preferences link to system settings when permission is denied and check permission again on return.
- The iOS chat list shows a star for favorites. At accessibility text sizes, chat names can wrap, timestamps and unread counts move below the preview, and filters use a menu.

## [0.1.6] - 2026-12-22

### Added

- Desktop sign-in through Matrix OAuth on servers that support dynamic client registration.
- Current device details show verification and server backup status. Federra offers to resume interrupted backup setup after restart.
- Search chats, authors, messages and filenames from one desktop search field. Server search is optional and available for unencrypted rooms.
- Edit a group’s name, picture and description together when your permissions allow it. Right-click a chat for common actions.
- Adjust interface and message fonts separately in the new settings window and preview both sides of a conversation.
- See unread counts in the macOS Dock and hover over double checkmarks to see who has publicly marked a message as read.
- Paste images into the desktop composer and open links, email addresses and Matrix profiles from messages. Copy a sender’s Matrix ID from message details.

### Changed

- Scrolling up loads older messages automatically. Choosing a search result opens the conversation and clears the sidebar query.
- Desktop remembers window size between launches. Chat rows, message bubbles, settings and the session restoration screen have updated layouts.
- Long drafts expand as you type or paste. Mention suggestions appear next to the cursor.
- Federra has a new app icon.

### Fixed

- Preserve paragraph spacing and display numbered and bulleted lists with the marker beside the text.
- Reduce avatar flicker, refresh unread counts after reading and hide the history button at the start of a conversation.
- Desktop notification settings report when system permissions prevent delivery.
- A denied moderation action dismisses the outdated confirmation and refreshes the room. Joining a restricted room now explains when the server refused access.

## [0.1.5] - 2026-12-22

### Added

- Desktop receives notifications from saved accounts with notifications enabled. Click an alert to switch to its account and open the chat.
- Reply, mark a message as read privately or mute the chat directly from a desktop notification.

### Changed

- Closing the window hides Federra on macOS or minimizes it on Windows while notifications are enabled. Choose Quit Federra in Settings to exit.
- Desktop opens Matrix links to downloaded messages in context. Windows forwards protocol links to the running window.

## [0.1.4] - 2026-12-20

### Added

- Search downloaded messages and filenames across the active desktop account, then open a match in context.
- Filter by sender, local date and attachment type. Browse or search a folder, the archive or a Space, including joined rooms in nested Spaces.
- Desktop keeps a temporary search index in memory while global search is open. It writes no separate plaintext index to disk.

### Changed

- Cmd+Shift+F on macOS and Ctrl+Shift+F on Windows open global search. Cmd+K or Ctrl+K still finds chats by name.

## [0.1.3] - 2026-12-20

### Added

- Select or drop up to ten files on desktop and add an individual caption to each attachment.
- Review a voice recording before sending it and retry if the queue rejects it.
- Play MP4 videos in a dedicated Federra window on macOS.

### Changed

- Desktop shows existing reactions and counts first in the expanded picker.
- Desktop forwarding previews attachment captions and lets you remove them before sending.

## [0.1.2] - 2026-12-20

### Changed

- Scrolling through large desktop chat lists and search results now reuses the filtered list between frames.
- Federra reads local room details in small batches when opening large accounts.
- Desktop chats open independently of the room list. You can switch rooms while history loads, and fetching older messages keeps the layout of previously measured rows.
- Text messages and thread replies appear in the outbox as soon as the device queues them.
- Desktop keeps separate limits for attachment previews and avatars to reduce memory use during long scrolls.

### Fixed

- Multiline chat names, topics and message previews stay on one line each in the desktop chat list, keeping unread counts aligned.
- A message received through sync before its send acknowledgement no longer appears twice in the conversation.
- Repeated network failures no longer reload the same offline view. Sleep time counts toward the next retry.
- Switching accounts stops the previous device’s sync worker before disabling its outgoing queue.

## [0.1.1] - 2026-12-20

### Added

- View room and member details beside the conversation in wide desktop windows. Copy full Matrix IDs from settings, profiles and room details.
- Desktop drafts remember the cursor and text selection separately for each chat during a session.
- Add or remove a 👍, ❤️, 🔥 or 😂 reaction directly from the desktop message menu.
- Jump to the first unread message from the desktop chat header. Press Escape to return to your reading position, or use the floating down arrow to follow new messages.
- Hover over a desktop message to reply in one click without losing your draft.
- Choose a narrow, automatic or wide chat list in desktop Appearance settings.

### Changed

- Reply now appears first in the desktop message menu.
- Desktop chat lists highlight drafts, show the first non-empty line and identify replies without text.
- Empty chat filters now explain what belongs in the list once connected.

### Fixed

- Desktop reactions sit at the lower left of the message, alongside the timestamp and delivery status.
- The full message menu opens above the composer without scrolling or clipping the last action.
- The last message keeps space above the composer, and switching chats no longer flashes a blue bar or shifts the headers.
- Continue typing after closing search, editing a message, cancelling a reply or leaving message selection.
- Inserting a mention now leaves the cursor after the name and supports undo and redo.
- The message menu and delete confirmation close if the message disappears during sync.
- On desktop, each chat filter now keeps its scroll position when you switch filters or clear a search.

## [0.1.0] - 2026-12-20

### Added

- First public release of Federra, a native Matrix messenger with a shared Rust core, desktop and iOS interfaces, and a macOS build for Apple Silicon.
- Encrypted conversations, device verification, key recovery, local history and offline sending with retries.
- Replies, threads, reactions, polls, voice messages, file sharing and a room gallery.
- Folders, Spaces, multiple accounts, keyboard shortcuts, and English and Russian interfaces.

[Unreleased]: https://github.com/borzov/federra/compare/v0.2.2...HEAD
[0.2.2]: https://github.com/borzov/federra/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/borzov/federra/compare/v0.1.9...v0.2.1
[0.1.9]: https://github.com/borzov/federra/compare/v0.1.8...v0.1.9
[0.1.8]: https://github.com/borzov/federra/compare/v0.1.7...v0.1.8
[0.1.7]: https://github.com/borzov/federra/compare/v0.1.6...v0.1.7
[0.1.6]: https://github.com/borzov/federra/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/borzov/federra/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/borzov/federra/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/borzov/federra/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/borzov/federra/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/borzov/federra/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/borzov/federra/releases/tag/v0.1.0
