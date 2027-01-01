import SwiftUI

enum SpaceRoute: Hashable {
    case home, invites, card(String), create(Manage), chat(Chat, created: Bool = false)
    case search(String, String), preview(Manage), panel(String, SpacePanel)

    var read: Manage? {
        switch self {
        case .card(let id): .spaceCard(id: id)
        case .preview(let action): action
        case .panel(let id, let panel): panel.read(id)
        default: nil
        }
    }

    var title: LocalizedStringKey {
        switch self {
        case .home: "Пространства"
        case .invites: "Приглашения"
        case .card: "Пространство"
        case .create(.newChat): "Новый чат"
        case .create(.newSpace(.some, _, _, _)): "Новое подпространство"
        case .create: "Новое пространство"
        case .panel(_, let panel): panel.title
        case .search: "Найти пространство"
        case .preview: "Пространство"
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

    mutating func returnToParent(_ id: String) {
        if let index = lastIndex(of: .card(id)) { removeSubrange((index + 1)...) }
        else { enter(.card(id)) }
    }

    mutating func openLinked(_ route: SpaceRoute) {
        if case .create = last { removeLast() }
        if case .preview = last { removeLast() }
        while case .panel = last { removeLast() }
        enter(route)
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

extension Manage {
    var spaceItemID: String? {
        guard case .spaceItem(let id, _, _, _, _, _, _) = self else { return nil }
        return id
    }
}

struct SpaceArt: View {
    let session: Session
    let id: String
    let space: Bool
    var style: (symbol: String, color: Color) {
        let styles: [(String, Color)] = space
            ? [("globe", .cyan), ("paintpalette", .purple), ("safari", .indigo), ("map", .green),
               ("bicycle", .teal), ("star", .orange), ("leaf", .green), ("camera", .blue),
               ("safari", .indigo), ("graduationcap", .teal), ("mountain.2", .blue), ("book", .orange)]
            : [("lock", .gray), ("cup.and.saucer", .orange), ("photo", .purple), ("leaf", .green),
               ("camera", .blue), ("cup.and.saucer", .orange), ("dot.radiowaves.left.and.right", .orange),
               ("bubble.left.and.bubble.right", .blue), ("backpack", .teal), ("map", .blue), ("book", .orange), ("cup.and.saucer", .orange)]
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

func spaceAccess(_ access: String) -> String {
    switch access {
    case "public": String(localized: "Открытое")
    case "knock", "knock_restricted": String(localized: "По запросу")
    case "restricted": String(localized: "Для участников пространства")
    default: String(localized: "По приглашению")
    }
}

struct SpaceRow: View {
    let session: Session
    let id: String
    let name: String
    let detail: String
    var art: Bool
    var locked = false
    var join: LocalizedStringKey?
    var space = false
    var compact = false
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let size: CGFloat = compact ? 44 : 48
        HStack(spacing: 11) {
            SpaceArt(session: session, id: id, space: space, load: art)
                .frame(width: size, height: size).clipShape(Circle())
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: name).font(.callout.weight(.semibold)).foregroundStyle(.primary).lineLimit(typeSize >= .xxLarge ? nil : 2)
                if !detail.isEmpty { Text(verbatim: detail).font(.footnote).foregroundStyle(.secondary).lineLimit(typeSize >= .xxLarge ? nil : 1) }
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
    @State private var lastAction: Manage?
    @State private var rejected: Manage?
    @State private var uncertain = false
    @State private var retryPreview: Manage?
    @State private var inviters: [String: String] = [:]
    @State private var feedback: String?
    @State private var memberQuery = ""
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
    private var isCard: Bool {
        switch route { case .card, .preview: true; default: false }
    }

    private func count(_ n: UInt64) -> String { RoomCounts.label(n, language: locale.language.languageCode?.identifier) }

    var body: some View {
        VStack(spacing: 0) {
            if let waitingUntil, !isCard {
                rateNotice(waitingUntil).padding(12)
            } else if let error, waitingUntil == nil {
                Label(error, systemImage: "exclamationmark.circle").font(.callout).padding(12)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color(uiColor: .secondarySystemBackground), in: RoundedRectangle(cornerRadius: 14))
                    .padding(.horizontal, 12).accessibilityAddTraits(.isHeader)
                if failedCreation {
                    Button("Обновить") { path.recoverCreation() }
                } else if uncertain, case .panel(let id, .unlink) = route {
                    Button("Обновить") { path.returnToParent(id) }
                } else if uncertain, case .panel(let id, .transfer) = route {
                    Button("Обновить") { path.returnToParent(id) }
                } else if route.read != nil {
                    Button("Обновить") { reload() }
                }
            }
            if let feedback { Text(verbatim: feedback).font(.callout).foregroundStyle(.secondary).padding(8) }
            Group {
                switch route {
                case .home, .invites: home
                case .card, .preview: details
                case .panel(let id, let panel):
                    SpacePanelView(session: session, id: id, panel: panel, server: server, rooms: rooms,
                                   page: page, rejected: rejected, path: $path, submit: submit, manage: manage)
                case .search(let initialServer, let query):
                    SpaceDirectory(session: session, home: server, active: active && visible,
                                   open: open, query: SpaceQuery(server: initialServer, text: query))
                case .create(let action):
                    SpaceEditor(action: action, server: server, submit: submit)
                case .chat: EmptyView()
                }
            }.disabled(uncertain || failedCreation || confirmed != nil)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .disabled(busy || waitingUntil != nil || openID != nil)
        .overlay {
            if openID != nil {
                ProgressView("Дождитесь синхронизации чата.").padding()
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
            } else if busy && page == nil {
                ProgressView().padding().background(.regularMaterial, in: Circle())
            }
        }
        .navigationTitle(route == .home ? "" : route.title)
        .navigationBarTitleDisplayMode(.inline)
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
            if isCard, let page, page.space?.isSpace == false {
                ToolbarItem(placement: .principal) {
                    Text(verbatim: page.title).font(.headline).lineLimit(1)
                }
            }
            if case .create(.newSpace(.some, _, _, _)) = route {
                ToolbarItem(placement: .principal) {
                    Text("Новое подпространство").font(.headline).lineLimit(1).minimumScaleFactor(0.8)
                }
            }
            if isCard, let card = page?.space, card.isSpace, !card.syncing {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    if !card.link.isEmpty && (card.membership == "join" || card.access == "public") {
                        Button("Поделиться", systemImage: "square.and.arrow.up") {
                            if card.membership == "join" { path.append(.panel(card.id, .share)) }
                            else { path.append(.panel(card.id, .previewShare(card, page?.title ?? ""))) }
                        }
                    }
                    if card.membership == "join" {
                        Button("Управление", systemImage: "ellipsis") { path.append(.panel(card.id, .manage)) }
                    }
                }
            }
        }
        .task(id: invitations.map(\.id)) {
            guard route == .invites else { return }
            for room in invitations {
                let name = await Task.detached { [session] in session.spaceInviter(id: room.id) }.value
                guard !Task.isCancelled else { return }
                inviters[room.id] = name
            }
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
            if !Task.isCancelled {
                self.waitingUntil = nil
                if error != nil { error = String(localized: "Слишком много запросов") }
            }
        }
    }

    private var isCreatingChat: Bool {
        if case .create(.newChat) = route { return true }
        return false
    }

    private func resume() {
        guard active, visible, path.last == route else { return }
        if case .panel(_, .previewShare(let card, let name)) = route {
            page = Management(space: card, title: name, rows: [])
            return
        }
        if case .panel(_, .repair(let item, _, _)) = route, let seconds = item.action.linkWait(at: Date()) {
            waitingUntil = Date().addingTimeInterval(Double(seconds))
        }
        if let confirmed { self.confirmed = nil; finish(confirmed); return }
        if let openID {
            if let chat = rooms.first(where: { $0.id == openID && !$0.invited && !$0.space }) {
                self.openID = nil
                let destination = SpaceRoute.chat(chat, created: isCreatingChat)
                if isCreatingChat || lastAction?.linkTarget != nil { path.openLinked(destination) }
                else {
                    if case .preview = path.last { path.removeLast() }
                    path.enter(destination)
                }
            }
        } else { reload() }
    }

    private func reload() {
        if let action = retryPreview ?? route.read {
            if case .members = action { submit(action, memberQuery) }
            else { submit(action, "") }
        }
    }

    private func submit(_ action: Manage, _ input: String) {
        guard !busy, active, visible, path.last == route, waitingUntil == nil else { return }
        if let seconds = action.linkWait(at: Date()) {
            waitingUntil = Date().addingTimeInterval(Double(seconds))
            return
        }
        rejected = nil
        lastAction = action
        feedback = nil
        if case .members = action { memberQuery = input }
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                let result = try await Task.detached { [session] in try session.manage(action: action, input: input) }.value
                guard visible, path.last == route else { return }
                uncertain = false
                retryPreview = nil
                if case .children = action, let page {
                    var pages = [OrganizationPage(action: action, page: page)]
                    pages.show(result, after: action)
                    self.page = pages.first?.page
                } else {
                    confirmed = result
                }
            } catch let reason as ChatError {
                guard visible, path.last == route else { return }
                switch reason {
                case .SpaceDirectoryDenied:
                    if case .publishSpace = action { rejected = action }
                    else { error = errorMessage(error: reason) }
                case .JoinForbidden:
                    error = String(localized: "Сервер отклонил вход в комнату. Уточните у администратора, нужно ли приглашение.")
                default: error = errorMessage(error: reason)
                }
                if case .SpaceUncertain = reason {
                    if case .create = route { failedCreation = true }
                    else { uncertain = true }
                    if case .spaceJoin = action { retryPreview = action.spaceRead }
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
        guard let action = lastAction else { return }
        let sub: Bool
        switch route {
        case .create(.newSpace), .panel(_, .chooseSub): sub = true
        case .panel(_, .repair(_, _, let isSpace)): sub = isSpace
        default: sub = false
        }
        if let link = result.partialLink, let (parent, _) = link.linkTarget {
            path.returnToParent(parent)
            path.append(.panel(parent, .repair(result.rows[0], result.title, sub)))
            return
        }
        if let (_, child) = action.linkTarget {
            if sub { path.openLinked(.card(child)) }
            else { openID = child; resume() }
            return
        }
        switch action {
        case .leave: path = [.home]; return
        case .dismissSpace(_, let knock):
            if knock { reloadAfterWrite() }
            else { path.removeLast() }
            return
        case .spaceJoin(_, _, true) where result.space == nil:
            if var current = page, let id = current.space?.id {
                current.space?.membership = "knock"
                current.rows = result.rows
                page = current
                focus = id
            }
            return
        case .editSpace(let id, _, _), .transferSpace(let id, _):
            path.returnToParent(id)
            return
        case .link(_, _, false), .moderate, .revokeInvite:
            path.removeLast()
            return
        case .invite, .block:
            feedback = result.title
            reloadAfterWrite()
            return
        case .newSpace:
            if let card = result.space { path.openLinked(.card(card.id)); return }
        default: break
        }
        if let card = result.space {
            if case .preview = route, card.membership == "join", card.isSpace {
                path.removeLast()
                path.enter(.card(card.id))
            } else {
                page = result
                focused = focus
                if card.membership != "join", card.isSpace, card.access == "public" || card.membership == "invite",
                   rows.contains(where: { $0.action == .children(id: card.id, next: nil) }) {
                    submit(.children(id: card.id, next: nil), "")
                }
            }
        } else if result.rows.count == 1, case .open(let id) = result.rows[0].action {
            openID = id
            resume()
        } else { page = result }
    }

    private func reloadAfterWrite() {
        let message = feedback
        reload()
        feedback = message
    }

    private func open(_ action: Manage) {
        guard active else { return }
        switch action {
        case .open(let id): openID = id; resume()
        case .spaceItem(let id, _, true, _, "join", _, _): path.enter(.card(id))
        case .spaceItem(let id, _, false, _, "join", _, _): openID = id; resume()
        default: path.append(.preview(action))
        }
    }

    private func choose(_ item: Choice) {
        guard active else { return }
        focus = item.action.spaceItemID
        switch item.action {
        case .newSpace, .newChat: path.append(.create(item.action))
        case .spaceItem, .previewSpace, .open: open(item.action)
        case .children(_, nil) where page?.space?.membership == "join": reload()
        case .children, .spaceJoin, .dismissSpace: submit(item.action, "")
        case .spaceCard: reload()
        case .invite(let id): path.append(.panel(id, .invite))
        case .members(let id): path.append(.panel(id, .members))
        case .candidates(let id): path.append(.panel(id, .existing(createChat?.action)))
        case .subspaces(let id): path.append(.panel(id, .sub))
        case .publishSpace(let id, _): path.append(.panel(id, .publish))
        default: break
        }
    }

    private var home: some View {
        let invites = route == .invites
        let entries = invites ? invitations : rooms.filter { $0.space && !$0.invited }
        return ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if !invites {
                    Button { path.append(.search(server, "")) } label: { Label("Найти пространство", systemImage: "magnifyingglass") }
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
                if invites { Text("Для вас").font(.footnote.bold()).foregroundStyle(.secondary) }
                if entries.isEmpty { Text(invites ? "Новых приглашений нет." : "Объедините чаты по интересам или присоединитесь к сообществу.").foregroundStyle(.secondary) }
                VStack(spacing: 0) {
                    ForEach(entries, id: \.id) { room in
                        let info = session.spaceInfo(id: room.id)
                        Button {
                            if invites { open(.previewSpace(address: room.id, via: [])) }
                            else { path.append(.card(room.id)) }
                        } label: {
                            SpaceRow(session: session, id: room.id, name: room.title, detail: invites ? (inviters[room.id] ?? "") : info.map { $0.memberCount > 0 ? count($0.memberCount) : spaceAccess($0.access) } ?? "",
                                     art: info?.hasAvatar == true, locked: info?.access == "invite", space: true)
                        }.buttonStyle(.plain)
                    }
                }.padding(.horizontal, invites ? 12 : 0).background(.background, in: RoundedRectangle(cornerRadius: 14))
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
        .background(invites ? Color(uiColor: .systemGroupedBackground) : Color(uiColor: .systemBackground))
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

    @ViewBuilder private func previewActions(_ card: SpaceCard) -> some View {
        let invited = card.membership == "invite"
        let joins = rows.filter { if case .spaceJoin = $0.action { true } else { false } }
        let unjoinedParent = path.dropLast().last.map { if case .preview = $0 { true } else { false } } ?? false
        if !card.isSpace && !invited && (card.access == "invite" || card.access == "restricted" && unjoinedParent) {
            Label("Пока нет доступа", systemImage: "lock").font(.headline)
            Text(card.access == "invite" ? "Нужно приглашение" : "Для участников пространства")
                .foregroundStyle(.secondary)
            Button("Назад") { path.removeLast() }.frame(minHeight: 44)
        } else if card.membership == "knock" {
            VStack(alignment: .leading, spacing: 8) {
                Label("Заявка отправлена", systemImage: "clock").font(.headline)
                Text("Ожидайте решения организатора.").font(.callout).foregroundStyle(.secondary)
            }.padding(14).frame(maxWidth: .infinity, alignment: .leading)
                .background(Color(uiColor: .secondarySystemBackground), in: RoundedRectangle(cornerRadius: 14))
            Button("Отменить заявку") { submit(.dismissSpace(id: card.id, knock: true), "") }
                .frame(maxWidth: .infinity, minHeight: 44)
        } else if joins.isEmpty {
            Label("Нужно приглашение", systemImage: "lock").font(.headline)
            Text("Список зависит от прав доступа. Обратитесь к организатору.").foregroundStyle(.secondary)
        } else {
            if invited, let sender = card.inviter {
                Label(String(localized: "Вас приглашает") + " " + sender, systemImage: "envelope")
                    .font(.callout.bold()).padding(14).frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color(uiColor: .secondarySystemBackground), in: RoundedRectangle(cornerRadius: 14))
            }
            ViewThatFits(in: .horizontal) {
                HStack { joinButtons(joins, card) }
                VStack { joinButtons(joins, card) }
            }
        }
    }

    @ViewBuilder private func joinButtons(_ joins: [Choice], _ card: SpaceCard) -> some View {
        let invited = card.membership == "invite"
        ForEach(joins, id: \.action) { item in
            Button { choose(item) } label: {
                Text(verbatim: invited ? String(localized: "Принять") : item.label).frame(maxWidth: .infinity)
            }.buttonStyle(SpaceActionStyle())
        }
        if invited {
            Button("Отклонить", role: .destructive) { submit(.dismissSpace(id: card.id, knock: false), "") }
                .frame(maxWidth: .infinity, minHeight: 44)
        }
    }

    private func rateNotice(_ deadline: Date) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Label("Слишком много запросов", systemImage: "clock").font(.headline)
            Text("Сервер просит немного подождать.").foregroundStyle(.secondary)
            SpaceWait(until: deadline)
        }.padding(16).frame(maxWidth: .infinity, alignment: .leading)
            .background(Color(uiColor: .secondarySystemBackground), in: RoundedRectangle(cornerRadius: 14))
    }

    private func hero(_ id: String, title: String, access: String, total: UInt64) -> some View {
        let info = session.spaceInfo(id: id)
        return ZStack(alignment: .bottomLeading) {
            let art = SpaceArt(session: session, id: id, space: true, load: info?.hasAvatar == true, cover: true)
            art
            if info?.hasAvatar == true {
                LinearGradient(colors: [.clear, .black.opacity(0.58)], startPoint: .top, endPoint: .bottom)
            }
            HStack(spacing: 17) {
                if info?.hasAvatar != true { Image(systemName: art.style.symbol).font(.system(size: 46)) }
                VStack(alignment: .leading, spacing: 6) {
                    Text(verbatim: title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
                    if !access.isEmpty {
                        HStack(spacing: 5) {
                            Image(systemName: access == "public" ? "globe" : "lock")
                            Text(spaceAccess(access) + (total > 0 ? " · " + count(total) : ""))
                        }.font(.subheadline)
                    }
                }
            }.foregroundStyle(.white).padding(17).frame(minHeight: info?.hasAvatar == true ? 0 : 144)
        }.frame(minHeight: 144)
    }

    @ViewBuilder private var details: some View {
        if let page, let card = page.space {
            let items = rows.filter { if case .spaceItem = $0.action { true } else { false } }
            let hasRooms = !items.isEmpty || rows.contains { if case .children = $0.action { true } else { false } }
            let info = session.spaceInfo(id: card.id)
            let total = card.memberCount > 0 ? card.memberCount : info?.memberCount ?? 0
            ScrollView {
                VStack(spacing: 0) {
                    if card.isSpace && card.access == "invite" && card.membership == "leave" {
                        VStack(alignment: .leading, spacing: 12) { previewActions(card) }
                            .padding(16).frame(maxWidth: .infinity, alignment: .leading)
                            .background(.background, in: RoundedRectangle(cornerRadius: 14)).padding(12)
                    } else {
                        if !card.isSpace && !card.syncing {
                            SpaceArt(session: session, id: card.id, space: false, load: false)
                                .frame(width: 76, height: 76).clipShape(Circle()).padding(.top, 20)
                            Text(verbatim: page.title).font(.title2.bold()).padding(.vertical, 10)
                            Text(verbatim: spaceAccess(card.access)).foregroundStyle(.secondary).padding(.bottom, 12)
                        } else {
                            hero(card.id, title: page.title, access: card.access, total: total)
                        }
                        VStack(alignment: .leading, spacing: 12) {
                            if !card.topic.isEmpty { Text(verbatim: card.topic).font(.callout).fixedSize(horizontal: false, vertical: true) }
                            if let waitingUntil { rateNotice(waitingUntil) }
                            else if rows.contains(where: { $0.action == .children(id: card.id, next: nil) }) && card.membership == "join" {
                                VStack(alignment: .leading, spacing: 10) {
                                    Label("Нет соединения", systemImage: "wifi.slash").font(.headline)
                                    Text("Не удалось загрузить чаты. Проверьте подключение.").foregroundStyle(.secondary)
                                    Button("Повторить", systemImage: "arrow.clockwise", action: reload).frame(minHeight: 44)
                                }.padding(14).frame(maxWidth: .infinity, alignment: .leading)
                                    .background(Color(uiColor: .secondarySystemBackground), in: RoundedRectangle(cornerRadius: 14))
                            } else if card.syncing {
                                VStack(alignment: .leading, spacing: 12) {
                                    Label("Синхронизируем…", systemImage: "clock").font(.headline)
                                    Button("Обновить", systemImage: "arrow.clockwise") { reload() }
                                }.padding(16).frame(maxWidth: .infinity, alignment: .leading)
                                    .background(Color(uiColor: .secondarySystemBackground), in: RoundedRectangle(cornerRadius: 14))
                            }
                            else if card.membership != "join" { previewActions(card) }
                            else {
                                HStack(spacing: 6) {
                                    if !card.isEmpty && card.canEdit { quick("Добавить", "plus", primary: true) { path.append(.panel(card.id, .add)) } }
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
                    }
                    if !card.syncing, card.isSpace, waitingUntil == nil,
                       !rows.contains(where: { $0.action == .children(id: card.id, next: nil) }) || card.membership != "join",
                       card.membership == "join" || card.access == "public" || card.membership == "invite" {
                        if card.membership != "join" {
                            Text("Вступление в пространство не добавляет вас во все чаты. У каждого свои правила входа.")
                                .font(.footnote).foregroundStyle(.secondary).padding(.horizontal, 14).padding(.top, 16)
                        }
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
        } else if let waitingUntil {
            ScrollView {
                if case .card(let id) = route, let room = rooms.first(where: { $0.id == id }) {
                    let info = session.spaceInfo(id: id)
                    hero(id, title: room.title, access: info?.access ?? "", total: info?.memberCount ?? 0)
                    if let topic = room.topic { Text(verbatim: topic).frame(maxWidth: .infinity, alignment: .leading).padding() }
                }
                rateNotice(waitingUntil).padding(14)
            }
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
                        let detail = spaces ? (members > 0 ? count(members) + " · " : "") + spaceAccess(access) : state == "join" ? (chat?.preview ?? "") : access == "public" ? String(localized: "Вход свободный") : spaceAccess(access)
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

struct SpaceActionStyle: ButtonStyle {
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
