import XCTest
import UserNotifications
import Security
import LocalAuthentication
@testable import Federra

final class PrivacyTests: XCTestCase {
    func testSessionRecoveryOffersRetryOnlyForTemporaryErrors() {
        XCTAssertEqual(SessionIssue(.Storage), .retry)
        XCTAssertEqual(SessionIssue(.InUse), .retry)
        XCTAssertEqual(SessionIssue(.Revoked), .revoked)
        XCTAssertEqual(SessionIssue(.Reauthenticate), .signIn)
    }

    func testStorageChartHandlesEmptyCacheAndKeepsMediaSeparate() {
        let empty = CacheUsage(images: 0, video: 0, audio: 0, files: 0)
        XCTAssertTrue(empty.segments.isEmpty)
        let usage = CacheUsage(images: 7, video: 0, audio: 2, files: 3)
        XCTAssertEqual(usage.segments.map(\.bytes), [7, 2, 3])
        XCTAssertEqual(usage.total, 12)
        XCTAssertEqual(usage.segments.map(\.end), [7.0 / 12, 9.0 / 12, 1])
        XCTAssertEqual(usage.segments.map(\.start), [0, 7.0 / 12, 9.0 / 12])
    }

    func testPrivacyManifestShipsInAppBundle() throws {
        let url = try XCTUnwrap(Bundle.main.url(forResource: "PrivacyInfo", withExtension: "xcprivacy"))
        let plist = try PropertyListSerialization.propertyList(from: Data(contentsOf: url), format: nil)
        let manifest = try XCTUnwrap(plist as? [String: Any])
        XCTAssertEqual(manifest["NSPrivacyTracking"] as? Bool, false)
        let entries = try XCTUnwrap(manifest["NSPrivacyAccessedAPITypes"] as? [[String: Any]])
        for (category, reason) in [("UserDefaults", "CA92.1"), ("FileTimestamp", "C617.1"),
                                   ("FileTimestamp", "3B52.1"), ("DiskSpace", "E174.1")] {
            let item = entries.first { $0["NSPrivacyAccessedAPIType"] as? String == "NSPrivacyAccessedAPICategory" + category }
            XCTAssertTrue((item?["NSPrivacyAccessedAPITypeReasons"] as? [String])?.contains(reason) == true)
        }
    }

    func testOnlyApprovedLinksCanOpen() throws {
        XCTAssertFalse(canOpenMessageLink(try XCTUnwrap(URL(string: "file:///local"))))
        XCTAssertFalse(canOpenMessageLink(try XCTUnwrap(URL(string: "javascript:alert(1)"))))
        XCTAssertTrue(canOpenMessageLink(try XCTUnwrap(URL(string: "https://example.org"))))
    }

    func testSessionProtectionUpgradePreservesSecretAndIgnoresUnrelatedEntries() throws {
        let service = "test." + UUID().uuidString
        let query = [kSecClass: kSecClassGenericPassword, kSecAttrService: service] as [CFString: Any]
        defer { SecItemDelete(query as CFDictionary) }
        let accounts = ["active-device", "device-index-v1", UUID().uuidString, "unrelated"]
        for account in accounts {
            var item = query
            item[kSecAttrAccount] = account
            item[kSecAttrAccessible] = kSecAttrAccessibleAfterFirstUnlock
            item[kSecValueData] = Data(account.utf8)
            XCTAssertEqual(SecItemAdd(item as CFDictionary, nil), errSecSuccess)
        }
        try protectSessionItems(service: service)
        try protectSessionItems(service: service)
        for account in accounts {
            var item = query
            item[kSecAttrAccount] = account
            item[kSecReturnAttributes] = true
            item[kSecReturnData] = true
            var result: CFTypeRef?
            XCTAssertEqual(SecItemCopyMatching(item as CFDictionary, &result), errSecSuccess)
            let attributes = try XCTUnwrap(result as? [CFString: Any])
            XCTAssertEqual(attributes[kSecValueData] as? Data, Data(account.utf8))
            let expected = account == "unrelated" ? kSecAttrAccessibleAfterFirstUnlock : kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            XCTAssertEqual(attributes[kSecAttrAccessible] as? String, expected as String)
        }
    }

    @MainActor
    func testLockRequiresConfirmationAndPersistsAcrossLaunches() async {
        let suite = UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let lock = AppLock(defaults: defaults) { _, _ in true }
        XCTAssertFalse(lock.locked)
        await lock.authenticate(setting: true)?.value
        XCTAssertTrue(defaults.bool(forKey: AppLock.key))
        XCTAssertFalse(lock.locked)
        lock.background()
        XCTAssertTrue(lock.locked)
        XCTAssertNil(lock.authenticate(setting: false))

        let restarted = AppLock(defaults: defaults) { _, _ in true }
        XCTAssertTrue(restarted.locked)
        await restarted.authenticate()?.value
        XCTAssertFalse(restarted.locked)
        await restarted.authenticate(setting: false)?.value
        restarted.background()
        XCTAssertFalse(restarted.locked)
        XCTAssertFalse(defaults.bool(forKey: AppLock.key))
    }

    @MainActor
    func testCancelKeepsLockAndDoesNotPromptAgainOnActivation() async {
        let suite = UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        defaults.set(true, forKey: AppLock.key)
        var calls = 0
        let lock = AppLock(defaults: defaults) { _, _ in
            calls += 1
            throw LAError(.userCancel)
        }
        let attempt = lock.activate()
        XCTAssertNil(lock.authenticate())
        await attempt?.value
        XCTAssertNil(lock.activate())
        XCTAssertEqual(calls, 1)
        XCTAssertTrue(lock.locked)
        XCTAssertFalse(lock.checking)
        XCTAssertNotNil(lock.error)
    }

    @MainActor
    func testOldConfirmationCannotUnlockAfterBackgrounding() async {
        let suite = UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        defaults.set(true, forKey: AppLock.key)
        var lock: AppLock!
        lock = AppLock(defaults: defaults) { _, _ in
            lock.background()
            return true
        }
        await lock.authenticate()?.value
        XCTAssertTrue(lock.locked)
        XCTAssertFalse(lock.checking)
        lock = nil
    }

    @MainActor
    func testUnavailableDevicePasscodeCannotEnableLock() async {
        let suite = UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let lock = AppLock(defaults: defaults) { _, _ in throw LAError(.passcodeNotSet) }
        await lock.authenticate(setting: true)?.value
        XCTAssertNotNil(lock.error)
        XCTAssertFalse(defaults.bool(forKey: AppLock.key))
        lock.background()
        XCTAssertFalse(lock.locked)
    }

    func testNotificationMustBelongToActiveAccount() {
        let event = linkedEvent(link: "https://matrix.to/#/!room:example.org/$event")
        XCTAssertEqual(event, "$event")
        XCTAssertTrue(NoticeRoute.shouldWaitForSync(firstAttempt: nil, revision: 1))
        XCTAssertTrue(NoticeRoute.shouldWaitForSync(firstAttempt: 1, revision: 1))
        XCTAssertFalse(NoticeRoute.shouldWaitForSync(firstAttempt: 1, revision: 2))
        let route = NoticeRoute(room: "!room:example.org", tag: "current", event: event)
        let current = NoticeSettings(delivery: .hidden, tag: "current")
        XCTAssertTrue(route.matches(current))
        XCTAssertFalse(route.matches(NoticeSettings(delivery: .preview, tag: "other")))
        XCTAssertFalse(route.matches(NoticeSettings(delivery: .off, tag: "current")))
        XCTAssertFalse(NoticeRoute(room: route.room, tag: "").matches(current))
        XCTAssertTrue(NoticeRoute(room: route.room, tag: nil).matches(NoticeSettings(delivery: .off, tag: "current")))
    }
}

extension PrivacyTests {
    func testSharingIsOptInForEachAccount() {
        let suite = UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let first = ChatPrivacy(tag: "one", defaults: defaults)
        XCTAssertFalse(first.sendTyping)
        XCTAssertFalse(first.publicReceipts)
        first.sendTyping = true
        XCTAssertFalse(first.publicReceipts)
        first.publicReceipts = true
        let restored = ChatPrivacy(tag: "one", defaults: defaults)
        XCTAssertTrue(restored.sendTyping)
        XCTAssertTrue(restored.publicReceipts)
        for tag in ["two", "", nil] {
            let other = ChatPrivacy(tag: tag, defaults: defaults)
            XCTAssertFalse(other.sendTyping)
            XCTAssertFalse(other.publicReceipts)
        }
    }
}

extension PrivacyTests {
    func testNoticeResponseRequiresAnEventAndRechecksTheDestinationAfterUnlock() throws {
        let info = ["room_id": "!room:example.org", "event_id": "$event", "element_device": "b"]
        let route = try XCTUnwrap(NoticeRoute.response(info, identifier: "reply", reply: "Ответ"))
        XCTAssertEqual(route.action, .reply("Ответ"))
        XCTAssertEqual(NoticeRoute.response(info, identifier: "read")?.action, .read)
        XCTAssertEqual(NoticeRoute.response(info, identifier: "mute")?.action, .mute)
        XCTAssertNil(NoticeRoute.response(info, identifier: "reply", reply: "  "))
        XCTAssertNil(NoticeRoute.response(info, identifier: UNNotificationDismissActionIdentifier))
        for key in info.keys {
            var bad = info
            bad[key] = ""
            XCTAssertNil(NoticeRoute.response(bad, identifier: UNNotificationDefaultActionIdentifier))
        }
        let active = NoticeSettings(delivery: .hidden, tag: "a")
        XCTAssertEqual(route.destination(active, profiles: ["b": "Bob"], unlocked: false), .wait)
        XCTAssertEqual(route.destination(active, profiles: ["b": "Bob"], unlocked: true), .confirm("Bob"))
        XCTAssertEqual(route.destination(nil, profiles: ["b": "Bob"], unlocked: true), .confirm("Bob"))
        XCTAssertEqual(route.destination(active, profiles: [:], unlocked: true), .reject)
        XCTAssertEqual(route.destination(NoticeSettings(delivery: .hidden, tag: "b"), profiles: [:], unlocked: true), .current)
    }

    func testNoticeDeduplicationIsScopedToProfileAndDoesNotStoreReplyText() {
        var history = NoticeHistory()
        let first = NoticeRoute(room: "!room:example.org", tag: "a", event: "$1", action: .reply("private"))
        XCTAssertTrue(history.insert(first))
        XCTAssertFalse(history.insert(NoticeRoute(room: first.room, tag: "a", event: "$1")))
        XCTAssertTrue(history.insert(NoticeRoute(room: first.room, tag: "b", event: "$1")))
        XCTAssertTrue(history.insert(NoticeRoute(room: first.room, tag: "a", event: "$2")))
        let content = first.content()
        XCTAssertEqual(content.title, "Federra")
        XCTAssertEqual(content.body, String(localized: "Новое сообщение"))
        XCTAssertEqual(Set(content.userInfo.keys), ["room_id", "event_id", "element_device"])
        XCTAssertEqual(content.categoryIdentifier, "FEDERRA_MESSAGE")
        XCTAssertEqual(NoticeRoute.category.identifier, content.categoryIdentifier)
        XCTAssertEqual(NoticeRoute.category.actions.map(\.identifier), ["reply", "read", "mute"])
        for action in NoticeRoute.category.actions {
            XCTAssertTrue(action.options.contains([.foreground, .authenticationRequired]))
        }
    }
}

extension PrivacyTests {
    func testRepeatedResponseAfterRestartOnlyPersistsADigest() {
        let suite = UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let route = NoticeRoute(room: "!room:example.org", tag: "a", event: "$1", action: .reply("private"))
        var first = NoticeHistory(defaults: defaults)
        XCTAssertTrue(first.present(route))
        XCTAssertFalse(first.present(route))
        XCTAssertTrue(first.insert(route))
        var restarted = NoticeHistory(defaults: defaults)
        XCTAssertFalse(restarted.insert(route))
        XCTAssertFalse(restarted.present(route))
        XCTAssertTrue(restarted.present(NoticeRoute(room: route.room, tag: "b", event: route.event)))
        let stored = defaults.persistentDomain(forName: suite)
        XCTAssertEqual(stored?.count, 1)
        XCTAssertEqual((stored?.values.first as? [Data])?.map(\.count), [32])
    }
}

extension PrivacyTests {
    func testNotificationIdentifiersRejectControlCharacters() {
        let info = ["room_id": "!room:localhost", "event_id": "$event", "element_device": "profile"]
        for key in info.keys {
            var invalid = info
            invalid[key]?.append("\0extra")
            XCTAssertNil(NoticeRoute.response(invalid, identifier: "read"), key)
        }
    }

    @MainActor
    func testDuplicateResponseCannotDismissNewPreviewOrReplacePendingRoute() {
        let key = "federra.notificationResponses"
        let saved = UserDefaults.standard.object(forKey: key)
        defer { UserDefaults.standard.set(saved, forKey: key) }
        let notifications = Notifications()
        let old = NoticeRoute(room: "!room:localhost", tag: UUID().uuidString, event: "$old")
        notifications.receive(old)
        let pending = NoticeRoute(room: old.room, tag: "other", event: "$pending")
        notifications.route = pending
        let preview = Notice(event: "$new", room: old.room, title: "Studio", body: "New")
        notifications.preview = preview
        notifications.receive(old)
        XCTAssertEqual(notifications.preview, preview)
        XCTAssertEqual(notifications.route, pending)
    }
}
