import SwiftUI
import XCTest
@testable import Federra

private final class PreviewFeed: SyncFeed, @unchecked Sendable {
    override func contactActivity(users: [String]) -> [String: ContactActivity] {
        guard let first = users.first else { return [:] }
        return [first: ContactActivity(online: true, lastActive: nil)]
    }
}

private final class PreviewAccount: Session, @unchecked Sendable {
    override func syncFeed() -> SyncFeed { PreviewFeed(noHandle: .init()) }
    override func roomTrust(roomId: String) throws -> RoomTrust {
        RoomTrust(shield: .incomplete, unsignedUsers: [], detail: "Проверены не все устройства")
    }
    override func groupPermissions(id: String) throws -> GroupPermissions {
        GroupPermissions(name: true, avatar: true, topic: true)
    }
    override func mentionOptions(id: String, query: String) throws -> [MentionOption] {
        ["Анна Лебедева", "Илья Орлов", "Лиза Ветрова", "Вера Ким", "Павел Дроздов", "Денис Морозов",
         "Ольга Иванова", "Андрей Левин", "Соня Белова", "Алексей Вишневский"].enumerated()
            .map { MentionOption(id: "@user\($0.offset):example.org", name: $0.element) }
    }
    override func typingUsers(roomId: String) -> [String] { [] }
    override func blockedUserIds() -> [String] { [] }
    override func avatarRevision(roomId: String) -> UInt64 { 0 }
    override func portrait(room: String, user: String?, request: Transfer) throws -> Data {
        let index: Int
        switch user {
        case "a": index = 0
        case "b": index = 1
        case nil: index = room == "!direct:example.org" ? 0 : 11
        default: index = Int(user?.dropFirst(5).prefix(1) ?? "") ?? 0
        }
        guard let url = Bundle(for: Self.self).url(forResource: "portrait\(index)", withExtension: "jpg") else {
            throw ChatError.Attachment
        }
        return try Data(contentsOf: url)
    }
}

private final class PreviewHistory: Timeline, @unchecked Sendable {
    let earlier = XCTestExpectation(description: "Load another page when the conversation does not fill the screen")
    var direct = false
    override func galleryPage(before: String?, filter: GalleryFilter?) throws -> [Post] { [] }
    override func loadAnchored(older: Bool, anchor: String?) throws -> History {
        if older { earlier.fulfill() }
        let posts: [Post] = ((older ? 0 : 10)...12).map { index in
            let timestamp = UInt64(1_790_000_000_000 + index * 60_000)
            let sender = direct || index % 3 == 0 ? "a" : "b"
            let text = ["Отлично, договорились!", "Как насчёт субботы? Предлагаю встретиться в 11 у входа.", "Подходит!"][index % 3]
            return Post(protection: .plain, undecrypted: false, id: String(index), sender: sender,
                 body: text,
                 mine: index % 3 == 2, seen: false, readers: [], readerCount: 0, pinned: false, edited: false, reactions: [],
                 editable: false, forwardable: false, media: nil, durationMs: nil, coordinates: nil,
                 filename: nil, fileSize: nil, timestamp: timestamp,
                 replyTo: index == 12 ? "10" : nil, threadRoot: nil, threadReplies: 0, threadUnread: 0,
                 mentionsMe: false, spans: [], poll: nil)
        }
        let people = RoomPeople(readers: [], names: ["a": "Анна", "b": "Игорь"], joined: direct ? 2 : 12, directPeer: direct ? "a" : nil, online: 3,
                                trust: RoomTrust(shield: .incomplete, unsignedUsers: [], detail: "Test"), sendHelp: nil)
        return History(people: people, posts: posts, firstUnread: nil, pending: [], hasOlder: !older, canPin: false,
                       pinCount: 0, pinnedIds: [], pinnedPosts: [], pinnedRemote: [])
    }
}

final class ConversationPresentationTests: XCTestCase {
    func testCountHandlesRussianTeensAndSingular() {
        XCTAssertEqual(RoomCounts.label(1, language: "ru"), "1 участник")
        XCTAssertEqual(RoomCounts.label(12, language: "ru"), "12 участников")
        XCTAssertEqual(RoomCounts.label(23, language: "ru"), "23 участника")
        XCTAssertNotNil(UIImage(named: "ChatPattern"))
    }

    @MainActor
    func testReviewScreens() async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true }
        func capture(_ name: String, _ view: some View) async throws {
            let root = view.environment(DraftWrites()).environmentObject(Calls()).environmentObject(AppLock())
                .environmentObject(VoicePlayback()).environment(\.locale, Locale(identifier: "ru_RU"))
            window.rootViewController = UIHostingController(rootView: root)
            window.overrideUserInterfaceStyle = .light
            window.isHidden = false
            try await Task.sleep(for: .milliseconds(700))
            let image = UIGraphicsImageRenderer(bounds: window.bounds).image { _ in
                window.drawHierarchy(in: window.bounds, afterScreenUpdates: true)
            }
            let attachment = XCTAttachment(image: image)
            attachment.name = name
            attachment.lifetime = .keepAlways
            add(attachment)
        }

        let session = PreviewAccount(noHandle: .init())
        let history = PreviewHistory(noHandle: .init())
        let page = try history.loadAnchored(older: false, anchor: nil)
        var chat = Chat(id: "!group:example.org", title: "Горный клуб", unread: 0, markedUnread: false, mentioned: false,
                        invited: false, encrypted: true, direct: false, favourite: false, archived: false,
                        folders: [], space: false, alerts: .default, topic: "Планы на выходные, маршруты и фотографии из наших походов.",
                        preview: nil, latestEvent: nil, latest: 0)
        try await capture("Room", ChatProfile(session: session, room: chat, rooms: [chat], online: true,
                                              people: page.people, openChat: { _ in }, timeline: history))
        try await capture("Mention", MentionPicker(session: session, room: chat.id, online: true,
                                                   source: "@", text: .constant("@")))
        var item = try XCTUnwrap(page.posts.first)
        item.body = "Давайте в восемь у причала?"
        item.forwardable = true
        func preview(_ chat: Chat, _ history: PreviewHistory) -> some View {
            NavigationStack {
                Conversation(notifications: Notifications(), privacy: ChatPrivacy(tag: nil), foreground: false,
                             activeRoom: .constant(chat), session: session, room: chat, rooms: [chat], online: true,
                             revision: 1, organization: .constant(nil), draft: .constant(Draft()), timeline: history)
            }
        }
        try await capture("Actions", preview(chat, PreviewHistory(noHandle: .init())).overlay {
            MessageActions(post: item, author: "Лиза Ветрова", canPin: true, sending: false, editing: false,
                           informed: false, close: {}, choose: { _ in }, react: { _ in })
        })
        history.direct = true
        chat.direct = true
        chat.id = "!direct:example.org"
        chat.title = "Анна Лебедева"
        try await capture("DM", preview(chat, history))
        try await capture("Style", NavigationStack { AppearanceSettings() })
    }

    @MainActor
    func testShortConversationRequestsHistoryOnScreen() async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let room = Chat(id: "group", title: "Клуб путешествий по северным озёрам и отдалённым горным районам",
                        unread: 0, markedUnread: false, mentioned: false, invited: false, encrypted: true, direct: false,
                        favourite: false, archived: false, folders: [], space: false, alerts: .default,
                        topic: nil, preview: nil, latestEvent: nil, latest: 0)
        let history = PreviewHistory(noHandle: .init())
        let conversation = Conversation(notifications: Notifications(), privacy: ChatPrivacy(tag: nil),
                                        foreground: false, activeRoom: .constant(room), session: PreviewAccount(noHandle: .init()),
                                        room: room, rooms: [room], online: true, revision: 1, organization: .constant(nil),
                                        draft: .constant(Draft()), timeline: history)
        let root = NavigationStack {
            conversation.toolbar { ToolbarItem(placement: .topBarLeading) { Image(systemName: "chevron.left") } }
        }.environment(DraftWrites()).environmentObject(Calls()).environmentObject(AppLock()).environmentObject(VoicePlayback())
        let controller = UIHostingController(rootView: root)
        window.rootViewController = controller
        window.isHidden = false
        defer { window.isHidden = true }
        await fulfillment(of: [history.earlier], timeout: 5)
        try await Task.sleep(for: .milliseconds(600))
        let screenshot = UIGraphicsImageRenderer(bounds: window.bounds).image { _ in
            window.drawHierarchy(in: window.bounds, afterScreenUpdates: true)
        }
        let attachment = XCTAttachment(image: screenshot)
        attachment.name = "Group"
        attachment.lifetime = .keepAlways
        add(attachment)

        controller.traitOverrides.preferredContentSizeCategory = .extraExtraExtraLarge
        window.overrideUserInterfaceStyle = .dark
        window.frame.size.width = 320
        window.rootViewController?.view.frame = window.bounds
        try await Task.sleep(for: .milliseconds(350))
        let narrow = UIGraphicsImageRenderer(bounds: window.bounds).image { _ in
            window.drawHierarchy(in: window.bounds, afterScreenUpdates: true)
        }
        let second = XCTAttachment(image: narrow)
        second.name = "Narrow"
        second.lifetime = .keepAlways
        add(second)
    }
}
