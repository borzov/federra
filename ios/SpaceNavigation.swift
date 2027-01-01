import SwiftUI

enum SpaceChatOpen: Equatable {
    case discard, deferred(Manage), waiting(Manage), ready

    static func resolve(id: String, from session: Session, current: Session?, visible: Bool,
                        active: Bool, locked: Bool, ready: Bool) -> Self {
        guard visible, session === current else { return .discard }
        guard active, !locked else { return .deferred(.open(id: id)) }
        return ready ? .ready : .waiting(.open(id: id))
    }
}

struct OrganizationPage {
    let action: Manage
    var page: Management
    var focus: Manage?
}

extension Management {
    var partialLink: Manage? {
        guard rows.count == 1, rows[0].confirmation == nil, rows[0].action.linkTarget != nil else { return nil }
        return rows[0].action
    }

    var memberManagement: [Choice] {
        // The first two rows are already shown as the Matrix ID and role.
        rows.dropFirst(2).filter { choice in
            switch choice.action {
            case .transferSpace, .info: true
            default: false
            }
        }
    }
}

extension Array where Element == OrganizationPage {
    func returningFromChat(_ id: String) -> [OrganizationPage] {
        last?.page.space?.id == id ? Array(dropLast()) : self
    }

    mutating func afterSpaceModeration(_ action: Manage) -> Manage? {
        guard case .moderate(let id, _, _) = action,
              let index = lastIndex(where: { $0.page.space?.id == id }) else { return nil }
        removeSubrange((index + 1)...)
        return .members(id: id)
    }

    mutating func show(_ page: Management, after action: Manage) {
        switch action {
        case .children, .searchSpaces(_, _, .some):
            guard let index = indices.last,
                  let cursor = self[index].page.rows.firstIndex(where: { $0.action == action }) else { return }
            var rows = self[index].page.rows
            rows.replaceSubrange(cursor...cursor, with: page.rows)
            var rooms = Set<String>()
            var links = Set<String>()
            self[index].page.rows = rows.filter { row in
                switch row.action {
                case .spaceItem(let id, _, _, _, _, _, _): rooms.insert(id).inserted
                case .link(_, let child, false): links.insert(child).inserted
                default: true
                }
            }
            self[index].focus = nil
            return
        case .searchSpaces(_, _, nil):
            if case .searchSpaces = last?.action { removeLast() }
        default: break
        }
        if let card = page.space {
            var focus: Manage?
            if let index = lastIndex(where: { $0.page.space?.id == card.id }) {
                if let previous = self[index].focus, page.rows.contains(where: { $0.action == previous }) {
                    focus = previous
                }
                removeSubrange(index...)
            }
            let read: Manage = card.membership == "join" ? .spaceCard(id: card.id)
                : .previewSpace(address: card.id, via: card.via)
            append(OrganizationPage(action: read, page: page, focus: focus))
        } else {
            if action == .spaces, let index = lastIndex(where: { $0.action == .spaces }) {
                removeSubrange(index...)
            }
            if page.rows.isEmpty { removeAll() }
            if let replacement = page.partialLink, let target = replacement.linkTarget,
               let previous = action.linkTarget, previous == target, let index = indices.last,
               let row = self[index].page.rows.firstIndex(where: { $0.action == action }) {
                if self[index].page.rows[row].confirmation != nil {
                    self[index].page.rows[row].action = replacement
                } else {
                    self[index].page.rows[row] = page.rows[0]
                }
                self[index].focus = replacement
                return
            }
            append(OrganizationPage(action: page.partialLink?.spaceRead ?? action.spaceRead ?? action, page: page))
        }
    }
}

extension Manage {
    var linkTarget: (String, String)? {
        switch self {
        case .link(let id, let child, true), .retryLink(let id, let child, _): (id, child)
        default: nil
        }
    }

    func linkWait(at now: Date) -> UInt64? {
        guard case .retryLink(_, _, let deadline) = self else { return nil }
        let seconds = UInt64(max(0, now.timeIntervalSince1970))
        return deadline > seconds ? deadline - seconds : nil
    }

    var spaceForm: Bool {
        switch self {
        case .newSpace, .newChat, .searchSpaces(_, _, nil), .previewSpace("", _): true
        default: false
        }
    }

    // A lost write response can only be reconciled by a read.
    var spaceRead: Manage? {
        switch self {
        case .spaceJoin(let id, let via, _): .previewSpace(address: id, via: via)
        case .newChat(let id, _), .publishSpace(let id, _), .link(let id, _, _), .retryLink(let id, _, _),
             .editSpace(let id, _, _), .spaceTopic(let id), .transferSpace(let id, _): .spaceCard(id: id)
        case .newSpace(let id?, _, _, _): .spaceCard(id: id)
        case .newSpace, .leave: .spaces
        case .spaceCard, .spaceItem, .searchSpaces, .children, .previewSpace, .spaces, .subspaces, .candidates: self
        default: nil
        }
    }

    var spaceGroup: Int {
        switch self {
        case .spaceItem(_, _, false, _, _, _, _), .children: 1
        case .spaceItem(_, _, true, _, _, _, _): 2
        case .newChat, .candidates, .subspaces, .spaceJoin, .invite, .members: 3
        case .info, .spaceCard: 0
        default: 4
        }
    }
}

private func accessLabel(_ access: String) -> LocalizedStringKey {
    switch access {
    case "public": "Любой"
    case "restricted": "Участники пространств"
    case "knock": "По запросу"
    case "knock_restricted": "Участники пространств и по запросу"
    default: "Только по приглашению"
    }
}

struct SpaceHeader: View {
    let card: SpaceCard
    let title: String

    var body: some View {
        Section {
            VStack(spacing: 8) {
                Image(systemName: card.isSpace ? "square.grid.2x2.fill" : "bubble.left.fill")
                    .font(.largeTitle).foregroundStyle(.tint).accessibilityHidden(true)
                Text(verbatim: title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
                Text(verbatim: card.address.isEmpty ? card.id : card.address)
                    .font(.subheadline).foregroundStyle(.secondary).textSelection(.enabled)
                if !card.topic.isEmpty { Text(verbatim: card.topic) }
            }.multilineTextAlignment(.center).frame(maxWidth: .infinity).padding(.vertical, 8)
            if !card.syncing {
                LabeledContent("Кто может вступить") { Text(accessLabel(card.access)) }
                if let listed = card.listed {
                    LabeledContent("Показывать в каталоге") { Text(listed ? "Включено" : "Выключено") }
                }
                if !card.link.isEmpty {
                    Button("Скопировать ссылку", systemImage: "link") { UIPasteboard.general.string = card.link }
                }
            }
        }
    }
}

struct SpaceForm: View {
    let choice: Choice
    let submit: (Manage, String) -> Void
    @State private var name = ""
    @State private var topic = ""
    @State private var alias = ""
    @State private var server = ""
    @State private var access = "invite"
    @FocusState private var focused: Bool

    private var trimmed: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        Section {
            switch choice.action {
            case .newSpace(let parent, let isPublic, _, _):
                TextField("Название пространства", text: $name).focused($focused)
                TextField("Описание", text: $topic, axis: .vertical)
                if isPublic {
                    LabeledContent("Адрес комнаты") {
                        TextField("Адрес комнаты", text: $alias, prompt: Text(verbatim: "club"))
                            .textInputAutocapitalization(.never).autocorrectionDisabled()
                    }
                }
                Button("Создать") {
                    submit(.newSpace(parent: parent, public: isPublic, topic: topic,
                                     alias: alias.trimmingCharacters(in: .whitespacesAndNewlines)), trimmed)
                }.disabled(trimmed.isEmpty)
            case .newChat(let parent, _):
                TextField("Название группы", text: $name).focused($focused)
                Picker("Кто может вступить", selection: $access) {
                    ForEach(["invite", "restricted", "public"], id: \.self) { value in
                        Text(accessLabel(value)).tag(value)
                    }
                }
                Button("Создать") { submit(.newChat(parent: parent, access: access), trimmed) }.disabled(trimmed.isEmpty)
            case .searchSpaces:
                TextField("Сервер Matrix (необязательно)", text: $server)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                TextField("Поиск", text: $name).focused($focused).submitLabel(.search).onSubmit(search)
                Button("Поиск", action: search)
            case .previewSpace(_, let via):
                TextField("Адрес ссылки", text: $name).focused($focused)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                Button("Открыть или вступить") { submit(.previewSpace(address: trimmed, via: via), "") }
                    .disabled(trimmed.isEmpty)
            default: EmptyView()
            }
        } header: { Text(verbatim: choice.label) }
        .onAppear {
            if case .searchSpaces(let home, let query, _) = choice.action {
                server = home
                name = query
            }
            focused = true
        }
    }

    private func search() {
        submit(.searchSpaces(server: server, query: trimmed, next: nil), "")
    }
}
