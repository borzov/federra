import AppKit
import XCTest
@testable import CallMedia

@MainActor
final class FakeRoom: MediaRoom {
    var operations = [String]()
    var fail = false
    var closed: (() -> Void)?
    var pending: CheckedContinuation<Void, Never>?
    var suspend = false
    var disconnected: XCTestExpectation?

    func connect(url: String, token: String, closed: @escaping () -> Void) async throws -> (String, String) {
        self.closed = closed
        if suspend { await withCheckedContinuation { pending = $0 } }
        if fail { throw CancellationError() }
        return ("room", "local")
    }
    func install(_ key: Data, participant: String, index: UInt8) {
        operations.append("\(participant):\(index)")
    }
    func remove(_ participant: String) { operations.append("remove \(participant)") }
    func activate(_ index: UInt8) { operations.append("active:\(index)") }
    func set(_ track: MediaTrack, enabled: Bool) async throws {
        if suspend { await withCheckedContinuation { pending = $0 } }
        if fail { throw CancellationError() }
        operations.append("track")
    }
    func switchCamera(_ id: String) async throws {
        guard id == "usb" else { throw MediaError.trackFailed }
        operations.append(id)
    }
    func discardCamera() async throws { operations.append("discard camera") }
    func disconnect() async {
        operations.append("close")
        disconnected?.fulfill()
    }
}

@MainActor
final class MediaSessionTests: XCTestCase {
    private let key = Data(repeating: 1, count: 16)

    func testMismatchedRoomOrParticipantClosesBeforePublishing() async {
        for (name, identity) in [("other", "local"), ("room", "other")] {
            let room = FakeRoom()
            var events = [MediaEvent]()
            let session = MediaSession(makeRoom: { room }) { events.append($0) }
            do {
                try await session.connect(1, url: "", token: "", roomName: name, participant: identity)
                XCTFail()
            } catch {}
            XCTAssertEqual(events, [.connecting(1), .failed(1)])
            XCTAssertEqual(room.operations, ["close"])
            XCTAssertThrowsError(try session.install(1, key: key, participant: "local", index: 0))
        }
    }

    func testMatrixRTCKeyLengths() async throws {
        let room = FakeRoom()
        let session = MediaSession(makeRoom: { room }) { _ in }
        try await session.connect(1, url: "", token: "", roomName: "room", participant: "local")
        for length in [15, 17, 31, 33] {
            XCTAssertThrowsError(try session.install(1, key: Data(count: length), participant: "remote", index: 0))
        }
        try session.install(1, key: Data(count: 32), participant: "remote", index: 0)
        await session.disconnect(1)
    }

    func testRemoteKeysNeverSelectSenderIndex() async throws {
        let room = FakeRoom()
        var events = [MediaEvent]()
        let session = MediaSession(makeRoom: { room }) { events.append($0) }
        try await session.connect(1, url: "", token: "", roomName: "room", participant: "local")
        try session.install(1, key: key, participant: "remote", index: 255)
        XCTAssertThrowsError(try session.activate(1, index: 255))
        XCTAssertThrowsError(try session.install(1, key: Data(), participant: "local", index: 2))
        do {
            try await session.set(1, track: .microphone, enabled: true)
            XCTFail()
        } catch {}
        try session.install(1, key: key, participant: "local", index: 2)
        try session.activate(1, index: 2)
        try session.install(1, key: key, participant: "remote", index: 3)
        try await session.set(1, track: .camera, enabled: true)
        await session.disconnect(1)
        await session.disconnect(1)
        XCTAssertEqual(room.operations, ["remote:255", "local:2", "active:2", "remote:3", "track", "close"])
        XCTAssertEqual(events.last, .ended(1))
        XCTAssertThrowsError(try session.activate(1, index: 2))
    }

    func testFailureAndLateEvents() async throws {
        let first = FakeRoom(), second = FakeRoom()
        first.fail = true
        var rooms = [first, second]
        var events = [MediaEvent]()
        let session = MediaSession(makeRoom: { rooms.removeFirst() }) { events.append($0) }
        do {
            try await session.connect(1, url: "", token: "", roomName: "room", participant: "local")
            XCTFail()
        } catch {}
        XCTAssertEqual(first.operations, ["close"])
        try await session.connect(2, url: "", token: "", roomName: "room", participant: "local")
        first.closed?()
        await Task.yield()
        await session.disconnect(1)
        XCTAssertThrowsError(try session.install(1, key: key, participant: "local", index: 1))
        XCTAssertEqual(events, [.connecting(1), .failed(1), .connecting(2), .connected(2)])
        XCTAssertTrue(second.operations.isEmpty)
        await session.disconnect(2)
    }

    func testHangupDuringConnect() async throws {
        let room = FakeRoom()
        room.suspend = true
        var events = [MediaEvent]()
        let session = MediaSession(makeRoom: { room }) { events.append($0) }
        let connection = Task { try await session.connect(1, url: "", token: "", roomName: "room", participant: "local") }
        while room.pending == nil { await Task.yield() }
        await session.disconnect(1)
        room.pending?.resume()
        _ = await connection.result
        XCTAssertEqual(events, [.connecting(1), .ended(1)])
        XCTAssertEqual(room.operations, ["close"])
    }

    func testLateTrackCompletionAndFreshSession() async throws {
        let first = FakeRoom(), second = FakeRoom()
        var rooms = [first, second]
        var events = [MediaEvent]()
        let session = MediaSession(makeRoom: { rooms.removeFirst() }) { events.append($0) }
        try await session.connect(7, url: "", token: "", roomName: "room", participant: "local")
        try session.install(7, key: key, participant: "local", index: 0)
        try session.activate(7, index: 0)
        first.suspend = true
        let track = Task { try await session.set(7, track: .camera, enabled: true) }
        while first.pending == nil { await Task.yield() }
        await session.disconnect(7)
        do {
            try await session.connect(7, url: "", token: "", roomName: "room", participant: "local")
            XCTFail()
        } catch {}
        try await session.connect(8, url: "", token: "", roomName: "room", participant: "local")
        first.pending?.resume()
        _ = await track.result
        XCTAssertThrowsError(try session.activate(8, index: 0))
        XCTAssertEqual(events.last, .connected(8))
        XCTAssertFalse(events.contains(.changed(7, .camera, true)))
        await session.disconnect(8)
    }

    func testReleasingSessionClosesRoom() async throws {
        let room = FakeRoom()
        var session: MediaSession? = MediaSession(makeRoom: { room }) { _ in }
        try await session?.connect(1, url: "", token: "", roomName: "room", participant: "local")
        let done = expectation(description: "Disconnect after releasing the session")
        room.disconnected = done
        session = nil
        await fulfillment(of: [done], timeout: 2)
        XCTAssertEqual(room.operations, ["close"])
    }

    func testCallWindowDrivesOnlyItsSession() async throws {
        _ = NSApplication.shared
        let room = FakeRoom()
        var events = [MediaEvent]()
        let session = MediaSession(makeRoom: { room }) { events.append($0) }
        try await session.connect(3, url: "", token: "", roomName: "room", participant: "local")
        session.present(3, title: "Federra", labels: .test)
        let call = try XCTUnwrap(session.window)
        try session.install(3, key: key, participant: "local", index: 0)
        try session.activate(3, index: 0)
        session.present(3, title: "Federra", labels: .test)
        XCTAssertTrue(session.window === call)
        call.microphone.performClick(nil)
        for _ in 0..<100 where !call.microphone.isEnabled { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(events.last, .changed(3, .microphone, true))
        room.fail = true
        call.camera.performClick(nil)
        XCTAssertTrue(call.microphone.isEnabled)
        for _ in 0..<100 where !call.camera.isEnabled { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(events.last, .trackFailed(3, .camera))
        XCTAssertTrue(call.microphone.isEnabled)
        call.window.performClose(nil)
        XCTAssertEqual(events.last, .endRequested(3))
        XCTAssertThrowsError(try session.activate(3, index: 0))
        for _ in 0..<100 where events.last != .ended(3) { try await Task.sleep(for: .milliseconds(10)) }
        session.present(3, title: "Federra", labels: .test)
        XCTAssertNil(session.window)
        XCTAssertEqual(events.last, .ended(3))
        XCTAssertEqual(room.operations, ["local:0", "active:0", "track", "close"])
    }

    func testFailedMuteEndsCall() async throws {
        _ = NSApplication.shared
        let room = FakeRoom()
        var events = [MediaEvent]()
        let session = MediaSession(makeRoom: { room }) { events.append($0) }
        try await session.connect(4, url: "", token: "", roomName: "room", participant: "local")
        session.present(4, title: "Federra", labels: .test)
        try session.install(4, key: key, participant: "local", index: 0)
        try session.activate(4, index: 0)
        try await session.set(4, track: .microphone, enabled: true)
        room.fail = true
        let call = try XCTUnwrap(session.window)
        call.microphone.performClick(nil)
        for _ in 0..<100 where events.last != .failed(4) { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(events.last, .failed(4))
        XCTAssertFalse(call.window.isVisible)
        XCTAssertEqual(room.operations.last, "close")
    }

    func testABI() {
        XCTAssertEqual(federra_calls_self_test(), 0)
    }
}
