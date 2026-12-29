import SwiftUI

struct MessageBatch: Identifiable {
    let id = UUID()
    let posts: [Post]

    init(posts: [Post], selected: Set<String>) {
        self.posts = posts.filter { selected.contains($0.id) }
    }

    var own: [String] { posts.filter(\.mine).map(\.id) }
    var canForward: Bool { !posts.isEmpty && posts.allSatisfy { $0.forwardable || $0.filename != nil } }
}

struct ForwardView: View {
    let session: Session
    let source: String
    let batch: MessageBatch
    let queued: (String) -> Void
    let rooms: [Chat]
    @Environment(\.dismiss) private var dismiss
    @State private var recipient: Chat?
    @State private var query = ""
    @State private var busy = false
    @State private var failure = false
    @State private var completed = 0
    @State private var omitCaption = Set<String>()
    private var sent: Bool { completed == batch.posts.count }

    private var choices: [Chat] {
        rooms.filter {
            !$0.invited && !$0.space && $0.id != source &&
            (query.isEmpty || $0.title.localizedCaseInsensitiveContains(query) || $0.id.contains(query))
        }
    }

    var body: some View {
        NavigationStack {
            Group {
                if let recipient {
                    preview(recipient)
                } else {
                    VStack(spacing: 0) {
                        DirectorySearch(query: $query).padding(.horizontal)
                        recipients.groupedScreen()
                    }.background(ChatStyle.surface)
                }
            }
            .navigationTitle(title)
            .toolbar { Button(sent ? String(localized: "Готово") : String(localized: "Отмена")) { dismiss() }.disabled(busy) }
            .interactiveDismissDisabled(busy)
        }
    }

    private var title: String {
        if batch.posts.count > 1 { return String(localized: "Переслать") }
        return batch.posts.first?.filename == nil ? String(localized: "Переслать текст") : String(localized: "Переслать файл")
    }

    private func preview(_ recipient: Chat) -> some View {
        List {
            Section("Получатель") {
                Text(verbatim: recipient.title).font(.headline)
                Text(verbatim: recipient.id).font(.caption)
                if !recipient.encrypted {
                    Text("Шифрование не подтверждено. Содержимое может быть видно серверу.").foregroundStyle(.orange)
                }
            }
            Section("От вашего имени, без ссылки на исходный чат") {
                ForEach(Array(batch.posts.enumerated()), id: \.element.id) { index, post in
                    VStack(alignment: .leading, spacing: 6) {
                        post.protectionNotice
                        Text(verbatim: post.filename ?? post.body)
                        if index < completed {
                            Label("В очереди на отправку", systemImage: "checkmark").font(.caption)
                        } else if let name = post.filename, post.body != name, !post.body.isEmpty {
                            let omitted = omitCaption.contains(post.id)
                            if !omitted { Text(verbatim: post.body).foregroundStyle(.secondary) }
                            Button(omitted ? String(localized: "Вернуть подпись") : String(localized: "Убрать подпись")) {
                                if omitted { omitCaption.remove(post.id) } else { omitCaption.insert(post.id) }
                            }.disabled(busy)
                        }
                    }
                }
            }
            if failure { Text("Проверьте исходное сообщение и чат назначения.").foregroundStyle(.red) }
            if busy { ProgressView() }
            if !sent {
                Button("Переслать") { send(to: recipient) }.disabled(busy)
            }
        }
    }

    private var recipients: some View {
        List {
            if choices.isEmpty { Text("Нет доступных чатов") }
            ForEach(choices, id: \.id) { chat in
                Button { recipient = chat } label: {
                    HStack {
                        ChatAvatar(room: chat, session: session, online: true, revision: nil, size: 44)
                        VStack(alignment: .leading) {
                            Text(verbatim: chat.title).font(.headline).foregroundStyle(.primary)
                            Text(verbatim: chat.id).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }
            }
        }
    }

    private func send(to chat: Chat) {
        guard !busy, !sent else { return }
        busy = true
        failure = false
        Task {
            defer { busy = false }
            do {
                for post in batch.posts.dropFirst(completed) {
                    let keepCaption = !omitCaption.contains(post.id)
                    _ = try await Task.detached { [session, source] in
                        if let name = post.filename {
                            let caption = keepCaption && post.body != name ? post.body : nil
                            return try session.forwardWithCaption(source: source, eventId: post.id, expectedName: name,
                                                                  caption: caption, destination: chat.id, allowPlaintext: !chat.encrypted)
                        }
                        return try session.forwardText(source: source, eventId: post.id, expected: post.body,
                                                destination: chat.id, allowPlaintext: !chat.encrypted)
                    }.value
                    completed += 1
                    queued(post.id)
                }
            } catch { failure = true }
        }
    }
}
