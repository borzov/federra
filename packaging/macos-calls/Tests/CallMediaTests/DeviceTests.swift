import AppKit
import XCTest
@testable import CallMedia

@MainActor
final class DeviceTests: XCTestCase {
    func testVoiceNeverRequestsCameraAndEachDenialBlocksCapture() async throws {
        for denied in [MediaTrack.camera, .microphone] {
            var requests = [MediaTrack]()
            let room = FakeRoom()
            let session = MediaSession(makeRoom: { room }, requestAccess: {
                requests.append($0)
                return $0 != denied
            }, events: { _ in })
            try await session.connect(1, url: "", token: "", roomName: "room", participant: "local")
            try session.install(1, key: Data(count: 32), participant: "local", index: 0)
            try session.activate(1, index: 0)
            if denied == .camera {
                try await session.set(1, track: .microphone, enabled: true)
                XCTAssertEqual(requests, [.microphone])
            }
            let before = room.operations
            do {
                try await session.set(1, track: denied, enabled: true)
                XCTFail()
            } catch MediaError.permissionDenied {}
            XCTAssertEqual(room.operations, before)
            XCTAssertEqual(requests.last, denied)
            if denied == .camera {
                try await session.set(1, track: .microphone, enabled: false)
                XCTAssertEqual(requests, [.microphone, .camera])
            }
            await session.disconnect(1)
        }
    }

    func testHangupDuringAuthorizationPreventsPublication() async throws {
        let room = FakeRoom()
        var pending: CheckedContinuation<Bool, Never>?
        let session = MediaSession(makeRoom: { room }, requestAccess: { _ in
            await withCheckedContinuation { pending = $0 }
        }, events: { _ in })
        try await session.connect(2, url: "", token: "", roomName: "room", participant: "local")
        try session.install(2, key: Data(count: 32), participant: "local", index: 0)
        try session.activate(2, index: 0)
        let publication = Task { try await session.set(2, track: .camera, enabled: true) }
        while pending == nil { await Task.yield() }
        do { try await session.set(2, track: .microphone, enabled: false) }
        catch { XCTFail("Camera consent must not block mute") }
        let before = room.operations
        await session.disconnect(2)
        pending?.resume(returning: true)
        do { try await publication.value; XCTFail() } catch {}
        XCTAssertEqual(room.operations, before + ["close"])
    }

    func testCameraSwitchAndFailureLeaveMicrophoneLive() async throws {
        let room = FakeRoom()
        var events = [MediaEvent]()
        let session = MediaSession(makeRoom: { room }) { events.append($0) }
        try await session.connect(1, url: "", token: "", roomName: "room", participant: "local")
        try session.install(1, key: Data(count: 32), participant: "local", index: 0)
        try session.activate(1, index: 0)
        try await session.set(1, track: .microphone, enabled: true)
        try await session.set(1, track: .camera, enabled: true)
        let before = room.operations
        await session.switchCamera(1, "usb")
        XCTAssertEqual(room.operations, before + ["usb"])
        await session.switchCamera(1, "removed")
        XCTAssertEqual(events.suffix(2), [.changed(1, .camera, false), .trackFailed(1, .camera)])
        XCTAssertEqual(room.operations, before + ["usb", "discard camera"])
        try await session.set(1, track: .camera, enabled: true)
        XCTAssertEqual(events.last, .changed(1, .camera, true))
        try await session.set(1, track: .microphone, enabled: false)
        await session.disconnect(1)
        await session.switchCamera(1, "usb")
        XCTAssertEqual(room.operations.last, "close")
    }

    func testOldDisconnectCannotResetNextCallsRoutes() {
        var routes = AudioRoutes()
        let previous = NSObject(), next = NSObject()
        routes.owner = previous
        routes.select(input: false, id: "usb") { _, _ in }
        routes.owner = next
        routes.restore(after: previous) { _, _ in XCTFail() }
        XCTAssertEqual(routes.output, "usb")
        routes.restore(after: next) { input, id in
            XCTAssertFalse(input)
            XCTAssertNil(id)
        }
        XCTAssertNil(routes.output)
        XCTAssertNil(routes.owner)
    }

    func testIndependentRoutesAndHeadsetRemoval() async {
        var routes = AudioRoutes()
        var choices = [(Bool, String?)]()
        routes.select(input: true, id: "usb") { choices.append(($0, $1)) }
        routes.select(input: false, id: "headset") { choices.append(($0, $1)) }
        XCTAssertEqual(choices.compactMap { $0.1 }, ["usb", "headset"])
        routes.refresh(inputs: ["usb"], outputs: ["speakers"]) { choices.append(($0, $1)) }
        XCTAssertEqual(routes.input, "usb")
        XCTAssertNil(routes.output)
        XCTAssertEqual(choices.count, 3)
        XCTAssertFalse(choices[2].0)
        XCTAssertNil(choices[2].1)
        routes.refresh(inputs: [], outputs: ["headset"]) { choices.append(($0, $1)) }
        XCTAssertNil(routes.input)
        XCTAssertNil(routes.output)
        XCTAssertEqual(choices.count, 4)
    }
}
