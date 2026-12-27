import XCTest
@testable import Federra

final class CallTests: XCTestCase {
    func testRestrictCallNavigation() throws {
        let launch = try XCTUnwrap(URL(string: "http://127.0.0.1:12345/#one"))
        XCTAssertTrue(CallWindow.allows(launch, main: true, launch: launch))
        for raw in ["http://127.0.0.1:54321/#one", "http://localhost:12345/#one",
                    "http://127.0.0.1:12345/#two", "https://call.element.io/room"] {
            XCTAssertFalse(CallWindow.allows(try XCTUnwrap(URL(string: raw)), main: true, launch: launch))
        }
        XCTAssertTrue(CallWindow.allows(try XCTUnwrap(URL(string: "https://call.element.io/room#?a=1")),
                                        main: false, launch: launch))
        for raw in ["http://call.element.io/room", "https://call.element.io.example/room",
                    "https://call.element.io:8443/room", "https://call.element.io/", "https://a@call.element.io/room"] {
            XCTAssertFalse(CallWindow.allows(try XCTUnwrap(URL(string: raw)), main: false, launch: launch))
        }
    }

    func testPushCannotAnswerDifferentProfileOrLaterCall() {
        let call = CallInfo(id: "$a", room: "!room:example.org", phase: .incoming, video: false, seconds: 0)
        let push = PushCall(route: NoticeRoute(room: call.room, tag: "device", event: call.id))
        XCTAssertTrue(push.matches(call, tag: "device"))
        XCTAssertFalse(push.matches(call, tag: "other"))
        var next = call
        next.id = "$b"
        XCTAssertFalse(push.matches(next, tag: "device"))
        next = call
        next.room = "!other:example.org"
        XCTAssertFalse(push.matches(next, tag: "device"))
    }

    func testCallStateAndTimer() {
        let active = CallInfo(id: "test", room: "room", phase: .active, video: true, seconds: 125)
        XCTAssertEqual(active.status, "2:05")
        XCTAssertFalse(CallPhase.reconnecting.finished)
        XCTAssertTrue(CallPhase.untrusted.finished)
        XCTAssertTrue(CallPhase.missed.finished)
    }
}
