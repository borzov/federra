import XCTest
@testable import Federra

final class RoomProfileTests: XCTestCase {
    func testMemberSectionsPreserveUserTextAndSortByRole() {
        let members = [
            MemberBadge(name: "А · 100", role: "Member", rank: 0, state: nil, invited: false),
            MemberBadge(name: "Б", role: "Admin", rank: 100, state: nil, invited: false),
            MemberBadge(name: "В", role: "Member", rank: 0, state: nil, invited: false)
        ]
        XCTAssertEqual(MemberBadge.orderedRoles(members), ["Admin", "Member"])
        XCTAssertEqual(members.first?.name, "А · 100")
    }

    private let options = RoomOptions(server: "example.org", local: ["#main:example.org", "#new:example.org"],
                                      main: "#main:example.org", public: ["#alt:other.org"], listed: false,
                                      encrypted: false, access: "restricted", accessRules: ["invite", "restricted", "public"],
                                      canChooseSpaces: true, allowedSpaces: ["!old:other.org"],
                                      history: "joined", historyRules: ["joined", "shared"],
                                      canAddress: true, canEncrypt: true, canAccess: true, canHistory: true)

    func testProtectedChangesAndSpaceRemoval() {
        for change in [RoomChange.enableEncryption, .history(visibility: "world_readable"),
                       .access(rule: "public"), .space(id: "!old:other.org", allowed: false),
                       .removeLocal(address: "#new:example.org")] {
            XCTAssertFalse(roomChangeWarning(options: options, change: change, title: "Demo")?.isEmpty ?? true)
        }
        XCTAssertNil(roomChangeWarning(options: options, change: .addLocal(address: "new"), title: "Demo"))
        XCTAssertEqual(options.spaceIDs(in: []), ["!old:other.org"])
    }

    func testPublishedAddressesCannotBeRemovedAsLocal() {
        XCTAssertEqual(options.published, ["#main:example.org", "#alt:other.org"])
        XCTAssertEqual(options.unpublished, ["#new:example.org"])
    }

    func testMatrixLinksOpenOnlyJoinedRoomIDs() throws {
        let hash = "Fk_A8UUEIPZlnjZT-puCTmPMPukw-Y5emVrvx-jK7HU"
        let url = "https://matrix.to/#/%21" + hash
        let rich = roomLinks(in: "Комната " + url)
        XCTAssertEqual(rich.runs.compactMap { $0.link?.absoluteString }, [url])
        XCTAssertEqual(linkedRoom(link: url), "!" + hash)
        let id = "!room:example.org"
        let link = try XCTUnwrap(matrixToUrl(id: id))
        XCTAssertEqual(linkedRoom(link: link), id)
        XCTAssertNil(linkedRoom(link: "https://matrix.to.example/#/!room:example.org"))
        XCTAssertEqual(linkedEvent(link: link + "/$event"), "$event")
        XCTAssertEqual(matrixToUrl(id: "#dev:example.org"), "https://matrix.to/#/%23dev:example.org")
    }
}
