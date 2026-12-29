import SwiftUI
import UniformTypeIdentifiers

struct OrganizationSelection: Identifiable {
    let action: Manage
    var people: RoomPeople?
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
        case .spaces, .children, .createSpace: "square.grid.2x2"
        case .member, .profile: "person.circle"
        case .members: "person.2"
        case .invite: "person.badge.plus"
        case .moderate: "shield"
        case .reportUser, .report, .reportMessage: "flag"
        case .block, .blockedUsers: "nosign"
        case .leave: "rectangle.portrait.and.arrow.right"
        case .renameProfile, .rename: "pencil"
        case .avatar, .removeAvatar: "camera"
        case .external, .link: "link"
        case .room, .open, .direct: "bubble.left"
        default: "ellipsis.circle"
        }
    }
}

struct OrganizationView: View {
    let session: Session
    let start: Manage
    let openChat: (String) -> Void
    var accounts: (() -> Void)? = nil
    @State private var displayName = ""
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var pages: [(action: Manage, page: Management)] = []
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
                if pending == nil, let (action, page) = pages.last, case .member(let room, let user) = action {
                    profile("Участник", page) { member(page, room: room, user: user) }
                } else if pending == nil, let (action, page) = pages.last, action == .profile {
                    profile("Мой профиль", page) { own(page) }
                } else { management }
            }
            .disabled(busy)
            .overlay { if busy { ProgressView() } }
        }
        .fileImporter(isPresented: $choosePhoto, allowedContentTypes: [.jpeg, .png, .gif, .webP]) { result in
            if case .success(let url) = result { run(.avatar, file: url) }
        }
        .interactiveDismissDisabled(busy)
        .onAppear { if pages.isEmpty { run(start) } }
    }

    private var management: some View {
        List {
            if let choice = pending {
                Section {
                    if let hint = choice.prompt {
                        TextField(hint, text: $text)
                            .textInputAutocapitalization(.never).autocorrectionDisabled()
                    }
                    if let confirmation = choice.confirmation { Text(verbatim: confirmation) }
                    Button("Подтвердить") { run(choice.action, text) }
                        .disabled(choice.prompt != nil && text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                } header: { Text(verbatim: choice.label) }
            } else if let page = pages.last?.page {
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
            if let error {
                Text(error).foregroundStyle(.red)
                if pages.isEmpty { Button("Обновить") { run(start) } }
            }
        }
        .id(pages.count)
        .navigationTitle(pages.last?.page.title ?? String(localized: "Организация"))
        .groupedScreen().contentMargins(.top, 8, for: .scrollContent)
        .toolbar {
            if pending != nil || pages.count > 1 {
                ToolbarItem(placement: .topBarLeading) {
                    Button("Назад") {
                        if pending == nil { pages.removeLast() }
                        pending = nil
                        error = nil
                    }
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

    private func choose(_ choice: Choice) {
        error = nil
        if choice.prompt != nil || choice.confirmation != nil {
            pending = choice
            text = ""
        } else { run(choice.action) }
    }

    private func rows(_ choices: [Choice]) -> some View {
        ForEach(Array(choices.enumerated()), id: \.offset) { _, choice in
            if case .block(let user, true) = choice.action {
                ContactVerificationLink(session: session, user: user)
            }
            if choice.action == .info {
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
                            Text(verbatim: choice.label)
                        }
                        if choice.member == nil {
                            Spacer(minLength: 0)
                            Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(.tertiary)
                        }
                    }.frame(minHeight: 36).contentShape(Rectangle())
                }.buttonStyle(.plain)
                .listRowInsets(EdgeInsets(top: choice.member == nil ? 7 : 0, leading: 14,
                                          bottom: choice.member == nil ? 7 : 0, trailing: 14))
            }
        }
    }

    private func run(_ action: Manage, _ input: String = "", file: URL? = nil) {
        guard !busy else { return }
        if action == .avatar && file == nil {
            choosePhoto = true
            return
        }
        if case .open(let id) = action {
            openChat(id)
            return
        }
        if case .external(let link) = action, let url = URL(string: link) {
            pending = nil
            openURL(url)
            return
        }
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                let page = try await Task.detached { [session] in
                    let scoped = file?.startAccessingSecurityScopedResource() == true
                    defer { if scoped { file?.stopAccessingSecurityScopedResource() } }
                    return try session.manage(action: action, input: file?.path ?? input)
                }.value
                pending = nil
                if action == .profile {
                    displayName = page.rows.filter { $0.action == .info }.dropFirst().first?.label ?? ""
                }
                if page.rows.isEmpty { pages.removeAll() }
                pages.append((action, page))
            } catch ChatError.Address {
                self.error = String(localized: "Проверьте имя, Matrix ID или ссылку HTTPS.")
            } catch {
                if let reason = error as? ChatError, reason == .Membership || reason == .MissingRoom {
                    pending = nil
                    pages.removeAll()
                }
                self.error = String(localized: "Проверьте соединение и права доступа к комнате.")
            }
        }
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

private struct ContactVerificationLink: View {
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
