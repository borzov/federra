import XCTest
import LocalAuthentication
@testable import Federra

final class PrivacyTests: XCTestCase {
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
