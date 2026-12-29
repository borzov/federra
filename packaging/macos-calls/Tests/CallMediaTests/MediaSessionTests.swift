import XCTest
@testable import CallMedia

@MainActor
private final class FakeRoom: MediaRoom {
    var operations = [String]()
    var fail = false
    var closed: (() -> Void)?
    var pending: CheckedContinuation<Void, Never>?
    var suspend = false
    var disconnected: XCTestExpectation?

    func connect(url: String, token: String, closed: @escaping () -> Void) async throws -> String {
        self.closed = closed
        if suspend { await withCheckedContinuation { pending = $0 } }
        if fail { throw CancellationError() }
        return "local"
    }
    func install(_ key: Data, participant: String, index: UInt8) {
        operations.append("\(participant):\(index)")
    }
    func activate(_ index: UInt8) { operations.append("active:\(index)") }
    func set(_ track: MediaTrack, enabled: Bool) async throws {
        if suspend { await withCheckedContinuation { pending = $0 } }
        operations.append("track")
    }
    func disconnect() async {
        operations.append("close")
        disconnected?.fulfill()
    }
}

@MainActor
final class MediaSessionTests: XCTestCase {
    private let key = Data(repeating: 1, count: 16)

    func testRemoteKeysNeverSelectSenderIndex() async throws {
        let room = FakeRoom()
        var events = [MediaEvent]()
        let session = MediaSession(makeRoom: { room }) { events.append($0) }
        try await session.connect(1, url: "", token: "")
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
            try await session.connect(1, url: "", token: "")
            XCTFail()
        } catch {}
        XCTAssertEqual(first.operations, ["close"])
        try await session.connect(2, url: "", token: "")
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
        let connection = Task { try await session.connect(1, url: "", token: "") }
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
        try await session.connect(7, url: "", token: "")
        try session.install(7, key: key, participant: "local", index: 0)
        try session.activate(7, index: 0)
        first.suspend = true
        let track = Task { try await session.set(7, track: .camera, enabled: true) }
        while first.pending == nil { await Task.yield() }
        await session.disconnect(7)
        do {
            try await session.connect(7, url: "", token: "")
            XCTFail()
        } catch {}
        try await session.connect(8, url: "", token: "")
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
        try await session?.connect(1, url: "", token: "")
        let done = expectation(description: "Disconnect after releasing the session")
        room.disconnected = done
        session = nil
        await fulfillment(of: [done], timeout: 2)
        XCTAssertEqual(room.operations, ["close"])
    }

    func testABI() {
        XCTAssertEqual(federra_calls_self_test(), 0)
    }
}
