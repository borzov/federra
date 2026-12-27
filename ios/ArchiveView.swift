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
                        Text(verbatim: post.sender).font(.caption.bold()).foregroundStyle(.blue)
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
                        post.protectionNotice
                        RichText(post: post)
                        if post.edited { Text("изменено").font(.caption) }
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
                    .textFieldStyle(.roundedBorder)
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
