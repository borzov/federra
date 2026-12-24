import XCTest
@testable import Federra

final class RoomFilterTests: XCTestCase {
    @MainActor
    func testOrderedRoomIDs() {
        let rooms = ["A","B","C","D","E"].map { id in
            Chat(id: id, title: "Чат", unread: id == "B" ? 1 : 0, mentioned: false, invited: id == "E",
                 encrypted: true, direct: id == "A", favourite: ["B","C"].contains(id),
                 archived: id == "C", folders: [], space: ["D","E"].contains(id),
                 alerts: .default, topic: nil, preview: nil, latest: 0)
        }
        for (index, expected) in ["ABE","A","BE","B","B","ABE"].enumerated() {
            XCTAssertEqual(Inbox.visibleRooms(rooms, filter: index, search: "").map(\.id).joined(), expected)
        }
        XCTAssertEqual(Inbox.visibleRooms(rooms, filter: 0, search: " ЧАТ ").map(\.id).joined(), "ABE")
        XCTAssertFalse(roomTitleMatches(title: "ёж", query: "еж"))
        XCTAssertTrue(roomTitleMatches(title: "Café", query: "Cafe\u{301}"))
        XCTAssertFalse(submissionMatches(sent: "text", target: "old", current: "text", selected: "new"))
        let sample = Array(repeating: rooms, count: 200).flatMap { $0 }
        let start = Date()
        for _ in 0..<100 {
            XCTAssertEqual(Inbox.visibleRooms(sample, filter: 0, search: "").count, 600)
        }
        print("filter-1000-ms", Date().timeIntervalSince(start) * 10)
    }
}
