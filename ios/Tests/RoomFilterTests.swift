import XCTest
@testable import Federra

final class RoomFilterTests: XCTestCase {
    func testChatStampUsesCalendarDaysAcrossMidnightAndDST() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try XCTUnwrap(TimeZone(identifier: "America/New_York"))
        let now = try XCTUnwrap(calendar.date(from: DateComponents(year: 2026, month: 3, day: 9, minute: 1)))
        func stamp(_ hours: Int) -> ChatStamp {
            .style(for: now.addingTimeInterval(Double(hours) * 3600), now: now, calendar: calendar)
        }
        XCTAssertEqual(stamp(0), .time)
        XCTAssertEqual(stamp(-1), .yesterday)
        XCTAssertEqual(stamp(-24), .weekday)
        XCTAssertEqual(stamp(-144), .date)
        XCTAssertEqual(stamp(-8760), .fullDate)
        XCTAssertEqual(stamp(24), .date)
    }

    private var sampleRooms: [Chat] {
        ["A","B","C","D","E"].map { id in
            Chat(id: id, title: "Чат", unread: id == "B" ? 1 : 0, markedUnread: false, mentioned: false, invited: id == "E",
                 encrypted: true, direct: id == "A", favourite: ["B","C"].contains(id),
                 archived: id == "C", folders: [], space: ["D","E"].contains(id),
                 alerts: .default, topic: nil, preview: nil, latestEvent: nil, latest: 0)
        }
    }

    func testSwitchRestoresOnlyJoinedChatsInTheSelectedProfile() {
        let saved = AccountLocation(tab: .standard(0), room: "A")
        XCTAssertEqual(saved.chat(in: sampleRooms)?.id, "A")
        XCTAssertNil(saved.chat(in: Array(sampleRooms.dropFirst())))
        for id in ["D", "E"] {
            XCTAssertNil(AccountLocation(tab: .standard(0), room: id).chat(in: sampleRooms))
        }
    }

    func testNewChatMatchesRoomIDAndTitleWithoutJoiningOrOpeningSpaces() {
        XCTAssertEqual(ChatPicker.rooms(sampleRooms, matching: "чат").map(\.id), ["A", "B", "C"])
        XCTAssertEqual(ChatPicker.rooms(sampleRooms, matching: " b ").map(\.id), ["B"])
        XCTAssertEqual(ChatPicker.rooms(sampleRooms, matching: "").map(\.id), ["A", "B"])
        XCTAssertTrue(ChatPicker.requiresJoin("#room:server"))
        XCTAssertTrue(ChatPicker.requiresJoin(" !room:server "))
        XCTAssertFalse(ChatPicker.requiresJoin("https://matrix.to/#/!room:server"))
        XCTAssertFalse(ChatPicker.requiresJoin("@anna:server"))
    }

    func testContactChoiceUsesFullIDsAndKeepsManualEntries() {
        let a = InviteContact(id: "@a:test", name: "Анна", room: "!a:test", recent: true)
        let b = InviteContact(id: "@b:test", name: "Анна", room: "!b:test", recent: false)
        XCTAssertEqual(ChatPicker.contacts([a, b], matching: "АНН"), [a, b])
        XCTAssertEqual(ChatPicker.contacts([a, b], matching: "@b"), [b])
        var picked = ChatPicker()
        picked.toggle(a)
        picked.toggle(b)
        XCTAssertEqual(picked.address("@a:test, @c:test"), "@a:test,@b:test,@c:test")
        picked.toggle(a)
        XCTAssertEqual(picked.address(""), "@b:test")
    }

    func testActivityKeepsUnknownContactsInTheirOriginalOrder() {
        let contacts = ["a", "b", "c", "d"].map { InviteContact(id: $0, name: $0, room: "", recent: false) }
        let sorted = ChatPicker.byActivity(contacts, [
            "b": ContactActivity(online: false, lastActive: 500),
            "d": ContactActivity(online: true, lastActive: nil)
        ])
        XCTAssertEqual(sorted.map(\.id), ["d", "b", "a", "c"])
    }

    func testOrderedRoomIDs() {
        let rooms = sampleRooms
        for (index, expected) in ["ABE","A","BE","B","B","ABE"].enumerated() {
            XCTAssertEqual(ChatListFilter(tab: .standard(index)).visibleRooms(rooms).map(\.id).joined(), expected)
        }
        XCTAssertEqual(ChatListFilter(search: " ЧАТ ").visibleRooms(rooms).map(\.id).joined(), "ABE")
    }

    func testManualMarkDoesNotReplaceUnreadCount() {
        var rooms = sampleRooms
        rooms[0].markedUnread = true
        let unread = ChatListFilter(tab: .standard(3))
        XCTAssertEqual(unread.visibleRooms(rooms).map(\.id), ["A", "B"])
        rooms[0].markedUnread = false
        XCTAssertEqual(unread.visibleRooms(rooms).map(\.id), ["B"])
        rooms[1].markedUnread = true
        XCTAssertEqual(unread.visibleRooms(rooms).map(\.id), ["B"])
        rooms[1].markedUnread = false
        XCTAssertEqual(unread.visibleRooms(rooms).map(\.id), ["B"])
    }

    func testFoldersAndAccountReset() {
        var rooms = sampleRooms
        rooms[0].folders = ["Работа", "Дом"]
        rooms[1].folders = ["Работа"]
        rooms[2].folders = ["Архив", "Работа"]
        rooms[3].folders = ["Клуб", "Работа"]
        rooms[4].folders = ["Спорт", "Работа"]
        XCTAssertEqual(ChatListFilter.folders(in: rooms), ["Дом", "Работа"])
        var selected = ChatListFilter(tab: .folder("Работа"), search: " ЧАТ ")
        XCTAssertEqual(selected.visibleRooms(rooms).map(\.id), ["A", "B"])
        selected.tab.validate(folders: ["Работа"])
        XCTAssertEqual(selected.tab, .folder("Работа"))
        selected.tab.validate(folders: ["Дом"])
        XCTAssertEqual(selected.tab, .standard(0))
        selected.tab = .folder("Дом")
        selected.search = "нет"
        XCTAssertTrue(selected.visibleRooms(rooms).isEmpty)
        selected.reset()
        XCTAssertEqual(selected.visibleRooms(rooms).map(\.id), ["A", "B", "E"])
    }

    func testMatchingAndFilterCost() {
        let rooms = sampleRooms
        XCTAssertFalse(roomTitleMatches(title: "ёж", query: "еж"))
        XCTAssertTrue(roomTitleMatches(title: "Café", query: "Cafe\u{301}"))
        XCTAssertFalse(submissionMatches(sent: "text", target: "old", current: "text", selected: "new"))
        let sample = Array(repeating: rooms, count: 200).flatMap { $0 }
        let start = Date()
        for _ in 0..<100 {
            XCTAssertEqual(ChatListFilter().visibleRooms(sample).count, 600)
        }
        print("filter-1000-ms", Date().timeIntervalSince(start) * 10)
    }
}
