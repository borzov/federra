import AppKit
import XCTest
@testable import CallMedia

@MainActor
final class BridgeTests: XCTestCase {
    func testWindowRoutesOnlyLiveCommands() async throws {
        _ = NSApplication.shared
        let room = FakeRoom()
        var events = [Int32]()
        let bridge = DesktopCall(id: 41, room: room) { events.append($0) }
        let config = try JSONDecoder().decode(DesktopCall.Config.self, from: Data("""
        {"url":"wss://localhost","participant":"local","room":"room","title":"Test","connecting":"Connecting","microphone":"Mic","camera":"Camera","share":"Share","stopShare":"Stop sharing","shareFailed":"Unavailable","cancel":"Cancel","end":"End","devices":"Devices","output":"Output","system":"Default","video":false,"reconnecting":"Reconnecting"}
        """.utf8))
        try await bridge.start(config, token: "fixture")
        let window = try XCTUnwrap(bridge.session.window)
        XCTAssertEqual(events, [1])
        XCTAssertFalse(window.microphone.isEnabled)
        try bridge.key(participant: "local", index: 0, material: Data(count: 32))
        XCTAssertFalse(window.microphone.isEnabled)
        try bridge.roster(Data(#"{"remote":"Alice","third":"Bob"}"#.utf8))
        XCTAssertTrue(window.stage.names["third"] == "Bob")
        XCTAssertThrowsError(try bridge.key(participant: "absent", index: 0, material: Data(count: 32)))
        try bridge.key(participant: "remote", index: 0, material: Data(count: 32))
        try await bridge.publish()
        XCTAssertEqual(room.operations, ["local:0", "remote:0", "active:0", "track"])
        XCTAssertTrue(window.microphone.isEnabled)
        window.sharing(.active, title: "Local source")
        XCTAssertTrue(window.status.stringValue.contains("Local source"))
        window.sharing(.stopping)
        XCTAssertEqual(events.last, 13)
        window.sharing(.idle)
        XCTAssertEqual(events.last, 14)
        XCTAssertFalse(window.status.stringValue.contains("Local source"))
        try await bridge.command(8, data: Data(), secret: Data())
        XCTAssertEqual(window.shareState, .idle)
        window.chat.performClick(nil)
        XCTAssertFalse(window.window.isMiniaturized)
        XCTAssertEqual(events.last, 15)
        try bridge.key(participant: "third", index: 0, material: Data(count: 32))
        XCTAssertEqual(room.operations.last, "third:0")
        try bridge.key(participant: "local", index: 255, material: Data(count: 32))
        window.stage.pin("third")
        XCTAssertEqual(window.stage.pinned, "third")
        try bridge.remove("third")
        try bridge.roster(Data(#"{"remote":"Alice","third":"Bob"}"#.utf8))
        XCTAssertNil(window.stage.pinned)
        try bridge.key(participant: "local", index: 0, material: Data(count: 32))
        XCTAssertEqual(room.operations.suffix(5), ["local:255", "active:255", "remove third", "local:0", "active:0"])
        room.fail = true
        window.camera.performClick(nil)
        for _ in 0..<100 where events.last != 6 { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(events.last, 6)
        XCTAssertTrue(window.window.isVisible)
        XCTAssertTrue(window.microphone.isEnabled)
        room.fail = false
        window.camera.performClick(nil)
        for _ in 0..<100 where events.last != 10 { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(events.last, 10)
        window.camera.performClick(nil)
        for _ in 0..<100 where events.last != 11 { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(events.last, 11)
        window.window.performClose(nil)
        XCTAssertThrowsError(try bridge.key(participant: "local", index: 1, material: Data(count: 32)))
        XCTAssertEqual(events.last, 4)
        XCTAssertFalse(window.window.isVisible)
    }
}
