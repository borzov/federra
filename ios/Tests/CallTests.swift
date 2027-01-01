import XCTest
import class LiveKit.LocalVideoTrack
import class LiveKit.BufferCapturer
import SwiftUI
@testable import Federra

private final class NativeAccount: Session, @unchecked Sendable {
    var call: CallInfo?
    var service: String?
    override func callServiceRequest(id: String) -> String? { service }
    override func iosCallProblem(id: String) -> String? { "Server unavailable" }
    override func callInfo() -> CallInfo? { call }
    override func startIosCall(roomId: String, title: String, video: Bool, answer: String?) throws {
        call = CallInfo(id: answer ?? "outgoing", room: roomId, phase: .connecting, video: video, seconds: 0)
    }
    override func endCall(id: String) { if call?.id == id { call = nil } }
}

final class CallTests: XCTestCase {
    @MainActor
    func testOnlyFullScreenCallsCoverTheChat() {
        let account = NativeAccount(noHandle: .init())
        let calls = Calls()
        XCTAssertFalse(calls.coversChat)
        account.call = CallInfo(id: "a", room: "!room:test", phase: .incoming, video: false, seconds: 0)
        calls.refresh(account)
        XCTAssertTrue(calls.coversChat)
        account.call?.phase = .active
        calls.refresh(account)
        calls.minimized = true
        XCTAssertFalse(calls.coversChat)
        calls.minimized = false
        XCTAssertTrue(calls.coversChat)
        account.call?.phase = .ended
        calls.refresh(account)
        XCTAssertFalse(calls.coversChat)
    }

    @MainActor
    func testServicePromptAndFailureFollowTheLiveAttempt() {
        let account = NativeAccount(noHandle: .init())
        let calls = Calls()
        account.call = CallInfo(id: "a", room: "!room:test", phase: .connecting, video: false, seconds: 0)
        calls.refresh(account)
        account.service = "https://rtc.example.org/"
        calls.refresh(account)
        XCTAssertEqual(calls.service, account.service)
        account.call?.phase = .outgoing
        calls.refresh(account)
        XCTAssertEqual(calls.service, account.service)
        account.call?.phase = .failed
        calls.refresh(account)
        XCTAssertNil(calls.service)
        XCTAssertEqual(calls.problem, "Server unavailable")
        account.call = nil
        calls.refresh(account)
        XCTAssertNil(calls.problem)
    }

    @MainActor
    func testOnlyMatchingCallCanAttachAndBackgroundCancelsPendingVideo() throws {
        let account = NativeAccount(noHandle: .init())
        let calls = Calls()
        let request = Calls.Request(room: "!a:test", video: true, answer: "$answer")
        calls.start(request, session: account, title: "Call")
        defer { calls.stop(account) }
        let config = try JSONDecoder().decode(DesktopCall.Config.self, from: Data("""
            {"callId":"$answer","roomId":"!a:test","group":false,"video":true,
             "participant":"a","room":"room","url":"wss://example.invalid","title":"Call"}
            """.utf8))
        XCTAssertTrue(calls.matches(config))
        account.call?.room = "!other:test"
        XCTAssertFalse(calls.matches(config))
        account.call?.room = request.room
        account.call?.id = "$other"
        XCTAssertFalse(calls.matches(config))
        account.call?.id = "$answer"
        calls.background()
        let window = CallWindow(attempt: 1, group: false)
        calls.attach(window)
        XCTAssertFalse(window.cameraAllowed)
        XCTAssertFalse(calls.matches(config))
        calls.stop(account)
        XCTAssertFalse(calls.matches(config))
        XCTAssertNil(Calls.owner)
    }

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

    @MainActor
    func testMemberReplacementDropsFocusAndLateRoster() {
        let panel = CallWindow(attempt: 8, group: true)
        panel.updateParticipants(8, names: ["a": "A", "b": "B"])
        panel.speaking("b")
        XCTAssertEqual(panel.featured, "b")
        panel.pin = "a"
        XCTAssertEqual(panel.featured, "a")
        panel.updateParticipants(7, names: [:])
        XCTAssertEqual(panel.pin, "a")
        panel.updateParticipants(8, names: [:])
        panel.updateParticipants(8, names: ["a": "A", "b": "B"])
        XCTAssertNil(panel.pin)
        XCTAssertNil(panel.speaker)
        panel.receive(.ended(8))
        panel.updateParticipants(8, names: ["b": "B"])
        XCTAssertTrue(panel.names.isEmpty)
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
    func testCameraAndShareRequireForegroundAndKey() {
        let panel = CallWindow(attempt: 8, group: false)
        XCTAssertFalse(panel.canShare)
        panel.receive(.activated(7, 0))
        XCTAssertFalse(panel.canShare)
        panel.receive(.activated(8, 0))
        panel.updateParticipants(8, names: ["a": "A"])
        XCTAssertTrue(panel.canShare)
        panel.receive(.reconnecting(8, true))
        XCTAssertFalse(panel.canShare)
        panel.receive(.reconnecting(8, false))
        panel.suspendVideo()
        XCTAssertFalse(panel.cameraAllowed)
        panel.receive(.ended(8))
        panel.receive(.activated(8, 1))
        XCTAssertFalse(panel.canShare)
    }

    func testEncryptionProvider() {
        XCTAssertEqual(federra_calls_self_test(), 0)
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

    @MainActor
    func testCallScreens() async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true }
        let calls = Calls()
        let panel = CallWindow(attempt: 1, group: false)
        // Render synthetic video in the real LiveKit views without opening hardware.
        let camera = await LocalVideoTrack.createBufferTrack(source: .camera)
        let slide = await LocalVideoTrack.createBufferTrack(source: .screenShareVideo)
        let feed = try [camera, slide].map { try XCTUnwrap($0.capturer as? BufferCapturer) }
        for capturer in feed { _ = try await capturer.startCapture() }
        var frame: CVPixelBuffer?
        XCTAssertEqual(CVPixelBufferCreate(nil, 640, 360, kCVPixelFormatType_32BGRA, nil, &frame), kCVReturnSuccess)
        let image = try XCTUnwrap(frame)
        CVPixelBufferLockBaseAddress(image, [])
        let pixels = try XCTUnwrap(CVPixelBufferGetBaseAddress(image))
        for y in 0..<360 {
            let row = pixels.advanced(by: y * CVPixelBufferGetBytesPerRow(image)).assumingMemoryBound(to: UInt32.self)
            for x in 0..<640 { row[x] = [0xff184974, 0xff207b9c, 0xff49b1be, 0xffe2be80][(x + y) / 250] }
        }
        CVPixelBufferUnlockBaseAddress(image, [])
        var call = CallInfo(id: "one", room: "!room:test", phase: .incoming, video: true, seconds: 204)
        func capture(_ name: String) async throws {
            let screen = CallScreen(call: call, title: panel.names.count > 1 ? "Команда дизайна" : "Анна Орлова",
                                    calls: calls, panel: panel, end: {}, chat: {}) {
                Portrait(name: "Анна Орлова", photo: nil, size: 152)
            }.environment(\.locale, Locale(identifier: "ru_RU"))
            window.rootViewController = UIHostingController(rootView: screen)
            window.isHidden = false
            for _ in 0..<6 {
                for capturer in feed { capturer.capture(image) }
                try await Task.sleep(for: .milliseconds(80))
            }
            let shot = UIGraphicsImageRenderer(bounds: window.bounds).image { _ in
                XCTAssertTrue(window.drawHierarchy(in: window.bounds, afterScreenUpdates: true))
            }
            let attachment = XCTAttachment(image: shot)
            attachment.name = "Call-" + name
            attachment.lifetime = .keepAlways
            add(attachment)
        }
        try await capture("Incoming")
        call.phase = .active
        panel.receive(.activated(1, 0))
        panel.receive(.changed(1, .microphone, true))
        panel.updateParticipants(1, names: ["a": "Анна Орлова"])
        try await capture("Audio")
        panel.video(cameras: ["a": camera], local: camera, shared: nil, presenter: nil)
        panel.receive(.changed(1, .camera, true))
        try await capture("Video")
        XCTAssertNotNil(camera.dimensions)
        panel.updateParticipants(1, names: ["a": "Анна Орлова", "b": "Максим Ветров"])
        panel.speaking("a")
        try await capture("Group")
        panel.video(cameras: ["a": camera], local: camera, shared: slide, presenter: "a")
        try await capture("Receiving")
        XCTAssertNotNil(slide.dimensions)
        panel.video(cameras: [:], local: nil, shared: nil, presenter: nil)
        panel.receive(.changed(1, .camera, false))
        panel.shareState = .active
        try await capture("Sharing")
        calls.window = panel
        calls.minimized = true
        XCTAssertFalse(panel.cameraAllowed)
        XCTAssertTrue(panel.sharing)
        try await capture("Banner")
        for capturer in feed { _ = try await capturer.stopCapture() }
    }
}
