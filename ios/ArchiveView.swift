import SwiftUI

extension ArchiveHit: Identifiable {
    public var id: String { target }
}

struct ArchiveView: View {
    let hit: ArchiveHit
    let timeline: Timeline
    var pinned = false
    var remote = false
    @Environment(\.dismiss) private var dismiss
    @State private var context: ArchiveHit?
    @State private var missing = false

    var body: some View {
        NavigationStack {
            List {
                if missing { Text("Исходное сообщение недоступно").foregroundStyle(.secondary) }
                let current = context ?? hit
                ForEach(current.posts, id: \.id) { post in
                    VStack(alignment: .leading, spacing: 5) {
                        HStack {
                            Text(verbatim: post.sender).font(.caption.bold()).foregroundStyle(.blue)
                            post.keySourceBadge
                        }
                        if let reply = post.replyTo {
                            Button("К исходному сообщению") {
                                Task {
                                    do {
                                        context = try await Task.detached { [timeline] in
                                            try timeline.archiveEvent(event: reply)
                                        }.value
                                        missing = false
                                    } catch { missing = true }
                                }
                            }.buttonStyle(.borderless)
                        }
                        post.timelineWarning
                        RichText(post: post)
                        HStack {
                            if post.edited { Text("изменено") }
                            if post.timestamp > 0 {
                                Text(Date(timeIntervalSince1970: Double(post.timestamp) / 1000), format: .dateTime.day().month().hour().minute())
                            }
                        }.font(.caption).foregroundStyle(.secondary)
                    }
                    .listRowBackground(post.id == current.target ? Color.yellow.opacity(0.25) : Color.clear)
                }
            }.id(context?.target ?? hit.target)
            .navigationTitle(pinned ? String(localized: "Закреплено") : remote ? String(localized: "Сервер") : String(localized: "Локальная история"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Готово") { dismiss() } }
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
                    if post.mine, post.readerCount > 0, !(people?.readers.isEmpty ?? true) {
                        Button { readers = true } label: {
                            ProfileRow(title: "Прочитали", symbol: "checkmark.circle", value: String(post.readerCount))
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
