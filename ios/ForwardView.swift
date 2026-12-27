import SwiftUI

struct ForwardSelection: Identifiable {
    let post: Post
    var id: String { post.id }
}

struct ForwardView: View {
    let session: Session
    let source: String
    let post: Post
    let rooms: [Chat]
    @Environment(\.dismiss) private var dismiss
    @State private var recipient: Chat?
    @State private var query = ""
    @State private var busy = false
    @State private var failure = false
    @State private var sent = false
    @State private var keepCaption = true

    private var choices: [Chat] {
        rooms.filter {
            !$0.invited && !$0.space && $0.id != source &&
            (query.isEmpty || $0.title.localizedCaseInsensitiveContains(query) || $0.id.contains(query))
        }
    }

    var body: some View {
        NavigationStack {
            List {
                if let recipient {
                    Section("Получатель") {
                        Text(verbatim: recipient.title).font(.headline)
                        Text(verbatim: recipient.id).font(.caption)
                        if !recipient.encrypted {
                            Text("Шифрование не подтверждено. Содержимое может быть видно серверу.").foregroundStyle(.orange)
                        }
                    }
                    Section("От вашего имени, без ссылки на исходный чат") {
                        post.protectionNotice
                        Text(verbatim: post.filename ?? post.body)
                        if let name = post.filename, post.body != name, !post.body.isEmpty {
                            if keepCaption { Text(verbatim: post.body).foregroundStyle(.secondary) }
                            if !sent {
                                Button(keepCaption ? String(localized: "Убрать подпись") : String(localized: "Вернуть подпись")) {
                                    keepCaption.toggle()
                                }.disabled(busy)
                            }
                        }
                    }
                    if failure { Text("Проверьте исходное сообщение и чат назначения.").foregroundStyle(.red) }
                    if sent {
                        Label("В очереди на отправку", systemImage: "checkmark")
                    } else {
                        Button("Переслать") { send(to: recipient) }.disabled(busy)
                    }
                } else {
                    if choices.isEmpty { Text("Нет доступных чатов") }
                    ForEach(choices, id: \.id) { chat in
                        Button { recipient = chat } label: {
                            VStack(alignment: .leading) {
                                Text(verbatim: chat.title)
                                Text(verbatim: chat.id).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            }
            .navigationTitle(post.filename == nil ? String(localized: "Переслать текст") : String(localized: "Переслать файл"))
            .searchable(text: $query, prompt: String(localized: "Название или ID чата"))
            .toolbar { Button(sent ? String(localized: "Готово") : String(localized: "Отмена")) { dismiss() }.disabled(busy) }
            .interactiveDismissDisabled(busy)
        }
    }

    private func send(to chat: Chat) {
        guard !busy, !sent else { return }
        busy = true
        failure = false
        Task {
            defer { busy = false }
            do {
                _ = try await Task.detached { [session, source, post, keepCaption] in
                    if let name = post.filename {
                        let caption = keepCaption && post.body != name ? post.body : nil
                        return try session.forwardWithCaption(source: source, eventId: post.id, expectedName: name,
                                                              caption: caption, destination: chat.id, allowPlaintext: !chat.encrypted)
                    }
                    return try session.forwardText(source: source, eventId: post.id, expected: post.body,
                                            destination: chat.id, allowPlaintext: !chat.encrypted)
                }.value
                sent = true
            } catch { failure = true }
        }
    }
}
