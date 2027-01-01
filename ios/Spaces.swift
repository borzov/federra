import SwiftUI

enum SpaceRoute: Hashable {
    case home, invites, card(String), create(Manage), chat(Chat, created: Bool = false)

    var title: LocalizedStringKey {
        switch self {
        case .home: "Пространства"
        case .invites: "Приглашения"
        case .card: "Пространство"
        case .create(.newChat): "Новый чат"
        case .create: "Новое пространство"
        case .chat: "Чаты"
        }
    }
}

extension Array where Element == SpaceRoute {
    mutating func enter(_ route: SpaceRoute) {
        if case .create = last { removeLast() }
        if let i = firstIndex(of: route) { removeSubrange(i...) }
        append(route)
    }

    mutating func recoverCreation() {
        guard case .create(let action) = last else { return }
        if case .spaceCard(let id) = action.spaceRead {
            enter(.card(id))
        } else {
            self = [.home]
        }
    }

    mutating func reconcile(previous: [Chat], current: [Chat]) {
        guard !isEmpty else { return }
        for (index, route) in enumerated() {
            let id: String
            switch route {
            case .chat(let room, _): id = room.id
            case .card(let space): id = space
            default: continue
            }
            // Creation may finish before the first snapshot containing the room.
            if previous.contains(where: { $0.id == id && !$0.invited }),
               !current.contains(where: { $0.id == id && !$0.invited }) {
                removeSubrange(index...)
                return
            }
        }
    }
}

private extension Manage {
    var spaceItemID: String? {
        guard case .spaceItem(let id, _, _, _, _, _, _) = self else { return nil }
        return id
    }
}

private struct SpaceArt: View {
    let session: Session
    let id: String
    let space: Bool
    var style: (symbol: String, color: Color) {
        let styles: [(String, Color)] = space
            ? [("safari", .indigo), ("paintpalette", Color(red: 0.51, green: 0.32, blue: 0.88)), ("leaf", .green), ("book", .orange)]
            : [("dot.radiowaves.left.and.right", .orange), ("bubble.left.and.bubble.right", .blue), ("backpack", .teal)]
        let hash = id.utf8.reduce(UInt(5381)) { ($0 &* 33) ^ UInt($1) }
        return styles[Int(hash % UInt(styles.count))]
    }
    let load: Bool
    var cover = false
    @State private var image: UIImage?

    var body: some View {
        ZStack {
            LinearGradient(colors: [cover && style.color == .indigo ? .blue.opacity(0.6) : style.color.opacity(0.7), style.color],
                           startPoint: .topLeading, endPoint: .bottomTrailing)
            if !cover { Image(systemName: style.symbol).font(.system(size: 21)).foregroundStyle(.white) }
        }
        .overlay {
            if let image {
                GeometryReader { proxy in
                    Image(uiImage: image).resizable().scaledToFill()
                        .frame(width: proxy.size.width, height: proxy.size.height).clipped()
                }
            }
        }
        .accessibilityHidden(true)
        .task(id: load ? id : nil) {
            image = nil
            guard load else { return }
            let result = await loadPortrait { [session, id, cover] request in
                let data = try cover ? session.spaceCover(id: id) : session.portrait(room: id, user: nil, request: request)
                guard let photo = UIImage(data: data)?.preparingForDisplay() else { throw ChatError.Attachment }
                return photo
            }
            if !Task.isCancelled { image = result }
        }
    }
}

private struct SpaceRow: View {
    let session: Session
    let id: String
    let name: String
    let detail: String
    var art: Bool
    var locked = false
    var join: LocalizedStringKey?
    var space = false
    var compact = false

    var body: some View {
        let size: CGFloat = compact ? 44 : 48
        HStack(spacing: 11) {
            SpaceArt(session: session, id: id, space: space, load: art)
                .frame(width: size, height: size).clipShape(Circle())
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: name).font(.callout.weight(.semibold)).foregroundStyle(.primary).lineLimit(2)
                if !detail.isEmpty { Text(verbatim: detail).font(.footnote).foregroundStyle(.secondary).lineLimit(1) }
            }
            Spacer(minLength: 0)
            if locked { Image(systemName: "lock").foregroundStyle(.secondary).accessibilityLabel("Приватное") }
            if let join {
                Text(join).font(.caption.bold()).foregroundStyle(.blue).padding(7).background(.blue.opacity(0.1), in: Capsule())
            } else if compact {
                Image(systemName: "chevron.right").font(.caption.bold()).foregroundStyle(.tertiary)
            }
        }.frame(minHeight: compact ? 64 : 68).contentShape(Rectangle())
    }
}

struct SpacesScreen: View {
    let session: Session
    let route: SpaceRoute
    @Binding var path: [SpaceRoute]
    let rooms: [Chat]
    let profile: ProfilePhoto?
    let active: Bool
    let account: () -> Void
    let manage: (OrganizationSelection) -> Void
    @Environment(\.locale) private var locale
    @State private var page: Management?
    @State private var busy = false
    @State private var error: String?
    @State private var showAdd = false
    @State private var openID: String?
    @State private var confirmed: Management?
    @State private var failedCreation = false
    @State private var visible = false
    @State private var waitingUntil: Date?
    @State private var visibleRow: String?
    @State private var focus: String?
    @AccessibilityFocusState private var focused: String?

    private var userID: String { session.deviceLabel().components(separatedBy: " · ")[0] }
    private var server: String { String(userID.split(separator: ":", maxSplits: 1).last ?? "") }
    private var invitations: [Chat] { rooms.filter { $0.space && $0.invited } }
    private var createSpace: Manage { .newSpace(parent: nil, public: false, topic: "", alias: "") }
    private var rows: [Choice] { page?.rows ?? [] }
    private var createChat: Choice? { rows.first { if case .newChat = $0.action { true } else { false } } }
    private var options: [Choice] {
        var actions = rows.filter { $0.action.spaceGroup == 4 }
        // A second members action explains how the last admin can leave.
        actions += rows.filter { if case .members = $0.action { true } else { false } }.dropFirst()
        return actions
    }
    private func count(_ n: UInt64) -> String { RoomCounts.label(n, language: locale.language.languageCode?.identifier) }

    var body: some View {
        VStack(spacing: 0) {
            if let error {
                Text(verbatim: error).foregroundStyle(.red).font(.callout).padding(10)
                if case .card = route { Button("Обновить") { reload() } }
                if failedCreation { Button("Обновить") { path.recoverCreation() } }
            }
            switch route {
            case .home, .invites: home
            case .card: details
            case .create(let action):
                SpaceEditor(action: action, server: server, submit: submit)
                    .disabled(failedCreation || confirmed != nil)
            case .chat: EmptyView()
            }
        }
        .disabled(busy || waitingUntil != nil || openID != nil)
        .overlay {
            if openID != nil {
                ProgressView("Дождитесь синхронизации чата.").padding()
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
            } else if busy && page == nil {
                ProgressView().padding().background(.regularMaterial, in: Circle())
            }
        }
        .navigationTitle(route == .home ? "" : route.title).navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .toolbar {
            if route == .home {
                ToolbarItem(placement: .principal) {
                    Text(route.title).font(.title2.bold()).frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityAddTraits(.isHeader)
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Создать пространство", systemImage: "square.and.pencil") { path.append(.create(createSpace)) }
                }
            }
            if let card = page?.space {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    if let url = URL(string: card.link), !card.link.isEmpty {
                        ShareLink(item: url) { Label("Ссылка", systemImage: "square.and.arrow.up") }
                    }
                    Menu {
                        ForEach(options, id: \.self) { item in
                            Button(item.label) { choose(item) }
                        }
                        Button("Обновить") { reload() }
                    } label: { Label("Действия", systemImage: "ellipsis") }
                }
            }
        }
        .confirmationDialog("Добавить", isPresented: $showAdd) {
            ForEach(rows.filter { row in
                switch row.action { case .newChat, .candidates, .subspaces: true; default: false }
            }, id: \.self) { item in Button(item.label) { choose(item) } }
        }
        // A replacement at the same stack depth can reuse the navigation host.
        .onChange(of: path.last == route, initial: true) { _, current in
            visible = current
            if current { resume() }
        }
        .onDisappear { visible = false }
        .onChange(of: confirmed) { if confirmed != nil { resume() } }
        .onChange(of: active) { if active && visible { resume() } }
        .onChange(of: rooms.first(where: { $0.id == openID && !$0.invited })?.id) { if openID != nil { resume() } }
        .task(id: waitingUntil) {
            guard let waitingUntil else { return }
            try? await Task.sleep(for: .seconds(max(0, waitingUntil.timeIntervalSinceNow)))
            if !Task.isCancelled { self.waitingUntil = nil; error = nil }
        }
    }

    private var isCreatingChat: Bool {
        if case .create(.newChat) = route { return true }
        return false
    }

    private func resume() {
        guard active, visible, path.last == route else { return }
        if let confirmed { self.confirmed = nil; finish(confirmed); return }
        if let openID {
            if let chat = rooms.first(where: { $0.id == openID && !$0.invited && !$0.space }) {
                self.openID = nil
                path.enter(.chat(chat, created: isCreatingChat))
            }
        } else { reload() }
    }

    private func reload() {
        if case .card(let id) = route { submit(.spaceCard(id: id), "") }
    }

    private func submit(_ action: Manage, _ input: String) {
        guard !busy, active, waitingUntil == nil else { return }
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                let result = try await Task.detached { [session] in try session.manage(action: action, input: input) }.value
                guard visible, path.last == route else { return }
                if case .children = action, let page {
                    var pages = [OrganizationPage(action: action, page: page)]
                    pages.show(result, after: action)
                    self.page = pages.first?.page
                } else {
                    confirmed = result
                }
            } catch let reason as ChatError {
                error = errorMessage(error: reason)
                if case .SpaceUncertain = reason {
                    failedCreation = true
                    if case .newChat = action { error = String(localized: "После синхронизации проверьте список чатов. Чат мог создаться без привязки к пространству.") }
                }
                if case .SpaceRateLimited(let seconds) = reason {
                    error = String(localized: "Повторите через \(seconds) с.")
                    waitingUntil = Date().addingTimeInterval(Double(seconds))
                }
            } catch { self.error = String(localized: "Сервер недоступен. Повторите попытку") }
        }
    }

    private func finish(_ result: Management) {
        if let card = result.space {
            if route == .card(card.id) { page = result; focused = focus }
            else { path.enter(.card(card.id)) }
        } else if result.rows.count == 1, case .open(let id) = result.rows[0].action {
            openID = id
            resume()
        } else if let link = result.partialLink {
            path.removeLast()
            manage(OrganizationSelection(action: link, history: [OrganizationPage(action: link, page: result)]))
        } else { page = result }
    }

    private func choose(_ item: Choice) {
        guard active else { return }
        focus = item.action.spaceItemID
        switch item.action {
        case .newSpace, .newChat: path.append(.create(item.action))
        case .spaceItem(let id, _, let space, _, "join", _, _):
            if space { path.enter(.card(id)) }
            else { openID = id; resume() }
        case .children(_, .some): submit(item.action, "")
        case .children(_, nil) where page?.space?.membership == "join": reload()
        case .spaceCard: reload()
        default:
            let initial = item.prompt != nil || item.confirmation != nil ? item : nil
            var history: [OrganizationPage] = []
            if case .spaceTopic = item.action, let page {
                history = [OrganizationPage(action: item.action, page: page)]
            }
            manage(OrganizationSelection(action: item.action, initial: initial, history: history))
        }
    }

    private var home: some View {
        let invites = route == .invites
        let entries = invites ? invitations : rooms.filter { $0.space && !$0.invited }
        return ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if !invites {
                    Button { manage(OrganizationSelection(action: .spaces, initial: Choice(member: nil,
                        label: String(localized: "Найти пространство"), action: .searchSpaces(server: server, query: "", next: nil),
                        prompt: nil, confirmation: nil))) } label: { Label("Найти пространство", systemImage: "magnifyingglass") }
                    Button { path.append(.create(createSpace)) } label: { Label("Создать пространство", systemImage: "plus") }
                    if !invitations.isEmpty {
                        Button { path.append(.invites) } label: {
                            HStack {
                                Label("Приглашения", systemImage: "envelope")
                                Spacer()
                                Text(verbatim: String(invitations.count)).font(.caption.bold()).foregroundStyle(.white)
                                    .padding(5).frame(minWidth: 22).background(.blue, in: Capsule())
                            }
                        }
                    }
                    Text("Мои пространства").font(.subheadline.bold()).foregroundStyle(.secondary).padding(.top, 20).padding(.bottom, 10)
                }
                if entries.isEmpty { Text(invites ? "Ничего не найдено" : "Объедините чаты по интересам или присоединитесь к сообществу.").foregroundStyle(.secondary) }
                ForEach(entries, id: \.id) { room in
                    let info = session.spaceInfo(id: room.id)
                    Button {
                        if invites { manage(OrganizationSelection(action: .previewSpace(address: room.id, via: []))) }
                        else { path.append(.card(room.id)) }
                    } label: {
                        SpaceRow(session: session, id: room.id, name: room.title, detail: info.map { $0.memberCount > 0 ? count($0.memberCount) : mode($0.access) } ?? "",
                                 art: info?.hasAvatar == true, locked: info?.access == "invite", space: true)
                    }.buttonStyle(.plain)
                }
            }.padding(.horizontal, 21).padding(.vertical, 10)
        }
        .safeAreaInset(edge: .bottom) {
            if !invites {
                VStack(alignment: .leading, spacing: 8) {
                    Divider()
                    Button { path.removeAll() } label: { Label("Мои чаты", systemImage: "bubble.left.and.bubble.right") }.padding(.horizontal, 21)
                    Button(action: account) {
                        HStack(spacing: 12) {
                            Portrait(name: profile?.name ?? userID, photo: profile?.image, size: 40)
                            VStack(alignment: .leading) {
                                Text(verbatim: profile?.name ?? userID).font(.callout.bold())
                                Text(verbatim: userID).font(.footnote).foregroundStyle(.secondary)
                            }
                            Spacer()
                            Image(systemName: "arrow.triangle.2.circlepath").foregroundStyle(.secondary)
                        }.padding(.horizontal, 21)
                    }.buttonStyle(.plain)
                }.padding(.bottom, 10).background(.background)
            }
        }
        .buttonStyle(SpaceListButton())
    }

    private func quick(_ title: LocalizedStringKey, _ symbol: String, primary: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(spacing: 5) {
                Image(systemName: symbol).font(.body)
                Text(title).font(.footnote.weight(.semibold)).multilineTextAlignment(.center)
            }.padding(6).frame(maxWidth: .infinity, minHeight: 56)
                .foregroundStyle(primary ? Color.white : Color.blue)
                .background(primary ? Color.blue : Color.blue.opacity(0.09), in: RoundedRectangle(cornerRadius: 11))
        }
    }

    @ViewBuilder private var details: some View {
        if let page, let card = page.space {
            let items = rows.filter { if case .spaceItem = $0.action { true } else { false } }
            let hasRooms = !items.isEmpty || rows.contains { if case .children = $0.action { true } else { false } }
            let info = session.spaceInfo(id: card.id)
            ScrollView {
                VStack(spacing: 0) {
                    ZStack(alignment: .bottomLeading) {
                        let art = SpaceArt(session: session, id: card.id, space: true, load: info?.hasAvatar == true, cover: true)
                        art
                        if info?.hasAvatar == true {
                            LinearGradient(colors: [.clear, .black.opacity(0.58)], startPoint: .top, endPoint: .bottom)
                        }
                        HStack(spacing: 17) {
                            if info?.hasAvatar != true { Image(systemName: art.style.symbol).font(.system(size: 46)) }
                            VStack(alignment: .leading, spacing: 6) {
                                Text(verbatim: page.title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
                            if !card.syncing {
                                HStack(spacing: 5) {
                                    Image(systemName: card.access == "public" ? "globe" : "lock")
                                    Text(mode(card.access) + (info.map { $0.memberCount > 0 ? " · " + count($0.memberCount) : "" } ?? ""))
                                }.font(.subheadline)
                            }
                            }
                        }.foregroundStyle(.white).padding(17).frame(minHeight: info?.hasAvatar == true ? 0 : 144)
                    }.frame(minHeight: 144)
                    VStack(alignment: .leading, spacing: 12) {
                        if !card.topic.isEmpty { Text(verbatim: card.topic).font(.callout).fixedSize(horizontal: false, vertical: true) }
                        if card.syncing { Text("Синхронизируем…"); Button("Обновить") { reload() } }
                        else {
                            HStack(spacing: 6) {
                                if !card.isEmpty && card.canEdit { quick("Добавить", "plus", primary: true) { showAdd = true } }
                                if let invite = rows.first(where: { if case .invite = $0.action { true } else { false } }) {
                                    quick("Пригласить", "person.badge.plus") { choose(invite) }
                                }
                                if let people = rows.first(where: { if case .members = $0.action { true } else { false } }) {
                                    quick("Участники", "person.2") { choose(people) }
                                }
                            }
                            if let publish = rows.first(where: { if case .publishSpace = $0.action { true } else { false } }) {
                                Button { choose(publish) } label: {
                                    HStack(spacing: 6) {
                                        Image(systemName: "globe")
                                        Text((card.listed == true ? String(localized: "В каталоге") : String(localized: "Вход открыт · вне каталога")) + " " + server)
                                        Image(systemName: "chevron.right").font(.caption2)
                                    }.font(.footnote.weight(.medium)).frame(minHeight: 34)
                                }.foregroundStyle(.secondary)
                            }
                            ForEach(rows.filter { if case .spaceCard = $0.action { true } else { false } }, id: \.self) { item in
                                Button(item.label, action: reload)
                            }
                        }
                    }.padding(.horizontal, 16).padding(.vertical, 14).frame(maxWidth: .infinity, alignment: .leading).background(.background)
                    if !card.syncing {
                        if hasRooms {
                            group(items.filter { $0.action.spaceGroup == 1 }, spaces: false)
                            group(items.filter { $0.action.spaceGroup == 2 }, spaces: true)
                            ForEach(rows.filter { if case .children = $0.action { true } else { false } }, id: \.self) { item in
                                Button(item.label) { choose(item) }.padding()
                            }
                        } else if card.canEdit, card.isEmpty, let createChat {
                            VStack(spacing: 12) {
                                Text("Начните с первого чата").font(.title3.bold())
                                Text("В пространстве собраны чаты по одной теме. Общение идёт внутри них.").foregroundStyle(.secondary).font(.callout)
                                Button { choose(createChat) } label: { Label("Создать чат", systemImage: "plus") }.buttonStyle(SpaceActionStyle())
                                ForEach(rows.filter { if case .candidates = $0.action { true } else { false } }, id: \.self) { item in
                                    Button { choose(item) } label: { Label(item.label, systemImage: "link") }.buttonStyle(SpaceActionStyle(primary: false))
                                }
                                ForEach(rows.filter { if case .subspaces = $0.action { true } else { false } }, id: \.self) { item in
                                    Button { choose(item) } label: { Label(item.label, systemImage: "square.3.layers.3d") }
                                }
                            }.multilineTextAlignment(.center).padding(20)
                        } else {
                            HStack(alignment: .top, spacing: 12) {
                                Image(systemName: "info.circle").foregroundStyle(.blue)
                                VStack(alignment: .leading, spacing: 6) {
                                    Text("Нет доступных чатов").font(.callout.bold())
                                    Text("Список зависит от прав доступа. Обратитесь к организатору.").foregroundStyle(.secondary).font(.subheadline)
                                }
                            }.padding(20).frame(maxWidth: .infinity, alignment: .leading)
                                .background(.background, in: RoundedRectangle(cornerRadius: 14)).padding(.top, 16)
                        }
                    }
                }
            }
            .scrollPosition(id: $visibleRow)
            .background(Color(uiColor: .systemGroupedBackground)).refreshable { reload() }
        }
    }

    private func mode(_ access: String) -> String {
        switch access {
        case "public": String(localized: "Открытое")
        case "knock", "knock_restricted": String(localized: "По запросу")
        case "restricted": String(localized: "Для участников пространства")
        default: String(localized: "По приглашению")
        }
    }

    @ViewBuilder private func group(_ items: [Choice], spaces: Bool) -> some View {
        if !items.isEmpty {
            HStack {
                Text(spaces ? "Подпространства" : "Чаты").foregroundStyle(.secondary).font(.footnote.bold())
                Spacer()
                if !spaces, let createChat {
                    Button { choose(createChat) } label: { Label("Создать чат", systemImage: "plus").font(.subheadline) }.frame(minHeight: 44)
                }
            }.padding(.horizontal, 24).padding(.top, 16).padding(.bottom, 8)
            VStack(spacing: 0) {
                ForEach(Array(items.enumerated()), id: \.element.action.spaceItemID) { i, item in
                    if case let .spaceItem(id, _, _, access, state, title, members) = item.action {
                        let chat = rooms.first { $0.id == id && !$0.invited }
                        let detail = spaces ? (members > 0 ? count(members) + " · " : "") + mode(access) : state == "join" ? (chat?.preview ?? "") : access == "public" ? String(localized: "Вход свободный") : mode(access)
                        Button { choose(item) } label: {
                            SpaceRow(session: session, id: id, name: title, detail: detail,
                                     art: state == "join" || (spaces && session.spaceInfo(id: id)?.hasAvatar == true), join: spaces || state == "join" ? nil : access == "invite" ? "Доступ" : "Вступить",
                                     space: spaces, compact: true)
                        }.buttonStyle(.plain).id(id).accessibilityFocused($focused, equals: id)
                        if i + 1 < items.count { Divider().padding(.leading, 55) }
                    }
                }
            }.scrollTargetLayout().padding(.horizontal, 12).background(.background, in: RoundedRectangle(cornerRadius: 16)).padding(.horizontal, 12)
        }
    }
}

private struct SpaceActionStyle: ButtonStyle {
    var primary = true

    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(.callout.weight(primary ? .semibold : .medium))
            .foregroundStyle(primary ? Color.white : .blue).padding(.horizontal, 20).frame(minHeight: 45)
            .background(primary ? Color.blue : Color.blue.opacity(0.09), in: RoundedRectangle(cornerRadius: 11))
            .opacity(configuration.isPressed ? 0.65 : 1)
    }
}

private struct SpaceListButton: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(.callout.weight(.medium)).foregroundStyle(.blue)
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .contentShape(Rectangle()).opacity(configuration.isPressed ? 0.5 : 1)
    }
}

struct SpaceEditor: View {
    let action: Manage
    let server: String
    let submit: (Manage, String) -> Void
    @State private var name = ""
    @State private var topic = ""
    @State private var alias = ""
    @State private var selected: String?
    @State private var missingName = false
    @FocusState private var nameFocused: Bool

    private var isChat: Bool { if case .newChat = action { true } else { false } }
    private var access: String {
        if let selected { return selected }
        if case .newChat(_, let access) = action { return access }
        if case .newSpace(_, true, _, _) = action { return "public" }
        return "invite"
    }

    private func option(_ id: String, _ title: LocalizedStringKey, _ symbol: String, _ color: Color, _ hint: LocalizedStringKey? = nil) -> some View {
        Button { selected = id } label: {
            HStack(spacing: 12) {
                if isChat {
                    Image(systemName: access == id ? "largecircle.fill.circle" : "circle").foregroundStyle(access == id ? Color.blue : .secondary)
                } else {
                    Image(systemName: symbol).frame(width: 40, height: 40).foregroundStyle(.white).background(color.gradient, in: Circle())
                }
                VStack(alignment: .leading, spacing: 3) {
                    Text(title).font(isChat ? .callout : .callout.bold())
                    if let hint { Text(hint).font(.footnote).foregroundStyle(.secondary) }
                }
                Spacer()
                if !isChat && access == id { Image(systemName: "checkmark.circle").foregroundStyle(.blue) }
            }.padding(.horizontal, 12).frame(minHeight: isChat ? 48 : 64).contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityAddTraits(access == id ? .isSelected : [])
    }

    private func field(_ label: LocalizedStringKey, _ placeholder: LocalizedStringKey, _ text: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(label).font(.subheadline.weight(.semibold)).padding(.leading, 12)
            TextField(placeholder, text: text, axis: .vertical).accessibilityLabel(label)
                .padding(14).background(.background, in: RoundedRectangle(cornerRadius: 13))
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                if !isChat {
                    VStack(spacing: 8) {
                        Image(systemName: "square.3.layers.3d").font(.largeTitle).foregroundStyle(.white)
                            .frame(width: 66, height: 66).background(Color.indigo.gradient, in: Circle())
                        Text("Соберите связанные чаты в одном месте. После создания можно добавить чаты и пригласить людей.")
                            .font(.subheadline).foregroundStyle(.secondary).multilineTextAlignment(.center).padding(.horizontal, 8)
                    }.frame(maxWidth: .infinity)
                }
                field(isChat ? "Название чата" : "Название", isChat ? "Например, Встречи" : "Например, Клуб путешествий", $name)
                    .focused($nameFocused)
                    .onChange(of: name) { missingName = false }
                if missingName {
                    Text("Введите название.").font(.footnote).foregroundStyle(.red).padding(.horizontal, 12)
                }
                if !isChat { field("Описание", "Чем занимается сообщество", $topic) }
                VStack(alignment: .leading, spacing: 9) {
                    Text("Кто может вступить").font(.subheadline.bold()).foregroundStyle(.secondary).padding(.leading, 12)
                    VStack(spacing: 0) {
                        if case .newChat(_, let initial) = action {
                            option("public", "Вход свободный", "globe", .blue)
                            Divider()
                            option("restricted", "Для участников пространства", "person.2", .indigo).disabled(initial != "restricted")
                            Divider()
                            option("invite", "По приглашению", "lock", .gray)
                        } else {
                            option("invite", "Приватное", "lock", .gray, "Только по приглашению")
                            Divider().padding(.leading, 64)
                            option("public", "Открытое", "globe", .blue, "Любой, у кого есть адрес или ссылка")
                        }
                    }.background(.background, in: RoundedRectangle(cornerRadius: 14))
                }
                if !isChat && access == "public" {
                    field(LocalizedStringKey(String(localized: "Короткий адрес на") + " " + server), "club", $alias)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                }
                Group {
                    if case .newChat(_, let initial) = action {
                        if initial != "restricted" { Text("Сервер не поддерживает вход по участию в пространстве.") }
                        Text("Участники смогут выбрать чат сами. Автоматически их не добавим.")
                    } else if access == "public" {
                        Text("Необязательно. Латинские буквы, цифры, дефис. Опубликовать пространство в каталоге можно после создания.")
                    } else {
                        Text("Посторонние не смогут войти по ссылке. Доступ и шифрование чатов настраиваются отдельно.")
                    }
                }.font(.footnote).foregroundStyle(.secondary).padding(.horizontal, 8)
                Button {
                    let value = name.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !value.isEmpty else {
                        missingName = true
                        nameFocused = true
                        return
                    }
                    nameFocused = false
                    switch action {
                    case .newSpace(let parent, _, _, _):
                        submit(.newSpace(parent: parent, public: access == "public", topic: topic.trimmingCharacters(in: .whitespacesAndNewlines),
                                         alias: access == "public" ? alias.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() : ""), value)
                    case .newChat(let parent, _): submit(.newChat(parent: parent, access: access), value)
                    default: break
                    }
                } label: {
                    Text(isChat ? "Создать чат" : "Создать пространство").frame(maxWidth: .infinity)
                }.buttonStyle(SpaceActionStyle())
            }.padding(.horizontal, 12).padding(.vertical, 16)
        }.background(Color(uiColor: .systemGroupedBackground)).scrollDismissesKeyboard(.interactively)
    }
}
