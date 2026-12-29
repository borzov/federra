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

struct HistorySearchView: View {
    let account: ActiveAccount
    let session: Session
    let rooms: [Chat]
    @State var filters: SearchFilters
    let open: (Chat) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var search: HistorySearch?
    @State private var request: Task<Void, Never>?
    @State private var page: HistoryPage?
    @State private var remote = false
    @State private var loading = false
    @State private var failure: String?
    @State private var context: ArchiveHit?
    @State private var timeline: Timeline?

    var body: some View {
        NavigationStack {
            List {
                DirectorySearch(query: $filters.text, placeholder: "Сообщения")
                    .listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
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
                if !query.text.isEmpty && rooms.contains(where: { !$0.encrypted }) {
                    Button {
                        find(server: !remote)
                    } label: {
                        if remote { Label("Локальная история", systemImage: "iphone") }
                        else { Label("Отправить запрос серверу для чатов без шифрования", systemImage: "network") }
                    }.disabled(loading)
                }
                Section(remote ? String(localized: "Сервер") : String(localized: "Локальная история")) {
                    if let failure { Text(failure).foregroundStyle(.red) }
                    if let page {
                        if page.hits.isEmpty { Text("Ничего не найдено").foregroundStyle(.secondary) }
                        ForEach(page.hits, id: \.event) { hit in
                            Button { show(hit) } label: {
                                HStack(spacing: 12) {
                                    RemotePortrait(session: session, room: hit.room, user: hit.sender, name: hit.sender, size: 44)
                                    VStack(alignment: .leading, spacing: 4) {
                                    Text(verbatim: rooms.first { $0.id == hit.room }?.title ?? hit.room).font(.headline)
                                    Text(verbatim: hit.sender).font(.caption).foregroundStyle(.secondary)
                                    Text(verbatim: hit.preview).lineLimit(3)
                                    Text(Date(timeIntervalSince1970: Double(hit.timestamp) / 1000), style: .date)
                                        .font(.caption).foregroundStyle(.secondary)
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
            .navigationTitle("Поиск везде").groupedScreen()
            .toolbar { Button("Готово") { dismiss() } }
            .scrollDismissesKeyboard(.immediately)
            .onChange(of: filters, initial: true) { find(server: false) }
            .onDisappear { request?.cancel(); search?.cancel() }
            .sheet(item: $context) { hit in
                if let timeline { ArchiveView(hit: hit, timeline: timeline, remote: remote) }
            }
        }
    }

    private func find(server: Bool, more: Bool = false) {
        request?.cancel()
        failure = nil
        let query = filters.query()
        if !more {
            search?.cancel()
            search = nil
            page = nil
            remote = server
            loading = false
            guard !query.text.isEmpty || !query.author.isEmpty || filters.filesOnly || filters.day != nil else { return }
            if !server { search = HistorySearch(session: session) }
        }
        let ids = rooms.filter { !server || !$0.encrypted }.map(\.id)
        loading = true
        request = Task { [search, before = page?.hits.last, next = page?.next] in
            defer { if !Task.isCancelled { loading = false } }
            do {
                if !server && !more { try await Task.sleep(for: .milliseconds(250)) }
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
