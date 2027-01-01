import XCTest
@testable import Federra

final class SpaceNavigationTests: XCTestCase {
    func testOnlyTextSearchGoesToTheSelectedDirectory() {
        var query = SpaceQuery(server: "north.example", text: "  Фотография ")
        XCTAssertEqual(query.request, .searchSpaces(server: "north.example", query: "Фотография", next: nil))
        for address in ["#club:example.org", "!club:example.org", "https://matrix.to/#/!x:y?via=z", "MATRIX:r/club:y", "http:"] {
            query.text = " " + address
            XCTAssertEqual(query.request, .previewSpace(address: address, via: []))
        }
    }

    func testOpeningLinkedChildSkipsTransientPanelsButPreservesTheSearch() {
        let search = SpaceRoute.search("north.example", "Travel")
        var path: [SpaceRoute] = [.home, search, .card("parent"), .panel("parent", .add), .panel("parent", .chooseSub)]
        path.openLinked(.card("child"))
        XCTAssertEqual(path, [.home, search, .card("parent"), .card("child")])
        path.returnToParent("parent")
        XCTAssertEqual(path, [.home, search, .card("parent")])
    }

    func testUncertainCreationReturnsToReadWithoutReopeningForm() {
        let chat = Manage.newChat(parent: "child", access: "restricted")
        var path: [SpaceRoute] = [.home, .card("parent"), .card("child"), .create(chat)]
        path.recoverCreation()
        XCTAssertEqual(path, [.home, .card("parent"), .card("child")])
        path.append(.panel("child", .sub))
        path.append(.create(.newSpace(parent: "child", public: false, topic: "", alias: "")))
        path.recoverCreation()
        XCTAssertEqual(path, [.home, .card("parent"), .card("child")])
        path.append(.create(.newSpace(parent: nil, public: true, topic: "", alias: "")))
        path.recoverCreation()
        XCTAssertEqual(path, [.home])
    }

    func testNativePathReplacesCreationAndReturnsToEachParent() {
        let room = Chat(id: "chat", title: "Встречи", unread: 0, markedUnread: false, mentioned: false, invited: false,
                        encrypted: false, direct: false, favourite: false, archived: false, folders: [], space: false,
                        alerts: .default, topic: nil, preview: nil, latestEvent: nil, latest: 0)
        var path: [SpaceRoute] = [.home, .create(.newSpace(parent: nil, public: false, topic: "", alias: ""))]
        path.enter(.card("parent"))
        path.enter(.card("child"))
        path.enter(.create(.newChat(parent: "child", access: "restricted")))
        path.enter(.chat(room))
        XCTAssertEqual(path, [.home, .card("parent"), .card("child"), .chat(room)])
        path.reconcile(previous: [], current: [])
        XCTAssertEqual(path.last, .chat(room))
        path.reconcile(previous: [room], current: [])
        XCTAssertEqual(path.last, .card("child"))
        path.enter(.card("parent"))
        XCTAssertEqual(path, [.home, .card("parent")])
        path.removeLast()
        XCTAssertEqual(path, [.home])
    }

    func testContinuationKeepsOneListAndDeduplicatesRoomsByID() {
        let query = Manage.searchSpaces(server: "example.org", query: "Club", next: nil)
        let next = Manage.searchSpaces(server: "example.org", query: "Club", next: "cursor")
        let more = Manage.children(id: "parent", next: "cursor")
        func item(_ id: String, _ server: String) -> Manage {
            .spaceItem(id: id, via: [server], isSpace: true, access: "public", membership: "leave", title: "Club", memberCount: 1)
        }
        func page(_ actions: [Manage]) -> Management {
            Management(space: nil, title: "Club", rows: actions.map {
                Choice(member: nil, label: "Club", action: $0, prompt: nil, confirmation: nil)
            })
        }
        let first = item("a", "one.example")
        let second = item("b", "two.example")
        let initial = Manage.children(id: "parent", next: nil)
        for (start, cursor) in [(query, next), (.children(id: "parent", next: nil), more), (.previewSpace(address: "parent", via: []), initial)] {
            var pages = [OrganizationPage(action: start, page: page([first, cursor]), focus: cursor)]
            pages.show(page([item("a", "two.example"), second]), after: cursor)
            XCTAssertEqual(pages.count, 1)
            XCTAssertEqual(pages.first?.action, start)
            XCTAssertEqual(pages.first?.page.rows.map(\.action), [first, second])
        }
        let revised = Manage.searchSpaces(server: "other.example", query: "New", next: nil)
        var pages = [OrganizationPage(action: query, page: page([first]))]
        pages.show(page([second]), after: revised)
        XCTAssertEqual(pages.map(\.action), [revised])
    }

    func testMemberProfileKeepsTransferConfirmationOrOwnerExplanation() {
        func row(_ label: String, _ action: Manage = .info, _ confirmation: String? = nil) -> Choice {
            Choice(member: nil, label: label, action: action, prompt: nil, confirmation: confirmation)
        }
        let details = [row("@user:example.org"), row("Member · Joined")]
        let transfer = row("Transfer", .transferSpace(id: "s", user: "@user:example.org"), "Confirm transfer")
        let owner = row("Creator stays administrator")
        for extra in [transfer, owner] {
            let page = Management(space: nil, title: "User", rows: details + [extra])
            XCTAssertEqual(page.memberManagement, [extra])
        }
    }

    func testLateInvitationCannotNavigateAcrossLockOrAccountSwitch() {
        let account = Session(noHandle: .init())
        let other = Session(noHandle: .init())
        XCTAssertTrue(ChatPicker.canNavigate(from: account, current: account, active: true, locked: false))
        XCTAssertFalse(ChatPicker.canNavigate(from: account, current: other, active: true, locked: false))
        XCTAssertFalse(ChatPicker.canNavigate(from: account, current: account, active: false, locked: false))
        XCTAssertFalse(ChatPicker.canNavigate(from: account, current: account, active: true, locked: true))
    }

    func testLateOpenWaitsForUnlockAndSyncOnlyOnTheOriginalScreen() {
        let session = Session(noHandle: .init())
        let other = Session(noHandle: .init())
        let id = "!child:example.org"
        let open = Manage.open(id: id)
        func result(_ current: Session?, visible: Bool = true, active: Bool = true,
                    locked: Bool = false, ready: Bool = true) -> SpaceChatOpen {
            SpaceChatOpen.resolve(id: id, from: session, current: current, visible: visible,
                                  active: active, locked: locked, ready: ready)
        }
        XCTAssertEqual(result(session, locked: true), .deferred(open))
        XCTAssertEqual(result(session, active: false), .deferred(open))
        XCTAssertEqual(result(session, locked: true, ready: false), .deferred(open))
        XCTAssertEqual(result(session, ready: false), .waiting(open))
        XCTAssertEqual(result(session), .ready)
        XCTAssertEqual(result(other), .discard)
        XCTAssertEqual(result(nil), .discard)
        XCTAssertEqual(result(session, visible: false), .discard)
    }

    func testIncomingMatrixLinksPreserveViaAndEventRouting() throws {
        let route = try XCTUnwrap(NoticeRoute.matrixLink("https://matrix.to/#/%23club:example.org?via=one.example&via=two.example"))
        XCTAssertEqual(route.preview, .previewSpace(address: "#club:example.org", via: ["one.example", "two.example"]))
        let event = try XCTUnwrap(NoticeRoute.matrixLink("https://matrix.to/#/!room:example.org/$event"))
        XCTAssertNil(event.preview)
        XCTAssertEqual(event.event, "$event")
        XCTAssertNil(NoticeRoute.matrixLink("https://example.org/#/!room:example.org"))
    }

    func testCandidateRetryReplacesOnlyTheConfirmedRowAndLeavesNoOldActionOnBack() {
        let initial = Manage.link(id: "parent", child: "child", add: true)
        let info = Choice(member: nil, label: "Access", action: .info, prompt: nil, confirmation: nil)
        let candidate = Choice(member: nil, label: "Club", action: initial, prompt: nil, confirmation: "Add?")
        let other = Choice(member: nil, label: "Other", action: .link(id: "parent", child: "other", add: true),
                           prompt: nil, confirmation: "Add?")
        let list = Management(space: nil, title: "Add", rows: [info, candidate, other])
        for route in [Manage.candidates(id: "parent"), .subspaces(id: "parent")] {
            var pages = [OrganizationPage(action: .spaces, page: Management(space: nil, title: "Spaces", rows: [info])),
                         OrganizationPage(action: route, page: list, focus: initial)]
            var action = initial
            for deadline: UInt64 in [0, 120, 150] {
                let retry = Manage.retryLink(id: "parent", child: "child", retryAt: deadline)
                let row = Choice(member: nil, label: "Retry", action: retry, prompt: nil, confirmation: nil)
                pages.show(Management(space: nil, title: "Club", rows: [row]), after: action)
                XCTAssertEqual(pages.count, 2)
                XCTAssertEqual(pages.last?.action, route)
                var updated = candidate
                updated.action = retry
                XCTAssertEqual(pages.last?.page.rows, [info, updated, other])
                XCTAssertEqual(pages.last?.focus, retry)
                action = retry
            }
            pages.removeLast()
            XCTAssertEqual(pages.last?.action, .spaces)
            XCTAssertFalse(pages.contains { $0.page.rows.contains(candidate) })
        }
    }

    func testRateLimitedLinkPreservesIDsAndUpdatesDeadlineInPlace() {
        var pages: [OrganizationPage] = []
        let now = Date(timeIntervalSince1970: 100)
        var action = Manage.newSpace(parent: "parent", public: false, topic: "", alias: "")
        let initial = Manage.link(id: "parent", child: "child", add: true)
        let row = Choice(member: nil, label: "Retry", action: initial, prompt: nil, confirmation: nil)
        pages.show(Management(space: nil, title: "Club", rows: [row]), after: action)
        action = initial
        for deadline: UInt64 in [0, 110, 130] {
            let link = Manage.retryLink(id: "parent", child: "child", retryAt: deadline)
            let choice = Choice(member: nil, label: "Retry", action: link, prompt: nil, confirmation: nil)
            pages.show(Management(space: nil, title: "Club", rows: [choice]), after: action)
            XCTAssertEqual(pages.count, 1)
            XCTAssertEqual(pages.last?.page.rows.first?.action, link)
            XCTAssertEqual(pages.last?.action, .spaceCard(id: "parent"))
            XCTAssertEqual(link.linkWait(at: now), deadline == 0 ? nil : deadline - 100)
            XCTAssertNil(link.linkWait(at: Date(timeIntervalSince1970: Double(deadline))))
            action = link
        }
    }

    func testPartialCreationOffersOnlyTheExistingLink() {
        let retry = Manage.link(id: "parent", child: "child", add: true)
        let choice = Choice(member: nil, label: "Retry", action: retry, prompt: nil, confirmation: nil)
        let partial = Management(space: nil, title: "Club", rows: [choice])
        for action in [Manage.newChat(parent: "parent", access: "restricted"),
                       .newSpace(parent: "parent", public: false, topic: "", alias: "")] {
            var pages: [OrganizationPage] = []
            pages.show(partial, after: action)
            XCTAssertEqual(pages.last?.page.rows.map(\.action), [retry])
            XCTAssertFalse(choice.action.spaceForm)
            XCTAssertEqual(pages.last?.action, .spaceCard(id: "parent"))
        }
    }

    func testFormsDoNotInterceptPaginationOrPreview() {
        XCTAssertTrue(Manage.searchSpaces(server: "example.org", query: "", next: nil).spaceForm)
        XCTAssertFalse(Manage.searchSpaces(server: "example.org", query: "", next: "cursor").spaceForm)
        XCTAssertTrue(Manage.previewSpace(address: "", via: []).spaceForm)
        XCTAssertFalse(Manage.previewSpace(address: "!a:example.org", via: ["example.org"]).spaceForm)
    }

    func testUnconfirmedWritesRecoverByReading() {
        let via = ["one.example", "two.example"]
        for knock in [true, false] {
            XCTAssertEqual(Manage.spaceJoin(id: "s", via: via, knock: knock).spaceRead,
                           .previewSpace(address: "s", via: via))
        }
        XCTAssertEqual(Manage.newSpace(parent: nil, public: true, topic: "", alias: "one").spaceRead, .spaces)
        XCTAssertEqual(Manage.newChat(parent: "s", access: "restricted").spaceRead, .spaceCard(id: "s"))
        XCTAssertEqual(Manage.link(id: "s", child: "c", add: true).spaceRead, .spaceCard(id: "s"))
        XCTAssertEqual(Manage.publishSpace(id: "s", listed: true).spaceRead, .spaceCard(id: "s"))
    }

    func testBackRestoresServerQueryAndRowAndCardRefreshReplacesPreview() {
        let query = Manage.searchSpaces(server: "remote.example", query: "Club", next: "page")
        let item = Manage.spaceItem(id: "s", via: ["remote.example"], isSpace: true, access: "public", membership: "leave", title: "Club", memberCount: 1)
        var pages = [OrganizationPage(action: query, page: Management(space: nil, title: "Club", rows: []), focus: item)]
        func card(_ state: String) -> Management {
            Management(space: SpaceCard(id: "s", address: "#club:example.org", topic: "", access: "public",
                                        membership: state, link: "", isSpace: true, canEdit: false, canInvite: false,
                                        canPublish: false, syncing: false, listed: nil, via: ["remote.example"], isEmpty: false, memberCount: 0, inviter: nil, role: "", lastAdmin: false),
                       title: "Club", rows: [])
        }
        pages.show(card("leave"), after: item)
        XCTAssertEqual(pages.returningFromChat("child").last?.action,
                       .previewSpace(address: "s", via: ["remote.example"]))
        XCTAssertEqual(pages.returningFromChat("child").first?.focus, item)
        pages.show(card("join"), after: .spaceJoin(id: "s", via: ["remote.example"], knock: false))
        XCTAssertEqual(pages.count, 2)
        let members = Manage.members(id: "s")
        let user = Manage.member(id: "s", user: "@user:example.org")
        let page = Management(space: nil, title: "People", rows: [])
        pages.append(OrganizationPage(action: members, page: page))
        pages.append(OrganizationPage(action: user, page: page))
        let promote = Manage.moderate(id: "s", user: "@user:example.org", operation: .moderator)
        XCTAssertEqual(pages.afterSpaceModeration(promote), members)
        XCTAssertEqual(pages.removeLast().action, .spaceCard(id: "s"))
        XCTAssertEqual(pages.last?.action, query)
        XCTAssertEqual(pages.last?.focus, item)
    }
}
