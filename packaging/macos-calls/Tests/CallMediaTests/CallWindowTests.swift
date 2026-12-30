import AppKit
import XCTest
import LiveKit
@testable import CallMedia

@MainActor
final class CallWindowTests: XCTestCase {
    func testRestoreAndHangup() async throws {
        _ = NSApplication.shared
        var commands = [CallWindow.Action]()
        let call = CallWindow(attempt: 7, title: "Federra", labels: .test) { id, action in
            XCTAssertEqual(id, 7)
            commands.append(action)
        }
        call.show(7)
        let window = call.window
        XCTAssertTrue(window.isVisible)
        XCTAssertFalse(call.microphone.isEnabled)
        call.receive(.activated(6, 1))
        XCTAssertFalse(call.microphone.isEnabled)
        call.receive(.connected(7))
        call.receive(.activated(7, 1))
        XCTAssertEqual(call.duration.stringValue, "00:00")
        XCTAssertTrue(call.microphone.isEnabled)
        XCTAssertTrue(call.share.isEnabled)
        call.microphone.performClick(nil)
        XCTAssertFalse(call.microphone.isEnabled)
        call.receive(.changed(6, .microphone, true))
        XCTAssertFalse(call.microphone.isEnabled)
        call.receive(.changed(7, .microphone, true))
        call.microphone.performClick(nil)
        call.receive(.changed(7, .microphone, false))
        call.camera.performClick(nil)
        call.receive(.changed(7, .camera, true))
        window.miniaturize(nil)
        for _ in 0..<100 where !window.isMiniaturized { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertTrue(window.isMiniaturized)
        call.show(6)
        XCTAssertTrue(window.isMiniaturized)
        call.show(7)
        for _ in 0..<100 where window.isMiniaturized { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertFalse(window.isMiniaturized)
        XCTAssertTrue(window === call.window)
        window.performClose(nil)
        call.show(7)
        call.receive(.activated(7, 3))
        call.receive(.ended(7))
        XCTAssertFalse(window.isVisible)
        XCTAssertEqual(commands, [.set(.microphone, true), .set(.microphone, false), .set(.camera, true), .end])
    }

    func testKeyboardAndAccessibleLabelsInBothAppearances() async throws {
        _ = NSApplication.shared
        for theme in [NSAppearance.Name.aqua, .darkAqua] {
            var commands = [CallWindow.Action]()
            let call = CallWindow(attempt: 1, title: "Команда", labels: .test) { _, action in commands.append(action) }
            call.window.appearance = NSAppearance(named: theme)
            call.show(1)
            call.receive(.connected(1))
            call.receive(.activated(1, 0))
            call.window.contentView?.layoutSubtreeIfNeeded()
            XCTAssertEqual(call.window.effectiveAppearance.name, theme)
            XCTAssertEqual(call.microphone.accessibilityLabel(), "Microphone")
            XCTAssertEqual(call.camera.accessibilityLabel(), "Camera")
            XCTAssertEqual(call.share.accessibilityLabel(), "Share window")
            XCTAssertFalse(call.microphone.frame.isEmpty)
            for (key, code, button) in [("m", UInt16(46), call.microphone), ("v", UInt16(9), call.camera)] {
                let event = try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero,
                    modifierFlags: [.command, .shift], timestamp: 1, windowNumber: call.window.windowNumber,
                    context: nil, characters: key.uppercased(), charactersIgnoringModifiers: key.uppercased(),
                    isARepeat: false, keyCode: code))
                XCTAssertTrue(button.performKeyEquivalent(with: event))
                call.receive(.changed(1, key == "m" ? .microphone : .camera, true))
            }
            call.receive(.ended(1))
            XCTAssertEqual(commands, [.set(.microphone, true), .set(.camera, true)])
        }
    }

    func testVideoLayoutAndLateFramesAfterClose() async {
        _ = NSApplication.shared
        let call = CallWindow(attempt: 1, title: "Conversation", labels: .test) { _, _ in }
        let local = await LocalVideoTrack.createBufferTrack(source: .camera)
        let remote = await LocalVideoTrack.createBufferTrack(source: .camera)
        call.updateParticipants(1, names: ["a":"Anna"])
        call.show(1)
        let compact = call.window.frame.size
        XCTAssertEqual(compact, NSSize(width: 482, height: 414))
        XCTAssertTrue(call.window.styleMask.contains(.resizable))
        call.video(cameras: [:], local: local)
        call.window.contentView?.layoutSubtreeIfNeeded()
        XCTAssertGreaterThan(call.window.frame.width, compact.width)
        await Task.yield()
        XCTAssertFalse(call.preview.isHiddenOrHasHiddenAncestor)
        XCTAssertTrue(call.remoteViews.isEmpty)
        call.video(cameras: ["a": remote], local: local)
        call.window.contentView?.layoutSubtreeIfNeeded()
        XCTAssertEqual(call.window.frame.size, NSSize(width: 694, height: 522))
        XCTAssertTrue(call.remoteViews.first?.track === remote)
        XCTAssertTrue(call.preview.track === local)
        XCTAssertTrue(call.stage.tiles["a"]!.frame.contains(call.stage.local.frame))
        XCTAssertGreaterThan(call.stage.tiles["a"]!.frame.width, call.stage.local.frame.width)
        await Task.yield()
        XCTAssertFalse(call.remoteViews.first!.isHiddenOrHasHiddenAncestor)
        call.stage.local.moveButton.performClick(nil)
        XCTAssertTrue(call.stage.left)
        call.stage.arrange()
        XCTAssertEqual(call.stage.local.frame.minX, 16)
        let third = await LocalVideoTrack.createBufferTrack(source: .camera)
        call.updateParticipants(1, names: ["a":"Anna", "b":"Max"])
        call.video(cameras: ["a": remote, "b": third], local: local)
        XCTAssertEqual(call.window.frame.size, NSSize(width: 694, height: 566))
        XCTAssertEqual(call.remoteViews.count, 2)
        XCTAssertFalse(call.stage.tiles["a"]!.frame.intersects(call.stage.tiles["b"]!.frame))
        XCTAssertFalse(call.stage.local.frame.intersects(call.stage.tiles["b"]!.frame))
        call.stage.speaking("b")
        try? await Task.sleep(for: .milliseconds(480))
        XCTAssertEqual(call.stage.speaker, "b")
        XCTAssertLessThan(call.stage.tiles["b"]!.frame.minY, call.stage.tiles["a"]!.frame.minY)
        call.stage.pin("b")
        XCTAssertEqual(call.stage.pinned, "b")
        XCTAssertGreaterThan(call.stage.tiles["b"]!.frame.width, call.stage.tiles["a"]!.frame.width)
        call.video(cameras: ["a": remote], local: nil, shared: third, presenter: "b")
        let normal = call.presentation.frame.width
        call.stage.enlarge()
        XCTAssertGreaterThan(call.presentation.frame.width, normal)
        XCTAssertTrue(call.stage.tiles["a"]!.isHidden)
        call.updateParticipants(1, names: ["a":"Anna"])
        XCTAssertNil(call.stage.pinned)
        call.video(cameras: ["a": remote], local: nil)
        XCTAssertFalse(call.stage.expanded)
        XCTAssertTrue(call.remoteViews.count == 1)
        XCTAssertNil(call.preview.track)
        call.video(cameras: [:], local: nil)
        XCTAssertEqual(call.window.frame.size, compact)
        call.video(cameras: ["a": remote], local: local)
        call.window.performClose(nil)
        call.video(cameras: ["a": remote], local: local)
        XCTAssertTrue(call.remoteViews.isEmpty)
        XCTAssertNil(call.preview.track)
        XCTAssertFalse(call.window.isVisible)
    }

    func testRemoteEndDoesNotSendHangup() async {
        _ = NSApplication.shared
        let call = CallWindow(attempt: 9, title: "Federra", labels: .test) { _, _ in XCTFail() }
        call.show(9)
        call.receive(.ended(8))
        XCTAssertTrue(call.window.isVisible)
        call.receive(.failed(9))
        call.show(9)
        XCTAssertFalse(call.window.isVisible)
    }
}

extension CallWindow.Labels {
    static let test = Self(connecting: "Connecting…", microphone: "Microphone", camera: "Camera",
                           share: "Share window", end: "End call")
}
