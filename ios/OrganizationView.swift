import SwiftUI
import UniformTypeIdentifiers

struct OrganizationSelection: Identifiable {
    let action: Manage
    var people: RoomPeople?
    var initial: Choice?
    var history: [OrganizationPage] = []
    var id: Manage { action }
}

extension MemberBadge {
    static func orderedRoles(_ members: [MemberBadge]) -> [String] {
        var seen = Set<String>()
        return members.sorted { $0.rank > $1.rank }.map(\.role).filter { seen.insert($0).inserted }
    }
}

private extension Manage {
    var symbol: String {
        switch self {
        case .folder, .tag: "folder"
        case .archive: "archivebox"
        case .searchSpaces: "magnifyingglass"
        case .previewSpace: "link"
        case .newChat: "plus.bubble"
        case .candidates: "link.badge.plus"
        case .spaceItem(_, _, false, _, _, _, _): "bubble.left"
        case .publishSpace: "globe"
        case .spaceTopic: "text.alignleft"
        case .spaceJoin: "person.badge.plus"
        case .spaceCard: "arrow.clockwise"
        case .spaces, .children, .createSpace, .newSpace, .subspaces, .spaceItem: "square.grid.2x2"
        case .member, .profile: "person.circle"
        case .members: "person.2"
        case .invite: "person.badge.plus"
        case .moderate: "shield"
        case .reportUser, .report, .reportMessage: "flag"
        case .block, .blockedUsers: "nosign"
        case .leave: "rectangle.portrait.and.arrow.right"
        case .renameProfile, .rename: "pencil"
        case .avatar, .removeAvatar: "camera"
        case .external, .link, .retryLink: "link"
        case .room, .open, .direct: "bubble.left"
        default: "ellipsis.circle"
        }
    }
}

struct OrganizationView: View {
    let session: Session
    let start: Manage
    let openChat: (String) -> Void
    var showSpaces: (() -> Void)?
    var accounts: (() -> Void)? = nil
    @State private var displayName = ""
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    var history: [OrganizationPage] = []
    var initial: Choice?
    var spaceActive = true
    var openSpaceChat: ((String, [OrganizationPage]) -> SpaceChatOpen)?
    @State private var deferredOpen: Manage?
    @Environment(\.scenePhase) private var phase
    @State private var pages: [OrganizationPage] = []
    @State private var retry: Manage?
    @State private var waitUntil: Date?
    @State private var visible = false
    @AccessibilityFocusState private var focused: Manage?
    @State private var photo: ProfilePhoto?
    @State private var memberSearch = ""
    @State private var pending: Choice?
    @State private var text = ""
    @State private var busy = false
    @State private var choosePhoto = false
    @State private var error: String?

    var body: some View {
        NavigationStack {
            Group {
                if pending == nil, let entry = pages.last, case .member(let room, let user) = entry.action {
                    profile("Участник", entry.page) { member(entry.page, room: room, user: user) }
                } else if pending == nil, let entry = pages.last, entry.action == .profile {
                    profile("Мой профиль", entry.page) { own(entry.page) }
                } else { management }
            }
            .disabled(busy)
            .overlay { if busy { ProgressView() } }
        }
        .fileImporter(isPresented: $choosePhoto, allowedContentTypes: [.jpeg, .png, .gif, .webP]) { result in
            if case .success(let url) = result { run(.avatar, file: url) }
        }
        .interactiveDismissDisabled(busy)
        .onAppear {
            visible = true
            if pages.isEmpty {
                pages = history
                if let initial { choose(initial) }
                else if pages.isEmpty { run(start) }
                else { refreshCard() }
            }
        }
        .onDisappear { visible = false; deferredOpen = nil }
        .onChange(of: ObjectIdentifier(session)) { deferredOpen = nil }
        .onChange(of: spaceActive && phase == .active) { _, active in
            guard visible, active else { return }
            if let deferredOpen { run(deferredOpen) }
            else { refreshCard() }
        }
        .task(id: waitUntil) {
            guard let until = waitUntil else { return }
            try? await Task.sleep(for: .seconds(max(0, until.timeIntervalSinceNow)))
            if !Task.isCancelled { waitUntil = nil; error = nil }
        }
    }

    private func refreshCard() {
        guard pending == nil, error == nil, let entry = pages.last, entry.page.space != nil else { return }
        run(entry.action)
    }

    private func back() {
        guard !busy else { return }
        deferredOpen = nil
        if pending != nil && pages.isEmpty { dismiss(); return }
        if pending == nil && pages.count > 1 { pages.removeLast() }
        pending = nil
        error = nil
        retry = nil
        focused = pages.last?.focus
    }

    private var management: some View {
        ScrollViewReader { proxy in
            List {
                if let error {
                    Section {
                        Text(verbatim: error).foregroundStyle(.red).id("managementError")
                        if let retry { Button("Обновить") { run(retry) } }
                    }
                }
                if let choice = pending, choice.action.spaceForm {
                    SpaceForm(choice: choice) { action, input in run(action, input) }
                } else if let choice = pending {
                    Section {
                        if let hint = choice.prompt {
                            TextField(hint, text: $text)
                                .textInputAutocapitalization(.never).autocorrectionDisabled()
                        }
                        if let confirmation = choice.confirmation { Text(verbatim: confirmation) }
                        Button("Подтвердить") { run(choice.action, text) }
                            .disabled(requiresInput(choice) && text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    } header: { Text(verbatim: choice.label) }
                } else if let entry = pages.last, let card = entry.page.space {
                    SpaceHeader(card: card, title: entry.page.title)
                    let groups = Dictionary(grouping: entry.page.rows) { $0.action.spaceGroup }
                    rows(groups[0] ?? [])
                    if let items = groups[1] { Section("Чаты") { rows(items) } }
                    if let items = groups[2] { Section("Пространства") { rows(items) } }
                    if let items = groups[3] { Section("Действия") { rows(items) } }
                    if let items = groups[4] { Section("Настройки") { rows(items) } }
                } else if let page = pages.last?.page {
                    if case .searchSpaces(let server, let query, _) = pages.last?.action {
                        Button {
                            choose(Choice(member: nil, label: String(localized: "Найти пространства"),
                                          action: .searchSpaces(server: server, query: query, next: nil),
                                          prompt: nil, confirmation: nil))
                        } label: {
                            Label(query.isEmpty ? server : query, systemImage: "magnifyingglass")
                        }
                    }
                    let contacts = page.rows.filter { choice in
                        guard let member = choice.member, case .member(_, let id) = choice.action else { return false }
                        return memberSearch.isEmpty || member.name.localizedCaseInsensitiveContains(memberSearch)
                            || id.localizedCaseInsensitiveContains(memberSearch)
                    }
                    if page.rows.contains(where: { $0.member != nil }) {
                        DirectorySearch(query: $memberSearch, placeholder: "Найти участника")
                            .listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
                        if contacts.isEmpty { Text("Ничего не найдено").foregroundStyle(.secondary) }
                    }
                    let roles = MemberBadge.orderedRoles(contacts.compactMap(\.member))
                    rows(page.rows.filter { $0.member == nil })
                    ForEach(roles, id: \.self) { role in
                        let members = contacts.filter { $0.member?.role == role }
                        Section {
                            rows(members)
                        } header: { Text(verbatim: "\(role) · \(members.count)") }
                    }
                }
            }
            .disabled(waitUntil != nil)
            .id(pages.count)
            .onChange(of: pages.count, initial: true) { _, _ in
                if let target = pages.last?.focus { proxy.scrollTo(target); focused = target }
            }
            .onChange(of: error) { _, message in
                if let message {
                    UIAccessibility.post(notification: .announcement, argument: message)
                    proxy.scrollTo("managementError", anchor: .top)
                }
            }
        }
        .navigationTitle(pages.last?.page.title ?? String(localized: "Организация"))
        .groupedScreen().contentMargins(.top, 8, for: .scrollContent)
        .simultaneousGesture(DragGesture(minimumDistance: 32).onEnded { gesture in
            if gesture.startLocation.x < 24 && gesture.translation.width > 70 &&
                abs(gesture.translation.height) < gesture.translation.width && (pending != nil || pages.count > 1) {
                back()
            }
        })
        .toolbar {
            if pending != nil || pages.count > 1 {
                ToolbarItem(placement: .topBarLeading) {
                    Button("Назад", action: back)
                }
            }
            ToolbarItem(placement: .topBarTrailing) { Button("Закрыть") { dismiss() } }
        }
    }

    private func profile(_ title: LocalizedStringKey, _ page: Management, @ViewBuilder content: () -> some View) -> some View {
        VStack(spacing: 0) {
            ProfileBar(title: title, back: {
                if pages.count > 1 { pages.removeLast(); error = nil } else { dismiss() }
            }) {
                let extra = page.rows.filter {
                    switch $0.action {
                    case .blockedUsers, .reportUser, .block, .moderate(_, _, .ban): true
                    default: false
                    }
                }
                if !extra.isEmpty {
                    Menu {
                        ForEach(extra, id: \.action) { choice in
                            Button(choice.label, systemImage: choice.action.symbol) { choose(choice) }
                        }
                    } label: {
                        Label("Ещё", systemImage: "ellipsis").labelStyle(.iconOnly)
                            .frame(width: 44, height: 44).background(ChatStyle.paper, in: Circle())
                    }
                }
            }
            ScrollView {
                VStack(spacing: 13) {
                    content()
                    if let error { Text(error).foregroundStyle(.red) }
                }.padding(.horizontal, 16).padding(.bottom)
            }.scrollDismissesKeyboard(.interactively)
        }.background(ChatStyle.surface).toolbar(.hidden, for: .navigationBar)
    }

    @ViewBuilder private func own(_ page: Management) -> some View {
        let info = page.rows.filter { $0.action == .info }
        let id = info.first?.label ?? session.deviceLabel()
        let name = info.dropFirst().first?.label ?? photo?.name ?? id
        ProfileHeader(name: name) {
            Menu {
                ForEach(page.rows.filter { $0.action == .avatar || $0.action == .removeAvatar }, id: \.action) { choice in
                    Button(choice.label) { choose(choice) }
                }
            } label: {
                Portrait(name: name, photo: photo?.image, size: 94)
                    .overlay(alignment: .bottomTrailing) {
                        Image(systemName: "camera.fill").font(.footnote).padding(7).background(ChatStyle.paper, in: Circle())
                    }
            }.accessibilityLabel("Изменить фото")
        } detail: { identity(id) }
        .task(id: id) { photo = await loadPortrait { [session] in try session.myProfile(request: $0) } }
        if page.rows.contains(where: { $0.action == .renameProfile }) {
            InsetCard {
                VStack(alignment: .leading, spacing: 5) {
                    Text("Отображаемое имя").font(.footnote).foregroundStyle(.secondary)
                    TextField("Отображаемое имя", text: $displayName).font(.callout).autocorrectionDisabled()
                }.padding(14)
            }
            Button("Сохранить") { run(.renameProfile, displayName) }.buttonStyle(PrimaryActionStyle())
                .disabled(displayName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || displayName == name)
        }
        if let accounts {
            InsetCard {
                Button("Другие аккаунты", action: accounts).frame(maxWidth: .infinity, minHeight: 51)
            }
        }
    }

    private func identity(_ id: String) -> some View {
        Text(verbatim: id).textSelection(.enabled)
            .contextMenu { MatrixLinkButton(id: id) }
    }

    @ViewBuilder private func member(_ page: Management, room: String, user: String) -> some View {
        ProfileHeader(name: page.title) {
            RemotePortrait(session: session, room: room, user: user, name: page.title, size: 94)
        } detail: { identity(user) }
        let options = page.rows.filter { choice in
            switch choice.action {
            case .moderate(_, _, .participant), .moderate(_, _, .moderator), .moderate(_, _, .administrator): true
            default: false
            }
        }
        if let details = page.rows.first(where: { $0.action == .info && $0.label != user })?.label {
            InsetCard {
                let role = details.components(separatedBy: " · ").first
                if options.isEmpty {
                    HStack {
                        RowIcon(symbol: "shield", color: .blue)
                        Text("Роль в группе")
                        Spacer()
                        Text(verbatim: role ?? details).foregroundStyle(.secondary)
                    }.padding(.horizontal, 14).frame(minHeight: 51)
                } else {
                    Menu {
                        ForEach(options, id: \.action) { choice in Button(choice.label) { choose(choice) } }
                    } label: { ProfileRow(title: "Роль в группе", symbol: "shield", value: role) }
                    .buttonStyle(.plain)
                }
                Divider().padding(.leading, 14)
                DisclosureGroup("Права Matrix") {
                    Text(verbatim: details).font(.subheadline).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading).padding(.top, 6)
                }.padding(14).tint(.primary)
            }.font(.callout)
        }
        ForEach(page.memberManagement, id: \.self) { choice in
            if choice.action == .info || choice.action == .spaceFiltered {
                Text(verbatim: choice.label).font(.footnote).foregroundStyle(.secondary)
            } else {
                InsetCard {
                    Button { choose(choice) } label: {
                        Label(choice.label, systemImage: "person.badge.key")
                            .frame(maxWidth: .infinity, minHeight: 51).contentShape(Rectangle())
                    }
                }
            }
        }
        if let direct = page.rows.first(where: { if case .direct = $0.action { true } else { false } }) {
            InsetCard {
                Button { choose(direct) } label: { ProfileRow(title: "Написать", symbol: "bubble.left") }
                if page.rows.contains(where: { $0.action == .block(user: user, blocked: true) }) {
                    Divider().padding(.leading, 14)
                    ContactVerificationLink(session: session, user: user)
                }
            }.buttonStyle(.plain)
        }
        ForEach(page.rows.filter {
            if case .moderate(_, _, .kick) = $0.action { true } else { false }
        }, id: \.action) { choice in
            InsetCard {
                Button { choose(choice) } label: {
                    Text(verbatim: choice.label).font(.callout.weight(.medium))
                        .frame(maxWidth: .infinity, minHeight: 51).contentShape(Rectangle())
                }.foregroundStyle(.red)
            }
        }
    }

    private func requiresInput(_ choice: Choice) -> Bool {
        if case .spaceTopic = choice.action { return false }
        return choice.prompt != nil
    }

    private func choose(_ choice: Choice) {
        if choice.action == .spaces, let showSpaces { showSpaces(); return }
        deferredOpen = nil
        error = nil
        retry = nil
        if !pages.isEmpty { pages[pages.count - 1].focus = choice.action }
        if choice.action.spaceForm || choice.prompt != nil || choice.confirmation != nil {
            pending = choice
            if case .spaceTopic = choice.action { text = pages.last?.page.space?.topic ?? "" }
            else { text = "" }
        } else { run(choice.action) }
    }

    private func rows(_ choices: [Choice]) -> some View {
        ForEach(Array(choices.enumerated()), id: \.offset) { _, choice in
            if case .block(let user, true) = choice.action {
                ContactVerificationLink(session: session, user: user)
            }
            if choice.action == .info || choice.action == .spaceFiltered {
                Text(verbatim: choice.label).foregroundStyle(.secondary).textSelection(.enabled)
                if choice.label.hasPrefix("@") || choice.label.hasPrefix("!") { MatrixLinkButton(id: choice.label) }
            } else {
                Button { choose(choice) } label: {
                    HStack(spacing: 12) {
                        if let member = choice.member, case .member(let room, let user) = choice.action {
                            PersonRow(session: session, room: room, id: user, name: member.name, state: member.state,
                                      role: member.rank > 0 ? member.role : nil)
                        } else {
                            RowIcon(symbol: choice.action.symbol, color: .blue)
                            if case .retryLink = choice.action, choice.confirmation != nil {
                                VStack(alignment: .leading) {
                                    Text(verbatim: choice.label)
                                    Text("Повторить").font(.caption).foregroundStyle(.secondary)
                                }
                            } else { Text(verbatim: choice.label) }
                        }
                        if choice.member == nil {
                            Spacer(minLength: 0)
                            Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(.tertiary)
                        }
                    }.frame(minHeight: 36).contentShape(Rectangle())
                }.buttonStyle(.plain)
                .id(choice.action)
                .accessibilityFocused($focused, equals: choice.action)
                .listRowInsets(EdgeInsets(top: choice.member == nil ? 7 : 0, leading: 14,
                                          bottom: choice.member == nil ? 7 : 0, trailing: 14))
            }
        }
    }

    private func run(_ action: Manage, _ input: String = "", file: URL? = nil) {
        guard !busy, waitUntil == nil else { return }
        if let seconds = action.linkWait(at: Date()) {
            showWait(seconds)
            return
        }
        if action == .avatar && file == nil {
            choosePhoto = true
            return
        }
        if case .open(let id) = action {
            if let openSpaceChat, start.spaceRead != nil || pages.contains(where: { $0.page.space != nil || $0.action == .spaces }) {
                guard visible else { return }
                deferredOpen = nil
                retry = nil
                error = nil
                switch openSpaceChat(id, pages) {
                case .deferred(let open): deferredOpen = open
                case .waiting(let open):
                    error = String(localized: "Дождитесь синхронизации чата.")
                    retry = open
                case .discard, .ready: break
                }
            } else { openChat(id) }
            return
        }
        if case .external(let link) = action, let url = URL(string: link) {
            pending = nil
            openURL(url)
            return
        }
        busy = true
        error = nil
        retry = nil
        Task {
            do {
                let page = try await Task.detached { [session] in
                    let scoped = file?.startAccessingSecurityScopedResource() == true
                    defer { if scoped { file?.stopAccessingSecurityScopedResource() } }
                    return try session.manage(action: action, input: file?.path ?? input)
                }.value
                busy = false
                pending = nil
                if action == .profile {
                    displayName = page.rows.filter { $0.action == .info }.dropFirst().first?.label ?? ""
                }
                guard visible else { return }
                if let initial, page.rows.isEmpty || page.space != nil && !initial.action.spaceForm {
                    dismiss()
                    return
                }
                if case .leave(let id) = action, pages.last?.page.space?.id == id {
                    pages.removeAll()
                    run(.spaces)
                    return
                }
                if page.rows.isEmpty, let members = pages.afterSpaceModeration(action) {
                    run(members)
                    return
                }
                if page.rows.isEmpty, let card = pages.last?.page.space {
                    run(.spaceCard(id: card.id))
                    return
                }
                if page.rows.count == 1, case .open(let id) = page.rows[0].action,
                   action.spaceRead != nil {
                    if openSpaceChat != nil || phase == .active { run(.open(id: id)) }
                    else { pages.show(page, after: action) }
                    return
                }
                pages.show(page, after: action)
                if let replacement = page.partialLink {
                    focused = replacement
                    if let seconds = replacement.linkWait(at: Date()) {
                        showWait(seconds)
                    } else if pages.last?.page.partialLink == nil {
                        error = page.rows[0].label
                    }
                }
            } catch {
                busy = false
                failed(error as? ChatError, action: action)
            }
        }
    }

    private func showWait(_ seconds: UInt64) {
        waitUntil = Date().addingTimeInterval(Double(seconds))
        error = String(localized: "Повторите через \(seconds) с.")
    }

    private func failed(_ reason: ChatError?, action: Manage) {
        switch reason {
        case .SpaceDirectoryDenied: error = String(localized: "Сервер не разрешил изменить видимость в каталоге. Правила входа не изменились.")
        case .SpaceAliasTaken: error = String(localized: "Адрес занят. Выберите другой.")
        case .SpaceUncertain:
            pending = nil
            if case .newChat = action {
                error = String(localized: "После синхронизации проверьте список чатов. Чат мог создаться без привязки к пространству.")
            } else {
                error = String(localized: "Действие не подтверждено. Перед повтором проверьте результат после синхронизации.")
            }
            retry = action.spaceRead
        case .SpaceRateLimited(let seconds):
            showWait(seconds)
            if action.linkTarget != nil { pending = nil; return }
        case .Address, .ServerAddress:
            error = String(localized: "Проверьте имя, Matrix ID или ссылку HTTPS.")
        case .JoinForbidden:
            error = String(localized: "Сервер отклонил вход в комнату. Уточните у администратора, нужно ли приглашение.")
        case .MissingRoom: error = String(localized: "Комната недоступна")
        case .Membership: error = String(localized: "У вас нет прав на изменение.")
        case .Network: error = String(localized: "Сервер недоступен. Повторите попытку")
        default: error = String(localized: "Проверьте соединение и права доступа к комнате.")
        }
        if case .retryLink = action { return }
        if pages.last?.page.partialLink == action {
            retry = nil
            return
        }
        if pages.isEmpty && retry == nil && initial == nil { retry = start }
        else if pending == nil && retry == nil { retry = action.spaceRead }
    }

}

struct SavedAccounts: View {
    let select: (String) -> Void
    @State private var accounts: [LocalAccount]?
    @State private var failed = false

    var body: some View {
        Section {
            if let accounts {
                ForEach(accounts, id: \.slot) { account in
                    Button { select(account.slot) } label: { Text(verbatim: account.label) }
                }
            } else if failed {
                Text("Не удалось прочитать связку ключей.").foregroundStyle(.red)
            } else {
                ProgressView()
            }
        } header: {
            if accounts?.isEmpty == false { Text("Сохранённые аккаунты") }
        }
        .task {
            do { accounts = try await Task.detached { try savedAccounts() }.value }
            catch { failed = true }
        }
    }
}

struct ContactVerificationLink: View {
    let session: Session
    let user: String
    @State private var verified: Bool?

    var body: some View {
        NavigationLink {
            VerificationScreen(session: session, target: .contact(user))
        } label: {
            ProfileRow(title: "Проверить контакт", symbol: "checkmark.shield",
                       detail: verified.map { $0 ? String(localized: "Контакт проверен") : String(localized: "Контакт не проверен") })
        }
        .task(id: user) {
            let status = await Task.detached { [session, user] in session.userVerified(userId: user) }.value
            if !Task.isCancelled { verified = status }
        }
    }
}
