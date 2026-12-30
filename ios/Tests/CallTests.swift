import XCTest
import WebKit
@testable import Federra

final class CallTests: XCTestCase {
    func testIncomingScreenRequiresAnUnlockedActiveApp() {
        XCTAssertTrue(CallPhase.incoming.showInvitation(active: true, locked: false))
        XCTAssertFalse(CallPhase.incoming.showInvitation(active: false, locked: false))
        XCTAssertFalse(CallPhase.incoming.showInvitation(active: true, locked: true))
        XCTAssertFalse(CallPhase.active.showInvitation(active: true, locked: false))
    }

    func testDelayedAccountSwitchCannotEndAnotherCall() {
        let pending = CallHandoff(owner: "A", call: "first", route: nil, slot: "B", notices: false)
        var current = CallInfo(id: "first", room: "!room:test", phase: .active, video: false, seconds: 1)
        XCTAssertTrue(pending.matches(owner: "A", current: current))
        XCTAssertFalse(pending.matches(owner: "B", current: current))
        current.id = "second"
        XCTAssertFalse(pending.matches(owner: "A", current: current))
        XCTAssertFalse(pending.matches(owner: "A", current: nil))
    }

    func testRestrictCallNavigation() throws {
        let launch = try XCTUnwrap(URL(string: "http://127.0.0.1:12345/#one"))
        XCTAssertTrue(CallWindow.allows(launch, main: true, launch: launch, widgetPort: 23456))
        for raw in ["http://127.0.0.1:54321/#one", "http://localhost:12345/#one",
                    "http://127.0.0.1:12345/#two", "https://call.element.io/room"] {
            XCTAssertFalse(CallWindow.allows(try XCTUnwrap(URL(string: raw)), main: true, launch: launch, widgetPort: 23456))
        }
        XCTAssertTrue(CallWindow.allows(try XCTUnwrap(URL(string: "http://127.0.0.1:23456/room#?a=1")),
                                        main: false, launch: launch, widgetPort: 23456))
        for raw in ["http://127.0.0.1:12345/room", "http://127.0.0.1:23457/room", "http://localhost:23456/room",
                    "https://call.element.io/room", "https://call.element.io.example/room",
                    "https://call.element.io:8443/room", "https://call.element.io/", "https://a@call.element.io/room"] {
            XCTAssertFalse(CallWindow.allows(try XCTUnwrap(URL(string: raw)), main: false, launch: launch, widgetPort: 23456))
        }
    }

    func testPushCannotAnswerDifferentProfileOrLaterCall() {
        let call = CallInfo(id: "$a", room: "!room:example.org", phase: .incoming, video: false, seconds: 0)
        let push = PushCall(route: NoticeRoute(room: call.room, tag: "device", event: call.id))
        var finished = FinishedCalls()
        XCTAssertFalse(finished.contains(push.route))
        finished.remember(push.route)
        XCTAssertTrue(finished.contains(push.route))
        XCTAssertFalse(finished.contains(NoticeRoute(room: call.room, tag: "device", event: "$b")))
        XCTAssertTrue(push.matches(call, tag: "device"))
        XCTAssertFalse(push.matches(call, tag: "other"))
        var next = call
        next.id = "$b"
        XCTAssertFalse(push.matches(next, tag: "device"))
        next = call
        next.room = "!other:example.org"
        XCTAssertFalse(push.matches(next, tag: "device"))
    }

    @MainActor
    func testShareCreatesOnlyVideoAndEndsTrack() async throws {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        let web = WKWebView(frame: .zero, configuration: config)
        // Exercise the actual track adapter with a synthetic grant, without starting the recorder.
        let adapter = CallShare.script(port: 23456)
            .replacingOccurrences(of: "window === top", with: "false")
            .replacingOccurrences(of: "location.origin", with: "'http://127.0.0.1:23456'")
            .replacingOccurrences(of: "navigator.userActivation?.isActive", with: "true")
            .replacingOccurrences(of: "window.webkit.messageHandlers.callShare", with: "{postMessage: async () => true}")
        let result = try await web.callAsyncJavaScript("""
            Object.defineProperty(navigator, 'mediaDevices', {value: {}});
            \(adapter)
            const stream = await navigator.mediaDevices.getDisplayMedia();
            const track = stream.getVideoTracks()[0];
            let ended = false;
            track.onended = () => ended = true;
            const canvas = document.createElement('canvas');
            await window.federraDisplay(canvas.toDataURL('image/jpeg').split(',')[1]);
            await window.federraDisplay(null);
            const next = await navigator.mediaDevices.getDisplayMedia();
            track.stop();
            const stillSharing = typeof window.federraDisplay === 'function';
            window.dispatchEvent(new Event('pagehide'));
            return stream.getAudioTracks().length === 0 && ended && track.readyState === 'ended'
                && stillSharing && next.getVideoTracks()[0].readyState === 'ended';
            """, arguments: [:], in: nil, contentWorld: .page)
        XCTAssertEqual(result as? Bool, true)
    }

    func testLatePushDoesNotRingAfterSyncAnswerOrTagChange() {
        let push = PushCall(route: NoticeRoute(room: "!room:test", tag: "device", event: "$a"))
        var call = CallInfo(id: "$a", room: "!room:test", phase: .incoming, video: false, seconds: 0)
        XCTAssertTrue(push.canRing(tag: "device", info: nil))
        XCTAssertTrue(push.canRing(tag: "device", info: call))
        XCTAssertFalse(push.canRing(tag: "", info: nil))
        XCTAssertFalse(push.canRing(tag: "other", info: nil))
        for phase in [CallPhase.connecting, .active, .reconnecting, .ended, .missed, .declined] {
            call.phase = phase
            XCTAssertFalse(push.canRing(tag: "device", info: call))
        }
        call.id = "$previous"
        XCTAssertTrue(push.canRing(tag: "device", info: call))
        call.phase = .incoming
        XCTAssertFalse(push.canRing(tag: "device", info: call))
    }

    func testOldStatusDoesNotCancelNextPushUntilMatched() {
        var next = PushCall(route: NoticeRoute(room: "!room:test", tag: "device", event: "$next"))
        let old = CallInfo(id: "$old", room: "!room:test", phase: .ended, video: false, seconds: 0)
        XCTAssertFalse(next.displaced(by: old))
        XCTAssertFalse(next.displaced(by: nil))
        next.matched = true
        XCTAssertTrue(next.displaced(by: old))
        XCTAssertTrue(next.displaced(by: nil))
    }

    func testLateRingAfterAnswerTimeoutOnlyDeclinesMatchingInvite() {
        var declined = FinishedCalls()
        declined.remember(NoticeRoute(room: "!room:test", tag: "device", event: "$late"))
        var ring = CallInfo(id: "$late", room: "!room:test", phase: .incoming, video: false, seconds: 0)
        XCTAssertTrue(declined.shouldDecline(ring, tag: "device"))
        XCTAssertFalse(declined.shouldDecline(ring, tag: "other"))
        ring.phase = .active
        XCTAssertFalse(declined.shouldDecline(ring, tag: "device"))
        ring.phase = .incoming
        ring.id = "$next"
        XCTAssertFalse(declined.shouldDecline(ring, tag: "device"))
    }

    func testCallStateAndTimer() {
        let active = CallInfo(id: "test", room: "room", phase: .active, video: true, seconds: 125)
        XCTAssertEqual(active.status, "2:05")
        XCTAssertFalse(CallPhase.reconnecting.finished)
        XCTAssertTrue(CallPhase.untrusted.finished)
        XCTAssertTrue(CallPhase.missed.finished)
    }
}
