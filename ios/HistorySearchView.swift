import SwiftUI

struct SearchFilters: Equatable {
    var text = ""
    var author = ""
    var day: Date?
    var filesOnly = false

    func query(calendar: Calendar = .current) -> HistoryQuery {
        let interval = day.flatMap { calendar.dateInterval(of: .day, for: $0) }
        func millis(_ date: Date) -> UInt64 { UInt64(max(0, date.timeIntervalSince1970 * 1000)) }
        return HistoryQuery(text: text.trimmingCharacters(in: .whitespacesAndNewlines),
                            author: author.trimmingCharacters(in: .whitespacesAndNewlines),
                            since: interval.map { millis($0.start) }, until: interval.map { millis($0.end) },
                            filesOnly: filesOnly)
    }
}

extension ActiveAccount {
    @MainActor
    func searchPage(for session: Session, fetch: () async throws -> HistoryPage) async throws -> HistoryPage? {
        guard client === session else { return nil }
        let result = try await fetch()
        return client === session && !Task.isCancelled ? result : nil
    }
}

struct HistoryScope: View {
    let remote: Bool
    let available: Bool
    let select: (Bool) -> Void
    @State private var confirm = false

    var body: some View {
        Picker("История", selection: Binding(get: { remote }, set: { server in
            if !server { select(false) } else if available { confirm = true }
        })) {
            Text("На устройстве").tag(false)
            Text("На сервере").tag(true).disabled(!available)
        }.pickerStyle(.segmented)
        .confirmationDialog("Отправить запрос серверу для чатов без шифрования", isPresented: $confirm) {
            Button("Отправить запрос серверу для чатов без шифрования") { if available { select(true) } }
            Button("Отмена", role: .cancel) {}
        }
    }
}

struct LocalHistorySearch {
    private var index: HistorySearch?
    private var running = false

    mutating func begin(_ create: @autoclosure () -> HistorySearch) -> HistorySearch {
        let current = index ?? create()
        index = current
        running = true
        return current
    }

    mutating func finish() { running = false }

    mutating func cancel() {
        guard running else { return }
        index?.cancel()
        index = nil
        running = false
    }
}

struct HistorySearchView: View {
    let account: ActiveAccount
    let session: Session
    let rooms: [Chat]
    @State var filters: SearchFilters
    let open: (Chat) -> Void
    @State private var local = LocalHistorySearch()
    @State private var request: Task<Void, Never>?
    @State private var page: HistoryPage?
    @State private var remote = false
    @State private var loading = false
    @State private var failure: String?
    @State private var context: ArchiveHit?
    @State private var timeline: Timeline?
    @State private var contextRoom: Chat?

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                ProfileBar(title: "Поиск везде") { Color.clear }
                DirectorySearch(query: $filters.text, placeholder: "Слово или автор").padding(.horizontal, 16)
                HistoryScope(remote: remote, available: !filters.query().text.isEmpty && rooms.contains { !$0.encrypted }) {
                    find(server: $0)
                }.padding(.horizontal, 16).padding(.top, 12).disabled(loading)
                results
            }.background(ChatStyle.surface)
            .scrollDismissesKeyboard(.immediately)
            .onChange(of: filters, initial: true) { find(server: false) }
            .onDisappear { request?.cancel(); local.cancel() }
            .sheet(item: $context) { hit in
                if let timeline, let room = contextRoom {
                    ArchiveView(hit: hit, timeline: timeline, remote: remote, session: session, room: room.id,
                                title: room.title, allowServer: !room.encrypted)
                }
            }
        }
    }

    private var results: some View {
        List {
            DisclosureGroup("Ещё") {
                TextField("Matrix ID автора", text: $filters.author)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                Toggle("Медиа и файлы", isOn: $filters.filesOnly)
                Toggle("Дата сообщения", isOn: Binding(
                    get: { filters.day != nil }, set: { filters.day = $0 ? Date() : nil }
                ))
                if let day = filters.day {
                    DatePicker("Дата", selection: Binding(get: { day }, set: { filters.day = $0 }),
                               displayedComponents: .date)
                }
            }
            let query = filters.query()
            if !query.text.isEmpty && query.author.isEmpty && !filters.filesOnly && filters.day == nil {
                let matches = rooms.filter { roomTitleMatches(title: $0.title, query: query.text) }
                if !matches.isEmpty {
                    Section("Чаты") {
                        ForEach(matches, id: \.id) { room in
                            Button { open(room) } label: {
                                HStack {
                                    ChatAvatar(room: room, session: session, online: true, revision: nil, size: 40)
                                    Text(verbatim: room.title).font(.headline)
                                }
                            }.buttonStyle(.plain)
                        }
                    }
                }
            }
            Section(remote ? String(localized: "Сервер") : String(localized: "Локальная история")) {
                if let failure { Text(failure).foregroundStyle(.red) }
                if let page {
                    if page.hits.isEmpty { Text("Ничего не найдено").foregroundStyle(.secondary) }
                    ForEach(page.hits, id: \.event) { hit in
                        Button { show(hit) } label: {
                            HStack(spacing: 12) {
                                RemotePortrait(session: session, room: hit.room, user: hit.sender, name: hit.sender, size: 44)
                                VStack(alignment: .leading, spacing: 3) {
                                    HStack {
                                        Text(verbatim: rooms.first { $0.id == hit.room }?.title ?? hit.room)
                                            .font(.callout.weight(.semibold)).lineLimit(2)
                                        Spacer(minLength: 4)
                                        if hit.timestamp > 0 {
                                            ChatStamp.label(Date(timeIntervalSince1970: Double(hit.timestamp) / 1000), now: Date())
                                                .font(.caption2).foregroundStyle(.secondary)
                                        }
                                    }
                                    Text(verbatim: hit.sender).font(.caption).foregroundStyle(.secondary)
                                    Text(verbatim: hit.preview).font(.subheadline).lineLimit(2)
                                }
                            }
                        }.buttonStyle(.plain).disabled(loading)
                    }
                    if page.more {
                        Button(remote ? String(localized: "Ещё с сервера") : String(localized: "Показать ещё")) {
                            find(server: remote, more: true)
                        }.disabled(loading)
                    }
                }
                if loading { ProgressView() }
            }
        }
        .groupedScreen().contentMargins(.top, 13, for: .scrollContent)
    }

    private func find(server: Bool, more: Bool = false) {
        request?.cancel()
        failure = nil
        let query = filters.query()
        if !more {
            local.cancel()
            page = nil
            remote = server
            loading = false
            guard !query.text.isEmpty || !query.author.isEmpty || filters.filesOnly || filters.day != nil else { return }
        }
        let ids = rooms.filter { !server || !$0.encrypted }.map(\.id)
        loading = true
        request = Task { [before = page?.hits.last, next = page?.next] in
            defer {
                if !Task.isCancelled {
                    local.finish()
                    loading = false
                }
            }
            do {
                if !server && !more { try await Task.sleep(for: .milliseconds(250)) }
                try Task.checkCancellation()
                let search = server ? nil : local.begin(HistorySearch(session: session))
                guard var result = try await account.searchPage(for: session, fetch: {
                    try await Task.detached { [session] in
                        if server { return try session.serverHistory(rooms: ids, query: query, next: next) }
                        guard let search else { throw CancellationError() }
                        return try search.local(rooms: ids, query: query, before: before)
                    }.value
                }) else { return }
                if more, let page {
                    var seen = Set(page.hits.map(\.event))
                    result.hits = page.hits + result.hits.filter { seen.insert($0.event).inserted }
                    result.contexts.merge(page.contexts) { _, existing in existing }
                }
                page = result
            } catch {
                if !Task.isCancelled {
                    failure = server ? String(localized: "Сервер не ответил или поиск недоступен.") : String(localized: "Не удалось открыть историю")
                }
            }
        }
    }

    private func show(_ hit: SearchHit) {
        guard let room = rooms.first(where: { $0.id == hit.room }) else { return }
        contextRoom = room
        let reader = Timeline(session: session, room: hit.room)
        timeline = reader
        if let cached = page?.contexts[hit.event] { context = cached; return }
        loading = true
        request = Task {
            let result = try? await Task.detached { try reader.archiveEvent(event: hit.event) }.value
            guard !Task.isCancelled, account.client === session else { return }
            loading = false
            if let result { context = result }
            else { failure = String(localized: "Исходное сообщение недоступно") }
        }
    }
}
