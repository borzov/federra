import SwiftUI

extension ArchiveHit: Identifiable {
    public var id: String { target }

    func matching(_ term: String, names: [String: String]) -> [Post] {
        guard !term.isEmpty else { return posts }
        return posts.filter {
            $0.protectedPreview.localizedCaseInsensitiveContains(term) || $0.sender.localizedCaseInsensitiveContains(term)
                || names[$0.sender]?.localizedCaseInsensitiveContains(term) == true
        }
    }
}

struct ArchiveView: View {
    let hit: ArchiveHit
    let timeline: Timeline
    var pinned = false
    var remote = false
    let session: Session
    let room: String
    var title: String?
    var people: RoomPeople?
    var allowServer = false
    @State private var context: ArchiveHit?
    @State private var query = ""
    @State private var selected: String?
    @State private var failure: String?
    @State private var loading = false
    @State private var serverHit: ArchiveHit?
    @State private var request: Task<Void, Never>?

    private var current: ArchiveHit { context ?? serverHit ?? hit }

    var body: some View {
        VStack(spacing: 0) {
            ProfileBar(title: pinned ? "Закреплено" : remote ? "Сервер" : "История") { Color.clear }
            if !pinned {
                DirectorySearch(query: $query, placeholder: "Слово или автор")
                    .padding(.horizontal, 16)
                    .onSubmit { if !remote && serverHit == nil && matches.isEmpty { lookup() } }
                if !remote {
                    HistoryScope(remote: serverHit != nil, available: allowServer && !term.isEmpty) { server in
                        if server { lookup(server: true) } else { reset() }
                    }.disabled(loading).padding(.horizontal, 16).padding(.top, 12)
                }
            }
            ScrollViewReader { reader in
                ScrollView {
                    VStack(alignment: .leading, spacing: 8) {
                        Text(verbatim: title ?? room).font(.footnote.weight(.semibold)).foregroundStyle(.secondary)
                            .padding(.horizontal, 12)
                        if let failure { Text(failure).font(.footnote).foregroundStyle(.red) }
                        if loading { ProgressView().frame(maxWidth: .infinity) }
                        let posts = matches
                        if posts.isEmpty { Text("Ничего не найдено").foregroundStyle(.secondary) }
                        InsetCard {
                            ForEach(posts) { post in
                                if post.id != posts.first?.id { Divider().padding(.leading, 64) }
                                row(post).id(post.id)
                            }
                        }
                        if posts.count > 1 {
                            Text("Нажмите на сообщение, чтобы раскрыть его.").font(.footnote).foregroundStyle(.secondary)
                                .padding(.horizontal, 12)
                        }
                    }.padding(.horizontal, 16).padding(.vertical, 22)
                }
                .onChange(of: current.target, initial: true) { _, id in reader.scrollTo(id, anchor: .center) }
                .scrollDismissesKeyboard(.interactively)
            }
        }
        .background(ChatStyle.surface)
        .onChange(of: query) { reset() }
        .onDisappear { request?.cancel(); loading = false }
    }

    private var term: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var matches: [Post] {
        if context != nil || serverHit != nil { return current.posts }
        return hit.matching(term, names: people?.names ?? [:])
    }

    private func row(_ post: Post) -> some View {
        let name = people?.names[post.sender] ?? (post.mine ? String(localized: "Вы") : post.sender)
        let expanded = post.id == (selected ?? current.target)
        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 11) {
                RemotePortrait(session: session, room: room, user: post.sender, name: name, size: 40)
                VStack(alignment: .leading, spacing: 3) {
                    HStack {
                        Text(verbatim: name).font(.callout.weight(.semibold)).lineLimit(2)
                        post.keySourceBadge
                        Spacer(minLength: 0)
                        if !expanded, post.timestamp > 0 {
                            let date = Date(timeIntervalSince1970: Double(post.timestamp) / 1000)
                            ChatStamp.label(date, now: Date()).font(.caption2).foregroundStyle(.secondary)
                        }
                    }
                    if expanded { post.timelineWarning } else {
                        Text(verbatim: post.protectedPreview).lineLimit(2).font(.subheadline).foregroundStyle(.secondary)
                    }
                }.frame(maxWidth: .infinity, alignment: .leading)
            }
            if expanded {
                VStack(alignment: .leading, spacing: 5) {
                    if let reply = post.replyTo {
                        Button("К исходному сообщению") { lookup(reply: reply) }.disabled(loading)
                    }
                    RichText(post: post)
                    HStack {
                        if post.edited { Text("изменено") }
                        if post.timestamp > 0 {
                            Text(Date(timeIntervalSince1970: Double(post.timestamp) / 1000), format: .dateTime.day().month().hour().minute())
                        }
                    }.font(.caption).foregroundStyle(.secondary)
                }.padding(.leading, 51)
            }
        }
        .padding(.horizontal, 13).padding(.vertical, 10)
        .background(expanded ? Color.accentColor.opacity(0.07) : Color.clear)
        .contentShape(Rectangle())
        .onTapGesture { selected = post.id }
        .accessibilityAction(named: "Открыть") { selected = post.id }
    }

    private func reset() {
        request?.cancel()
        context = nil
        serverHit = nil
        failure = nil
        loading = false
        selected = nil
    }

    private func lookup(reply: String? = nil, server: Bool = false) {
        guard !loading, reply != nil || !term.isEmpty, !server || allowServer else { return }
        failure = nil
        loading = true
        request = Task { [term, from = context?.target] in
            defer { if !Task.isCancelled { loading = false } }
            do {
                let result = try await Task.detached { [timeline, session, room] () -> ArchiveHit? in
                    if let reply { return try timeline.archiveEvent(event: reply) }
                    if server {
                        let page = try session.serverHistory(rooms: [room], query: SearchFilters(text: term).query(), next: nil)
                        return page.hits.first.flatMap { page.contexts[$0.event] }
                    }
                    return try timeline.archiveSearch(query: term, from: from, older: true)
                }.value
                guard !Task.isCancelled else { return }
                guard let result else { failure = String(localized: "Не найдено"); return }
                selected = nil
                context = server ? nil : result
                if server { serverHit = result }
            } catch {
                if !Task.isCancelled { failure = String(localized: "Не удалось открыть историю") }
            }
        }
    }
}

struct MessageSearch: View {
    let timeline: Timeline
    let show: (ArchiveHit) -> Void
    @Binding var found: String?
    @State private var query = ""
    @State private var status: String?
    @State private var searching = false
    @State private var request: Task<Void, Never>?

    var body: some View {
        VStack {
            HStack {
                TextField("Поиск по истории чата", text: $query)
                    .textFieldStyle(.plain).padding(9).background(Color(.secondarySystemFill), in: RoundedRectangle(cornerRadius: 11))
                    .onChange(of: query) { request?.cancel(); searching = false; found = nil; status = nil }
                    .onSubmit { find(older: true) }
                if searching { ProgressView() }
                Button("Предыдущее совпадение", systemImage: "arrow.up") { find(older: true) }
                Button("Следующее совпадение", systemImage: "arrow.down") { find(older: false) }
            }.labelStyle(.iconOnly)
            if let status { Text(status).font(.caption) }
        }.padding(8).background(.bar)
        .onDisappear { request?.cancel() }
    }

    private func find(older: Bool) {
        guard !searching, !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        searching = true
        status = nil
        request = Task {
            defer { if !Task.isCancelled { searching = false } }
            do {
                let hit = try await Task.detached { [timeline, query, found] in
                    try timeline.archiveSearch(query: query, from: found, older: older)
                }.value
                guard !Task.isCancelled else { return }
                if let hit { show(hit) } else { status = String(localized: "Не найдено") }
            } catch {
                if !Task.isCancelled { status = String(localized: "Не удалось открыть историю") }
            }
        }
    }
}

extension Post: Identifiable {}

struct MessageDetails: View {
    let session: Session
    let room: String
    let post: Post
    let revision: Int
    let people: RoomPeople?
    let rooms: [Chat]
    @State private var readers = false
    @State private var batch: MessageBatch?
    @Environment(\.dismiss) private var dismiss
    @State private var event: EventInspection?
    @State private var unavailable = false

    var body: some View {
        NavigationStack {
            List {
                Section {
                    HStack {
                        RemotePortrait(session: session, room: room, user: post.sender, name: post.sender, size: 44)
                        VStack(alignment: .leading) {
                            Text(verbatim: people?.names[post.sender] ?? post.sender).font(.headline)
                            Text(Date(timeIntervalSince1970: Double(post.timestamp) / 1000),
                                 format: .dateTime.day().month().year().hour().minute().second())
                                .font(.subheadline).foregroundStyle(.secondary)
                        }
                    }
                    post.protectionNotice
                    RichText(post: post)
                }
                Section {
                    if post.mine, people != nil, post.readerCount > 0 || post.activityCount > 0 {
                        Button { readers = true } label: {
                            ProfileRow(title: post.activityCount > post.readerCount ? "Активность" : "Прочитали",
                                       symbol: "checkmark.circle", value: String(max(post.readerCount, post.activityCount)))
                        }
                    }
                    if !post.undecrypted {
                        Button { UIPasteboard.general.string = post.body } label: {
                            ProfileRow(title: "Скопировать", symbol: "square.on.square")
                        }
                    }
                    if post.forwardable || post.filename != nil {
                        Button { batch = MessageBatch(posts: [post], selected: [post.id]) } label: {
                            ProfileRow(title: "Переслать", symbol: "arrowshape.turn.up.right")
                        }
                    }
                }.buttonStyle(.plain).listRowInsets(EdgeInsets())
                if let event {
                    if !event.versions.isEmpty {
                        Section("История правок") {
                            ForEach(event.versions, id: \.eventId) { version in
                                VStack(alignment: .leading, spacing: 6) {
                                    if version.eventId == event.eventId {
                                        Text("Исходная").font(.caption.bold())
                                    }
                                    Text(verbatim: version.body).textSelection(.enabled)
                                    Text(Date(timeIntervalSince1970: Double(version.timestamp) / 1000),
                                         format: .dateTime.day().month().year().hour().minute().second())
                                        .font(.caption).foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                    DisclosureGroup("Исходный код события") {
                        Text(verbatim: event.sourceJson).font(.system(.caption, design: .monospaced))
                            .textSelection(.enabled)
                    }
                    Text("Доступны только сообщения из кэша этого устройства. История может быть неполной.")
                        .font(.footnote).foregroundStyle(.secondary)
                } else if unavailable {
                    Text("Исходное сообщение недоступно")
                } else { ProgressView() }
            }
            .navigationTitle("Сведения о сообщении").groupedScreen()
            .sheet(isPresented: $readers) { ReaderList(session: session, room: room, post: post, people: people) }
            .sheet(item: $batch) { batch in
                ForwardView(session: session, source: room, batch: batch, queued: { _ in }, rooms: rooms)
            }
            .toolbar { Button("Готово") { dismiss() } }
            .task(id: revision) {
                let result = try? await Task.detached { [session, room, post] in
                    try session.inspectEvent(roomId: room, eventId: post.id)
                }.value
                guard !Task.isCancelled else { return }
                event = result
                unavailable = result == nil
            }
        }
    }
}
