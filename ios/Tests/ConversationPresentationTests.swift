import SwiftUI
import XCTest
@testable import Federra

private final class PreviewFeed: SyncFeed, @unchecked Sendable {
    override func contactActivity(users: [String]) -> [String: ContactActivity] {
        let now = UInt64(Date().timeIntervalSince1970 * 1000)
        var activity: [String: ContactActivity] = [:]
        for (i, user) in users.prefix(7).enumerated() {
            activity[user] = ContactActivity(online: i == 0, lastActive: i == 0 ? nil : now - UInt64(i * i * 720_000))
        }
        return activity
    }
}

private class PreviewAccount: Session, @unchecked Sendable {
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
    override func chatContacts() throws -> [InviteContact] {
        try mentionOptions(id: "", query: "").map { InviteContact(id: $0.id, name: $0.name, room: "group", recent: true) }
    }
    override func userVerified(userId: String) -> Bool? { false }
    override func myProfile(request: Transfer) throws -> ProfilePhoto {
        ProfilePhoto(name: "Анна Лебедева", photo: try portrait(room: "group", user: "a", request: request))
    }
    override func manage(action: Manage, input: String) throws -> Management {
        func row(_ label: String, _ action: Manage = .info) -> Choice {
            Choice(member: nil, label: label, action: action, prompt: nil, confirmation: nil)
        }
        if case .spaceCard(let id) = action {
            let card = SpaceCard(id: id, address: "#hiking:example.org", topic: "Маршруты, встречи и фото из походов",
                                 access: "public", membership: "join", link: "https://matrix.to/#/#hiking:example.org",
                                 isSpace: true, canEdit: true, canInvite: true, canPublish: true, syncing: false,
                                 listed: false, via: ["example.org"], isEmpty: false, memberCount: 0, inviter: nil, role: "", lastAdmin: false)
            return Management(space: card, title: "Горный клуб", rows: [
                row("Планы на выходные", .spaceItem(id: "!plans:example.org", via: card.via, isSpace: false,
                                                     access: "restricted", membership: "join", title: "Планы на выходные", memberCount: 1)),
                row("Создать чат", .newChat(parent: id, access: "invite")),
                row("Добавить существующий", .candidates(id: id)),
                row("Подпространство", .subspaces(id: id)),
                row("Участники и роли", .members(id: id))
            ])
        }
        if action == .profile {
            return Management(space: nil, title: "Мой профиль", rows: [
                row(deviceLabel()), row("Анна Лебедева"), row("Имя", .renameProfile),
                row("Фото", .avatar), row("Заблокированные пользователи", .blockedUsers)
            ])
        }
        if case .member(let id, let user) = action {
            return Management(space: nil, title: "Илья Орлов", rows: [
                row(user), row("Участник · 0 · В комнате"), row("Написать", .direct(user: user)),
                row("Заблокировать", .block(user: user, blocked: true)), row("Пожаловаться", .reportUser(user: user)),
                row("Модератор", .moderate(id: id, user: user, operation: .moderator)),
                row("Исключить из группы", .moderate(id: id, user: user, operation: .kick))
            ])
        }
        let rows = try chatContacts().enumerated().map { i, contact in
            let badge = MemberBadge(name: contact.name, role: i < 2 ? "Администратор" : "Участник",
                                    rank: i < 2 ? 50 : 0, state: nil, invited: false)
            return Choice(member: badge, label: contact.name, action: .member(id: "group", user: contact.id),
                          prompt: nil, confirmation: nil)
        }
        return Management(space: nil, title: "Участники", rows: rows)
    }
    override func deviceLabel() -> String { "@anna:example.org" }
    override func devices() throws -> [DeviceInfo] {
        [DeviceInfo(id: "TEST1", name: "iPhone 17 Pro Max", current: true, verified: true, lastSeen: nil, ip: nil),
         DeviceInfo(id: "TEST2", name: "MacBook Pro", current: false, verified: false, lastSeen: nil, ip: nil)]
    }
    override func accountSlot() -> String { "0" }
    override func accountProfiles() throws -> [AccountSummary] {
        [AccountSummary(slot: "0", user: "@anna:example.org", device: "TEST1", name: "anna", unread: 0, muted: false, expired: false)]
    }
    override func cacheUsage() throws -> CacheUsage {
        CacheUsage(images: 184_000_000, video: 57_000_000, audio: 38_000_000, files: 26_000_000)
    }
    override func inspectEvent(roomId: String, eventId: String) throws -> EventInspection {
        EventInspection(eventId: eventId, roomId: roomId, versions: [], sourceJson: "{}")
    }
    override func fetchPinnedPosts(id: String) throws -> PinnedPosts {
        let page = try PreviewHistory(noHandle: .init()).loadAnchored(older: false, anchor: nil)
        return PinnedPosts(posts: page.posts, incomplete: false)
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

@MainActor @Observable
private final class SpaceTestNavigation {
    var path: [SpaceRoute] = [.home]
}

// A retained navigation destination need not receive another onAppear after a pop.
private struct SpaceScreenMarker: UIViewRepresentable {
    final class Marker: UIView { var route: SpaceRoute? }
    let route: SpaceRoute

    func makeUIView(context: Context) -> Marker { Marker() }
    func updateUIView(_ view: Marker, context: Context) { view.route = route }

    @MainActor static func visible(in view: UIView, window: UIWindow) -> SpaceRoute? {
        guard view.window === window, !view.isHidden, view.alpha > 0 else { return nil }
        if let marker = view as? Marker, window.bounds.intersects(marker.convert(marker.bounds, to: window)) {
            return marker.route
        }
        for child in view.subviews.reversed() {
            if let route = visible(in: child, window: window) { return route }
        }
        return nil
    }
}

private final class SpaceSamples: PreviewAccount, @unchecked Sendable {
    func photo(_ name: String) throws -> Data {
        let url = try XCTUnwrap(Bundle(for: Self.self).url(forResource: name, withExtension: "jpg"))
        return try Data(contentsOf: url)
    }

    override func spaceInfo(id: String) -> SpaceInfo? {
        let sizes: [String: UInt64] = ["club": 128, "member": 129, "hikes": 35, "studio": 9, "reading": 54, "empty": 1]
        return SpaceInfo(access: id == "studio" ? "invite" : "public", memberCount: id == "studio" && viewingHidden ? 10 : sizes[id] ?? 0,
                         hasAvatar: ["club", "member", "hikes", "camp", "photo", "offline", "limited"].contains(id))
    }

    override func spaceCover(id: String) throws -> Data { try photo(["photo": "lake", "camp": "camp", "hikes": "pine"][id] ?? "peak") }
    override func portrait(room: String, user: String?, request: Transfer) throws -> Data {
        if let user, let image = ["@lev:example.org": "32", "@ira:example.org": "65", "@lisa:example.org": "28",
                                  "@anna:example.org": "44", "@mila:example.org": "68"][user] { return try photo(image) }
        guard spaceInfo(id: room)?.hasAvatar == true else { throw ChatError.Attachment }
        return try spaceCover(id: room)
    }

    static let ira = MemberBadge(name: "Ирина Ланская", role: "Редактор", rank: 50, state: nil, invited: false)
    static let transfer = Choice(member: nil, label: "Передать управление", action: .transferSpace(id: "club", user: "@ira:example.org"),
                                 prompt: nil, confirmation: "Новым владельцем станет Ирина Ланская. У вас останутся права редактора.")
    override func spaceInviter(id: String) -> String? { id == "camp" ? Self.ira.name : nil }
    override func roomAccess(id: String) -> String? {
        switch id {
        case "studio", "spare": "invite"
        case "ideas": "restricted"
        default: "public"
        }
    }
    override func inviteContacts(target: String) throws -> [InviteContact] {
        [InviteContact(id: "@lev:example.org", name: "Лев Зорин", room: target, recent: true),
         InviteContact(id: "@lisa:example.org", name: "Лиза Волкова", room: target, recent: true)]
    }

    private func sample(_ action: Manage) throws -> Management {
        var page = Management(space: nil, title: "", rows: [])
        func add(_ action: Manage, _ label: String, badge: MemberBadge? = nil, confirm: String? = nil) {
            page.rows.append(Choice(member: badge, label: label, action: action, prompt: nil, confirmation: confirm))
        }
        func item(_ id: String, _ title: String, _ count: UInt64, _ access: String = "public") {
            add(.spaceItem(id: id, via: ["example.org"], isSpace: count > 0, access: access, membership: "leave",
                           title: title, memberCount: count), title)
        }
        switch action {
        case .publishSpace: throw ChatError.SpaceDirectoryDenied
        case .searchSpaces(let server, let query, _):
            if server == "old.example" { add(.spaceFiltered, "Сервер может показать не все результаты.") }
            else if server == "north.example" {
                item("travel", "Путешествия по Исландии и северной Европе с подробным описанием маршрута", 412)
            } else if query.isEmpty {
                item("club", "Горный клуб", 128)
                item("reading", "Книжный клуб", 54)
                item("photo", "Школа фотографии", 243)
                item("bike", "Велогород", 85, "knock")
            }
        case .candidates(let id), .subspaces(let id):
            let keys = action == .subspaces(id: id) ? ["studio", "reading"] : ["ideas", "books", "spare", "meetup"]
            for key in keys { add(.link(id: id, child: key, add: true), key, confirm: "Добавить?") }
        case .members(let id):
            add(.invite(id: id), "Пригласить")
            for (user, badge) in [("anna", MemberBadge(name: "Анна Белова · Вы", role: "Владелец", rank: 100, state: nil, invited: false)),
                                  ("ira", Self.ira), ("mila", MemberBadge(name: "Мила Левина", role: "Участник", rank: 0, state: nil, invited: false))] {
                add(.member(id: id, user: "@\(user):example.org"), badge.name, badge: badge)
            }
        case .member(let id, let user):
            add(.info, user)
            add(.info, "Редактор")
            add(.moderate(id: id, user: user, operation: .participant), "Участник")
            add(.moderate(id: id, user: user, operation: .moderator), "Редактор")
            page.rows.append(Self.transfer)
        case .previewSpace(let address, _):

            if address == "denied" {
                page.space = SpaceCard(id: address, address: "", topic: "", access: "invite", membership: "leave",
                                       link: "", isSpace: true, canEdit: false, canInvite: false, canPublish: false,
                                       syncing: false, listed: nil, via: [], isEmpty: false, memberCount: 0,
                                       inviter: nil, role: "", lastAdmin: false)
                return page
            }
            let id = address.contains("mountains") ? "club" : address == "requested" ? "bike" : address
            let name: String, topic: String, access: String, count: UInt64
            switch id {
            case "photo":
                name = "Школа фотографии"; topic = "Фотопрогулки, разборы снимков и плёночные камеры."
                access = "public"; count = 243
                item("walk", "Фотопрогулки", 0, "restricted")
                item("lab", "Тёмная комната", 0)
                item("team", "Кураторы", 0, "invite")
            case "bike":
                name = "Велогород"; topic = "Городские заезды по вечерам. Заявки проверяет организатор."
                access = "knock"; count = 85
            case "camp":
                name = "Летний лагерь"; topic = "Координация поездки и дежурства."
                access = "invite"; count = 17
                item("kitchen", "Походная кухня", 0, "restricted")
            case "travel":
                name = "Путешествия"; topic = "Поездки по Исландии и северной Европе."
                access = "public"; count = 412
            case "walk":
                name = "Фотопрогулки"; topic = ""; access = "restricted"; count = 0
            default:
                name = "Горный клуб"; topic = ""; access = "public"; count = 128
            }
            let membership = id == "camp" ? "invite" : address == "requested" ? "knock" : "leave"
            page.title = name
            page.space = SpaceCard(id: id, address: id, topic: topic, access: access, membership: membership,
                                   link: "https://matrix.to/#/#\(id):example.org", isSpace: id != "walk",
                                   canEdit: false, canInvite: false, canPublish: false, syncing: false, listed: nil,
                                   via: ["example.org"], isEmpty: false, memberCount: count, inviter: spaceInviter(id: id),
                                   role: "", lastAdmin: false)
            add(.spaceJoin(id: id, via: ["example.org"], knock: id == "bike"),
                id == "bike" ? "Подать заявку" : id == "walk" ? "Вступить в чат" : "Вступить в пространство")
        default: throw ChatError.Address
        }
        return page
    }

    var created = false
    var viewingHidden = false
    let initialRead = XCTestExpectation(description: "Created space opened by ID")
    let returnRead = XCTestExpectation(description: "Parent reloaded after creating a chat")
    override func manage(action: Manage, input: String) throws -> Management {
        guard case .spaceCard(let id) = action else { return try sample(action) }
        if id == "limited" { throw ChatError.SpaceRateLimited(seconds: 5) }
        if id == "offline" || id == "owner" || id == "unlisted" {
            var parent = try manage(action: .spaceCard(id: "club"), input: "")
            parent.space?.id = id
            if id == "offline" {
                parent.rows.removeAll { $0.action.spaceItemID != nil }
                parent.rows.append(Choice(member: nil, label: "Сервер недоступен. Повторите попытку",
                                          action: .children(id: id, next: nil), prompt: nil, confirmation: nil))
            } else if id == "unlisted" {
                parent.title = "Клуб путешествий"
                parent.space?.listed = false
            }
            else { parent.space?.lastAdmin = true }
            return parent
        }
        if id == "photo" || id == "camp" {
            var joined = try sample(.previewSpace(address: id, via: []))
            joined.space?.membership = "join"
            joined.space?.memberCount += 1
            joined.rows.removeLast()
            joined.rows.append(Choice(member: nil, label: "Участники", action: .members(id: id), prompt: nil, confirmation: nil))
            return joined
        }
        let owner = id == "club" || id == "empty"
        let info = try XCTUnwrap(spaceInfo(id: id))
        let title = id == "studio" ? "Дизайн-студия" : ["empty", "sync"].contains(id) ? "Клуб путешествий" : "Горный клуб"
        let topic = id == "studio" ? "Референсы и обсуждение макетов." : ["empty", "sync"].contains(id) ? "Ищем компанию для новых поездок." :
            "Планируем походы, делимся маршрутами и собираем группы на выходные."
        let card = SpaceCard(id: id, address: "#mountains:example.org", topic: topic, access: info.access,
                             membership: "join", link: "https://matrix.to/#/#mountains:example.org", isSpace: true,
                             canEdit: owner, canInvite: owner, canPublish: owner, syncing: id == "sync", listed: id != "empty",
                             via: ["example.org"], isEmpty: id == "empty" && !created,
                             memberCount: info.memberCount, inviter: nil, role: owner ? "Администратор" : "Участник", lastAdmin: false)
        var rows: [Choice] = []
        func add(_ action: Manage, _ name: String) {
            rows.append(Choice(member: nil, label: name, action: action, prompt: nil, confirmation: nil))
        }
        func child(_ key: String, _ name: String, _ access: String, _ joined: Bool) {
            add(.spaceItem(id: key, via: card.via, isSpace: key == "hikes", access: access,
                           membership: joined ? "join" : "leave", title: name, memberCount: key == "hikes" ? 35 : 1), name)
        }
        add(.members(id: id), "Участники")
        if owner {
            add(.invite(id: id), "Пригласить")
            add(.publishSpace(id: id, listed: id == "empty"), "Каталог")
            add(.newChat(parent: id, access: "restricted"), "Создать чат")
            add(.candidates(id: id), "Добавить существующий")
            add(.subspaces(id: id), "Подпространство")
        }
        if id == "club" {
            add(.rename(id: id), "Название")
            add(.spaceTopic(id: id), "Описание")
            for key in ["news", "lobby", "gear", "hikes"] { add(.link(id: id, child: key, add: false), key) }
        }
        if id == "club" || id == "member" {
            child("news", "Объявления", "restricted", owner)
            child("lobby", "Общий чат", "public", owner)
            child("gear", "Снаряжение", "restricted", false)
            child("hikes", "Походы выходного дня", "public", owner)
        }
        if id == "empty" && !created { initialRead.fulfill() }
        if id == "empty" && created {
            child("meeting", "Встречи", "restricted", true)
            returnRead.fulfill()
        }
        if id == "long" {
            for index in 0..<40 { child("chat-\(index)", "Чат \(index)", "public", true) }
        }
        return Management(space: card, title: title, rows: rows)
    }
}

private final class PreviewTransfer: Transfer, @unchecked Sendable {
    override func cancel() {}
    override func previewTile(session: Session, id: String, eventId: String) throws -> Data {
        let key = eventId.hasPrefix("lake") ? eventId : id.contains("direct") ? "lake13" : "lake10"
        return try Data(contentsOf: XCTUnwrap(Bundle(for: Self.self).url(forResource: key, withExtension: "jpg")))
    }
}

private final class PreviewHistory: Timeline, @unchecked Sendable {
    let earlier = XCTestExpectation(description: "Load another page when the conversation does not fill the screen")
    var direct = false
    var failPeople = false
    var empty = false
    var walk = false
    override func galleryPage(before: String?, filter: GalleryFilter?) throws -> [Post] {
        guard filter == .visual else { return [] }
        let page = try loadAnchored(older: false, anchor: nil)
        return [10, 13, 15].map { index in
            var photo = page.posts[0]
            if index == 15 { photo.timestamp -= 86_400_000 }
            photo.id = "lake\(index)"
            photo.media = .photo
            photo.filename = "\(index).jpg"
            return photo
        }
    }

    override func loadAnchored(older: Bool, anchor: String?) throws -> History {
        if failPeople { throw ChatError.Storage }
        if older { earlier.fulfill() }
        let lines: [(String, String, Int)] = direct ? [
            ("a", "Я в субботу собираюсь за город. Ты как?", 20), ("me", "Хочу с вами! Куда едем?", 22),
            ("a", "Решили выбраться к озеру и немного пройтись.", 25), ("a", "Вот что нашла", 26),
            ("me", "Как там красиво. Это далеко?", 29), ("a", "Около часа на машине. Могу тебя забрать.", 34),
            ("me", "Договорились, спасибо!", 35), ("a", "Тогда до завтра 👋", 39)
        ] : [
            ("b", "У кого осталась карта тропы?", 12), ("@user2:example.org", "Скинула в закреплённые, там же координаты домика.", 13),
            ("me", "Спасибо! В этот раз пойдём вдоль берега.", 15), ("a", "Ребята, во сколько выходим завтра?", 24),
            ("b", "Предлагаю в восемь. Хочется успеть до жары.", 26), ("a", "Здесь устроим привал 🌿", 31),
            ("me", "Я за! Возьму с собой кофе ☕️", 35), ("@user2:example.org", "Давайте в восемь у причала?", 38),
            ("a", "Отлично, я буду там!", 41)
        ]
        let morning = Calendar.current.startOfDay(for: Date()).timeIntervalSince1970 + (direct ? 8 : 9) * 3600
        let posts: [Post] = lines.indices.suffix(older ? lines.count : 3).map { index in
            let (sender, text, minute) = lines[index]
            let photo = index == (direct ? 3 : 5)
            let reactions = photo && !direct ? [Reaction(key: "❤️", count: 3, mine: false)] : []
            return Post(system: nil, protection: index >= lines.count - 3 ? .insecureSource : .plain, undecrypted: false, id: String(index), sender: sender,
                 body: text, mine: sender == "me", seen: true, readers: [], readerCount: 0, activityCount: 0, pinned: false,
                 edited: false, reactions: reactions, editable: false, forwardable: true, media: photo ? .photo : nil,
                 durationMs: nil, coordinates: nil, filename: photo ? "lake.jpg" : nil, fileSize: nil,
                 timestamp: UInt64(morning + Double(minute * 60)) * 1000,
                 replyTo: index == lines.count - 2 ? (direct ? "5" : "4") : nil, threadRoot: nil, threadReplies: 0,
                 threadUnread: 0, mentionsMe: false, spans: [], poll: nil)
        }
        if walk {
            var post = posts[0]
            post.sender = "@ira:example.org"
            post.mine = false
            post.body = "Встречаемся на рассвете у озера"
            post.protection = .verified
            post.timestamp = UInt64(Calendar.current.startOfDay(for: Date()).timeIntervalSince1970 + 10 * 3600 + 42 * 60) * 1000
            let people = RoomPeople(readers: [], activity: [], names: [post.sender: "Ирина Ланская"], joined: 2,
                                    directPeer: nil, online: 1, trust: RoomTrust(shield: .verified, unsignedUsers: [], detail: ""), sendHelp: nil)
            return History(people: people, posts: [post], firstUnread: nil, callEnd: nil, pending: [], hasOlder: false, canPin: false,
                           pinCount: 0, pinnedIds: [], pinnedPosts: [], pinnedRemote: [])
        }
        let people = RoomPeople(readers: [], activity: [], names: empty ? [:] : ["a": "Анна Лебедева", "b": "Илья Орлов", "@user2:example.org": "Лиза Ветрова"],
                                joined: empty ? 1 : direct ? 2 : 12, directPeer: direct ? "a" : nil, online: empty ? 1 : 3,
                                trust: RoomTrust(shield: empty ? .unencrypted : .incomplete, unsignedUsers: [], detail: "Test"), sendHelp: nil)
        return History(people: people, posts: empty ? [] : posts, firstUnread: nil, callEnd: nil, pending: [], hasOlder: !empty && !older, canPin: false,
                       pinCount: 0, pinnedIds: [], pinnedPosts: [], pinnedRemote: [])
    }
}

final class ConversationPresentationTests: XCTestCase {
    @MainActor
    func testStartupFitsCompactScreenWithReducedMotion() {
        XCTAssertNotNil(Raven.artwork)
        for reduce in [false, true] {
            let content = OpeningChats(reduceMotion: reduce)
                .environment(\.dynamicTypeSize, .accessibility3)
            let host = UIHostingController(rootView: content)
            let available = CGSize(width: 320, height: 480)
            let size = host.sizeThatFits(in: available)
            XCTAssertEqual(size.width, available.width, accuracy: 1)
            XCTAssertEqual(size.height, available.height, accuracy: 1)
        }
    }

    func testCountHandlesRussianTeensAndSingular() {
        XCTAssertEqual(RoomCounts.label(1, language: "ru"), "1 участник")
        XCTAssertEqual(RoomCounts.label(12, language: "ru"), "12 участников")
        XCTAssertEqual(RoomCounts.label(23, language: "ru"), "23 участника")
        XCTAssertNotNil(UIImage(named: "ChatPattern"))
    }

    @MainActor
    func testSettingsOpenRecoveryAfterDeferringAndRelaunchingWithoutAChat() async throws {
        func secureField(in view: UIView) -> UITextField? {
            if let field = view as? UITextField, field.isSecureTextEntry { return field }
            for child in view.subviews {
                if let field = secureField(in: child) { return field }
            }
            return nil
        }
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let previous = scene.keyWindow
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true; previous?.makeKey() }
        let session = PreviewAccount(noHandle: .init())
        let relaunched = PreviewAccount(noHandle: .init())
        let prompt = BackupView(session: session, restoring: true, prompting: true)
        let encryption = KeySettings(session: session).encryption
        XCTAssertFalse(encryption.restoring)
        XCTAssertFalse(encryption.prompting)
        let settings = encryption.recovery
        let reopened = KeySettings(session: relaunched).encryption.recovery
        XCTAssertFalse(settings.prompting)
        XCTAssertFalse(reopened.prompting)
        XCTAssertTrue(reopened.session === relaunched)
        for recovery in [prompt, settings, reopened] {
            let host = UIHostingController(rootView: NavigationStack { recovery })
            window.rootViewController = host
            window.makeKeyAndVisible()
            window.layoutIfNeeded()
            for _ in 0..<20 {
                if secureField(in: host.view) != nil { break }
                try await Task.sleep(for: .milliseconds(50))
            }
            let input = try XCTUnwrap(secureField(in: host.view))
            XCTAssertEqual(input.text ?? "", "")
            XCTAssertTrue(input.becomeFirstResponder())
            input.insertText("fixture")
            XCTAssertEqual(input.text, "fixture")
            input.resignFirstResponder()
            window.rootViewController = nil
        }
    }

    @MainActor
    func testMentionFromActiveEditorReleasesKeyboard() async throws {
        struct Field: View {
            @State var draft = Draft()
            @State var focused = false
            let session: Session

            var body: some View {
                ComposerField(mentions: MentionRoom(session: session, room: "group", online: true),
                              draft: $draft, focused: $focused, placeholder: "Message")
            }
        }
        func editor(in view: UIView) -> UITextView? {
            if let field = view as? UITextView { return field }
            for child in view.subviews {
                if let field = editor(in: child) { return field }
            }
            return nil
        }

        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let previous = scene.keyWindow
        let window = UIWindow(windowScene: scene)
        let host = UIHostingController(rootView: Field(session: PreviewAccount(noHandle: .init())))
        window.rootViewController = host
        window.makeKeyAndVisible()
        defer { window.isHidden = true; previous?.makeKey() }
        window.layoutIfNeeded()
        let field = try XCTUnwrap(editor(in: host.view))
        XCTAssertTrue(field.becomeFirstResponder())
        field.insertText("@")
        for _ in 0..<40 {
            if host.presentedViewController != nil && !field.isFirstResponder { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        XCTAssertNotNil(host.presentedViewController)
        XCTAssertFalse(field.isFirstResponder)
        XCTAssertEqual(field.text, "@")
        host.dismiss(animated: false)
    }

    @MainActor
    func testKeyBadgeFitsTimestampHeight() throws {
        let history = try PreviewHistory(noHandle: .init()).loadAnchored(older: false, anchor: nil)
        let session = PreviewAccount(noHandle: .init())
        func height(_ post: Post) -> CGFloat {
            let status = MessageStatus(session: session, room: "group", post: post, date: Date(), people: nil)
            return UIHostingController(rootView: status).sizeThatFits(in: CGSize(width: 300, height: 100)).height
        }
        for var post in history.posts {
            XCTAssertEqual(post.protection, .insecureSource)
            let withInfo = height(post)
            post.protection = .verified
            XCTAssertEqual(withInfo, height(post), accuracy: 0.5)
        }
    }

    @MainActor
    func testSpacesStageOne() async throws { try await exerciseSpaces(secondStage: false) }

    @MainActor
    func testSpacesStageTwo() async throws { try await exerciseSpaces(secondStage: true) }

    @MainActor
    private func exerciseSpaces(secondStage: Bool) async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let previous = scene.keyWindow
        defer { window.isHidden = true; previous?.makeKey() }
        window.overrideUserInterfaceStyle = .light
        let session = SpaceSamples(noHandle: .init())
        let profile = ProfilePhoto(name: "Анна Белова", photo: try session.photo("44"))
        func room(_ id: String, _ name: String, space: Bool = true, preview: String? = nil) -> Chat {
            Chat(id: id, title: name, unread: 0, markedUnread: false, mentioned: false, invited: id == "camp",
                 encrypted: id == "walk", direct: false, favourite: false, archived: false, folders: [], space: space,
                 alerts: .default, topic: nil, preview: preview, latestEvent: nil, latest: 0)
        }
        let meeting = room("meeting", "Встречи", space: false)
        var rooms = [room("club", "Горный клуб"), room("hikes", "Походы выходного дня"), room("studio", "Дизайн-студия"),
                     room("reading", "Книжный клуб"), room("camp", "Летний лагерь"),
                     room("news", "Объявления", space: false, preview: "Встреча в субботу у вокзала в 08:30"),
                     room("lobby", "Общий чат", space: false, preview: "Кто идёт на перевал в выходные?"), meeting]
        if secondStage {
            rooms += [room("ideas", "Идеи", space: false), room("books", "Что читаем", space: false),
                      room("spare", "Поездка в Карелию", space: false), room("meetup", "Городские встречи", space: false)]
        }
        var limited = room("limited", "Горный клуб")
        limited.topic = "Планируем походы, делимся маршрутами и собираем группы на выходные."
        let history = PreviewHistory(noHandle: .init())
        history.empty = true
        history.walk = secondStage
        @Bindable var navigation = SpaceTestNavigation()
        let view = NavigationStack(path: $navigation.path) {
            Color.clear.navigationTitle("Чаты").navigationDestination(for: SpaceRoute.self) { target in
                Group {
                    if case .chat(let chat, let created) = target {
                        Conversation(notifications: Notifications(), privacy: ChatPrivacy(tag: nil), foreground: false,
                                     activeRoom: .constant(chat), session: session, room: chat, rooms: rooms, online: true,
                                     revision: 1, organization: .constant(nil), draft: .constant(Draft()), timeline: history, newlyCreated: created)
                    } else {
                        SpacesScreen(session: session, route: target, path: $navigation.path,
                                     rooms: target == .card("limited") ? [limited] : target == .card("member") ? [] : rooms, profile: profile, active: true,
                                     account: {}, manage: { _ in XCTFail("Unexpected management action") })
                    }
                }
                .background { SpaceScreenMarker(route: target).allowsHitTesting(false) }
                .id(target)
            }
        }.environment(DraftWrites()).environmentObject(Calls()).environmentObject(AppLock()).environmentObject(VoicePlayback())
            .environment(\.mediaTransfer, PreviewTransfer(noHandle: .init())).environment(\.locale, Locale(identifier: "ru_RU"))
        let host = UIHostingController(rootView: view)
        window.rootViewController = host
        window.makeKeyAndVisible()
        var bounds = CGRect(x: 0, y: 0, width: 390, height: 844)
        window.frame = bounds
        let format = UIGraphicsImageRendererFormat()
        format.scale = 2
        var renderer = UIGraphicsImageRenderer(bounds: bounds, format: format)
        var frame = 0
        func capture(_ name: String?, record: Bool = true) async throws {
            // Only the fixture window is recorded, never the simulator desktop or keyboard.
            if record {
                for _ in 0..<14 {
                    try await Task.sleep(for: .milliseconds(55))
                    let image = renderer.image { _ in window.drawHierarchy(in: bounds, afterScreenUpdates: false) }
                    let attachment = XCTAttachment(image: image, quality: .medium)
                    attachment.name = String(format: "frame-%04d", frame)
                    attachment.lifetime = .keepAlways
                    add(attachment)
                    frame += 1
                }
            } else { try await Task.sleep(for: .milliseconds(750)) }
            for _ in 0..<20 {
                if SpaceScreenMarker.visible(in: host.view, window: window) == navigation.path.last { break }
                try await Task.sleep(for: .milliseconds(50))
            }
            let visible = try XCTUnwrap(SpaceScreenMarker.visible(in: host.view, window: window), name ?? "frame-\(frame)")
            XCTAssertEqual(visible, navigation.path.last)
            guard let name else { return }
            let image = renderer.image { _ in
                XCTAssertTrue(window.drawHierarchy(in: bounds, afterScreenUpdates: true))
            }
            XCTAssertEqual(window.bounds.size, bounds.size)
            let attachment = XCTAttachment(image: image)
            attachment.name = "ios-" + name
            attachment.lifetime = .keepAlways
            add(attachment)
        }
        func enter(_ route: SpaceRoute) { withAnimation { navigation.path.enter(route) } }
        func back() { withAnimation { _ = navigation.path.popLast() } }
        try await Task.sleep(for: .milliseconds(400))
        if secondStage {
            let chat = Manage.newChat(parent: "club", access: "restricted")
            func panel(_ item: SpacePanel) { enter(.panel("club", item)) }
            func preview(_ key: String) { enter(.preview(.previewSpace(address: key, via: ["example.org"]))) }
            func replaceTop(_ destination: SpaceRoute) {
                // A pop followed by a separately animated push can overlap in UIKit.
                withAnimation { navigation.path[navigation.path.count - 1] = destination }
            }
            func search(_ text: String = "", server: String = "example.org") {
                if case .search = navigation.path.last { replaceTop(.search(server, text)) }
                else { enter(.search(server, text)) }
            }
            search()
            try await capture("search")
            search("Полярные станции")
            try await capture("nothing")
            search(server: "old.example")
            try await capture("old")
            search("Путешествия", server: "north.example")
            try await capture("north")
            preview("travel")
            try await capture("travel")
            back()
            try await capture("back-search")
            XCTAssertEqual(navigation.path.last, .search("north.example", "Путешествия"))
            func searchField(_ view: UIView) -> UITextField? {
                if let field = view as? UITextField, field.window === window { return field }
                return view.subviews.lazy.compactMap(searchField).first
            }
            XCTAssertEqual(searchField(host.view)?.text, "Путешествия")
            search("https://matrix.to/#/#mountains:example.org")
            try await capture("link")
            search()
            try await capture(nil)
            preview("photo")
            try await capture("photo")
            replaceTop(.card("photo"))
            try await capture("joined")
            preview("walk")
            try await capture("walk")
            replaceTop(.chat(room("walk", "Фотопрогулки", space: false)))
            try await capture("chat-walk")
            back()
            try await capture("back-photo")
            back()
            try await capture(nil)
            preview("bike")
            try await capture("bike")
            replaceTop(.preview(.previewSpace(address: "requested", via: ["example.org"])))
            try await capture("requested")
            back()
            try await capture(nil)
            back()
            try await capture(nil)
            enter(.invites)
            try await capture("invites")
            preview("camp")
            try await capture("invite")
            replaceTop(.card("camp"))
            try await capture("accepted")
            withAnimation { navigation.path = [.home] }
            try await capture(nil)
            enter(.card("club"))
            try await capture("home")
            panel(.add)
            try await capture("add")
            panel(.existing(chat))
            try await capture("existing")
            back()
            try await capture("back-add")
            panel(.sub)
            try await capture("sub")
            panel(.chooseSub)
            try await capture("chooseSub")
            enter(.create(.newSpace(parent: "club", public: false, topic: "", alias: "")))
            try await capture("newsub")
            withAnimation { navigation.path.returnToParent("club") }
            try await capture(nil)
            panel(.manage)
            try await capture("manage")
            for (item, name) in [(SpacePanel.edit, "edit"), (.publish, "publish"), (.share, "share")] {
                panel(item)
                try await capture(name)
                if item == .publish {
                    replaceTop(.panel("unlisted", .publish))
                    try await capture("unlisted")
                    func findToggle(_ view: UIView) -> UISwitch? {
                        if let control = view as? UISwitch, control.window === window { return control }
                        return view.subviews.lazy.compactMap(findToggle).first
                    }
                    if let toggle = findToggle(host.view) {
                        toggle.setOn(true, animated: true)
                        toggle.sendActions(for: .valueChanged)
                        try await capture("rejected")
                    }
                }
                back()
                try await capture(nil)
            }
            panel(.links)
            try await capture("links")
            panel(.unlink("news", "Объявления"))
            try await capture("unlink")
            back()
            try await capture("cancel-unlink")
            back()
            try await capture(nil)
            panel(.invite)
            try await capture("contacts")
            back()
            try await capture(nil)
            panel(.members)
            try await capture("members")
            panel(.person("@ira:example.org", SpaceSamples.ira))
            try await capture("person")
            panel(.transfer(SpaceSamples.transfer))
            try await capture("transfer")
            back()
            try await capture("cancel-transfer")
            withAnimation { navigation.path = [.home] }
            try await capture(nil)
            enter(.card("studio"))
            try await capture(nil)
            enter(.panel("studio", .leave))
            try await capture("leave")
            back()
            try await capture("cancel-leave")
            back()
            try await capture(nil)
            enter(.card("offline"))
            try await capture("offline")
            back()
            try await capture(nil)
            enter(.panel("owner", .leave))
            try await capture("ownerLeave")
            back()
            try await capture(nil)
            enter(.card("limited"))
            try await capture("limited")
            back()
            try await capture(nil)
            preview("denied")
            try await capture("denied")
            back()
            try await capture(nil)
            enter(.card("sync"))
            try await capture("sync")
            back()
            try await capture(nil)
            enter(.card("club"))
            try await capture(nil)
            let retry = Choice(member: nil, label: "Создано, но не добавлено. Повторить привязку",
                               action: .link(id: "club", child: "meeting", add: true), prompt: nil, confirmation: nil)
            panel(.repair(retry, "Встречи", false))
            try await capture("linkFail")
            withAnimation { navigation.path = [.home] }
            try await capture(nil, record: false)
            window.overrideUserInterfaceStyle = .dark
            window.frame.size.width = 320
            host.traitOverrides.preferredContentSizeCategory = .extraExtraExtraLarge
            bounds.size.width = 320
            renderer = UIGraphicsImageRenderer(bounds: bounds, format: format)
            search("Путешествия", server: "north.example")
            try await capture("narrow", record: false)
            return
        }
        try await capture("list")
        enter(.card("club"))
        try await capture("home")
        back()
        try await capture(nil)
        enter(.create(.newSpace(parent: nil, public: false, topic: "", alias: "")))
        try await capture("create")
        enter(.create(.newSpace(parent: nil, public: true, topic: "", alias: "")))
        try await capture("open")
        enter(.card("empty"))
        try await capture("empty")
        await fulfillment(of: [session.initialRead], timeout: 2)
        enter(.create(.newChat(parent: "empty", access: "restricted")))
        try await capture("newchat")
        enter(.chat(meeting, created: true))
        try await capture("chat")
        session.created = true
        back()
        XCTAssertEqual(navigation.path, [.home, .card("empty")])
        try await capture("return")
        await fulfillment(of: [session.returnRead], timeout: 2)
        back()
        try await capture(nil)
        XCTAssertEqual(navigation.path, [.home])

        enter(.card("member"))
        try await capture("member", record: false)
        session.viewingHidden = true
        enter(.card("studio"))
        try await capture("hidden", record: false)

        func longList(_ view: UIView) -> UIScrollView? {
            if let scroll = view as? UIScrollView, scroll.contentSize.height > 2000 { return scroll }
            return view.subviews.lazy.compactMap(longList).first
        }
        enter(.card("long"))
        try await capture(nil, record: false)
        let scroll = try XCTUnwrap(longList(host.view))
        scroll.contentOffset.y = 831
        try await Task.sleep(for: .milliseconds(200))
        enter(.chat(meeting))
        try await capture(nil, record: false)
        back()
        try await capture(nil, record: false)
        let restored = try XCTUnwrap(longList(host.view))
        XCTAssertEqual(restored.contentOffset.y, 831, accuracy: 1)
    }

    @MainActor
    func testReviewScreens() async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true }
        func capture(_ name: String, _ view: some View) async throws {
            let root = view.environment(DraftWrites()).environmentObject(Calls()).environmentObject(AppLock())
                .environmentObject(VoicePlayback())
                .environment(\.mediaTransfer, PreviewTransfer(noHandle: .init())).environment(\.locale, Locale(identifier: "ru_RU"))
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
        try await capture("Media", MediaGallery(session: session, room: chat.id, timeline: history))
        try await capture("Mention", MentionPicker(session: session, room: chat.id, online: true,
                                                   source: "@", text: .constant("@")))
        try await capture("Profile", OrganizationView(session: session, start: .profile, openChat: { _ in }, accounts: {}))
        let space = OrganizationView(session: session, start: .spaceCard(id: "!club:example.org"), openChat: { _ in })
        try await capture("Space", space)
        try await capture("SpaceLarge", space.dynamicTypeSize(.xxxLarge))
        try await capture("Role", OrganizationView(session: session, start: .member(id: chat.id, user: "@user1:example.org"),
                                                   openChat: { _ in }))
        try await capture("Members", OrganizationView(session: session, start: .members(id: chat.id), openChat: { _ in }))
        try await capture("New", StartChat(session: session, invitation: nil, rooms: [chat], online: true,
                                            revision: 1, completed: { _, _, _ in }))
        try await capture("Poll", PollForm(session: session, room: chat.id))
        var invitation = chat
        invitation.invited = true
        try await capture("Invite", StartChat(session: session, invitation: invitation, rooms: [], online: true,
                                               revision: 1, completed: { _, _, _ in }))
        try await capture("Global", HistorySearchView(account: ActiveAccount(), session: session, rooms: [chat],
                                                       filters: SearchFilters(), open: { _ in }))
        try await capture("Emoji", NavigationStack {
            EmojiGrid(choose: { _ in }).navigationTitle("Вставить эмодзи").navigationBarTitleDisplayMode(.inline)
        })
        var item = try XCTUnwrap(page.posts[1])
        try await capture("Forward", ForwardView(session: session, source: "source", batch: MessageBatch(posts: [item], selected: [item.id]),
                                                 queued: { _ in }, rooms: [chat]))
        try await capture("History", ArchiveView(hit: ArchiveHit(posts: page.posts, target: item.id), timeline: history, session: session, room: chat.id, title: chat.title, people: page.people))
        var read = page.people
        read.readers = try session.chatContacts().prefix(4).map(\.id)
        for contact in try session.chatContacts() { read.names[contact.id] = contact.name }
        var own = page.posts[0]
        own.readerCount = 4
        try await capture("Read", ReaderList(session: session, room: chat.id, post: own, people: read))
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
        try await capture("Group", preview(chat, PreviewHistory(noHandle: .init())))
        history.direct = true
        chat.direct = true
        chat.id = "!direct:example.org"
        chat.title = "Анна Лебедева"
        try await capture("Contact", ChatProfile(session: session, room: chat, rooms: [chat], online: true,
                                                 people: nil, openChat: { _ in }, timeline: history))
        let missing = PreviewHistory(noHandle: .init())
        missing.failPeople = true
        try await capture("Unavailable", ChatProfile(session: session, room: chat, rooms: [chat], online: true,
                                                     people: nil, openChat: { _ in }, timeline: missing))
        try await capture("DM", preview(chat, history))
        let photo = try session.portrait(room: "group", user: "a", request: Transfer())
        try await capture("Accounts", AccountPicker(session: session, photos: ["0": ProfilePhoto(name: "Анна Лебедева", photo: photo)], choose: { _ in }))
        try await capture("Attach", AttachmentOptions(canBrowseRoom: true, selected: { _ in }, photos: { _ in },
                                                      file: {}, poll: {}, location: {}, gallery: {}, paste: { _ in }, next: .constant(nil)))
        try await capture("Details", MessageDetails(session: session, room: chat.id, post: item, revision: 0, people: page.people, rooms: [chat]))
        try await capture("Pinned", NavigationStack { RoomPins(session: session, timeline: history, room: chat.id) })
        try await capture("Devices", NavigationStack { DevicesView(session: session) })
        try await capture("RecoveryPrompt", NavigationStack { BackupView(session: session, restoring: true, prompting: true) })
        try await capture("KeySettings", NavigationStack { Form { KeySettings(session: session) }.groupedScreen() })
        try await capture("Backup", NavigationStack { KeySettings(session: session).encryption })
        try await capture("Restore", NavigationStack { BackupView(session: session, restoring: true) })
        try await capture("Keys", NavigationStack { KeyFileView(session: session) })
        try await capture("Privacy", NavigationStack { PrivacySettings(session: session, privacy: ChatPrivacy(tag: nil)) })
        try await capture("Storage", NavigationStack { StorageSettings(session: session) })
        try await capture("Delete", NavigationStack { AccountDeletion(session: session, busy: .constant(false), completed: { _ in }) })
        try await capture("Style", NavigationStack { AppearanceSettings() })
    }

    @MainActor
    func testChatViewportKeepsTheTailAboveTheEditorAndHistoryInPlace() async throws {
        struct ChatFixture: View {
            let count: Int
            var editorHeight: CGFloat
            @State var bottom: String?
            var body: some View {
                VStack(spacing: 0) {
                    ScrollViewReader { reader in
                        ChatScrollView(reader: reader, bottom: $bottom, last: String(count - 1)) {
                            LazyVStack(spacing: 0) {
                                ForEach(0..<count, id: \.self) { index in
                                    Text(String(index)).frame(height: 64).id(String(index))
                                }
                            }.scrollTargetLayout()
                        }
                    }
                    Color.gray.frame(height: editorHeight)
                }
            }
        }
        func scrollView(_ view: UIView) -> UIScrollView? {
            if let scroll = view as? UIScrollView { return scroll }
            return view.subviews.lazy.compactMap { scrollView($0) }.first
        }

        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true }
        for count in [6, 80] {
            let host = UIHostingController(rootView: ChatFixture(count: count, editorHeight: 48))
            window.rootViewController = host
            window.isHidden = false
            try await Task.sleep(for: .milliseconds(250))
            let scroll = try XCTUnwrap(scrollView(host.view))
            let height = scroll.bounds.height
            for editor in [48, height - 210, height - 150, 48] {
                host.rootView.editorHeight = editor
                try await Task.sleep(for: .milliseconds(200))
                XCTAssertEqual(scroll.bounds.height, height - (editor - 48), accuracy: 1)
                XCTAssertLessThanOrEqual(scroll.contentSize.height - scroll.contentOffset.y, scroll.bounds.height + 1)
            }
            if count == 80 {
                scroll.contentOffset.y = 1207
                try await Task.sleep(for: .milliseconds(200))
                for editor in [height - 210, height - 150, 48] {
                    host.rootView.editorHeight = editor
                    try await Task.sleep(for: .milliseconds(200))
                    XCTAssertEqual(scroll.contentOffset.y, 1207, accuracy: 1)
                }
            }
        }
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
                .environment(\.mediaTransfer, PreviewTransfer(noHandle: .init()))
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
        attachment.name = "Long"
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
