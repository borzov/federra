import SwiftUI

struct DiscussionSelection: Identifiable {
    let id: String
    let reply: String?
}

struct DiscussionView: View {
    let session: Session
    let room: String
    let target: DiscussionSelection
    let revision: Int
    let sendHelp: String?
    let pending: [PendingMessage]
    @Environment(\.dismiss) private var dismiss
    @State private var posts: [Post] = []
    @State private var loaded = false
    @State private var refresh = 0
    @State private var marking = false
    @State private var receiptFailed = false
    @State private var hasOlder = true
    @State private var loading = false
    @State private var pageFailed = false
    @State private var bodyText = ""
    @State private var reply: String?
    @State private var sending = false
    @State private var failure: String?
    @State private var bottom: String?
    @FocusState private var composing: Bool

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 10) {
                    if loaded && hasOlder {
                        Button(loading ? String(localized: "Загрузка…") : (pageFailed ? String(localized: "Повторить загрузку ответов") : String(localized: "Загрузить ответы"))) {
                            loadOlder()
                        }.disabled(loading).frame(maxWidth: .infinity)
                    }
                    ForEach(posts, id: \.id) { post in
                        VStack(alignment: .leading, spacing: 5) {
                            Text(verbatim: post.sender).font(.caption.bold()).foregroundStyle(.blue)
                            if let id = post.replyTo {
                                Button { bottom = id } label: { quote(id) }
                                    .disabled(!posts.contains { $0.id == id })
                            }
                            RichText(post: post)
                            post.protectionNotice
                            if post.edited { Text("изменено").font(.caption).foregroundStyle(.secondary) }
                            if !post.mine {
                                Button("Упомянуть") {
                                    bodyText = appendMention(text: bodyText, sender: post.sender)
                                    save()
                                    composing = true
                                }.font(.caption).disabled(sending)
                            }
                            Button("Ответить") {
                                reply = post.id
                                save()
                                composing = true
                            }.font(.caption).disabled(sending)
                        }
                        .padding(12).frame(maxWidth: .infinity, alignment: .leading)
                        .background(post.id == target.id ? Color.blue.opacity(0.13) : Color(.systemBackground),
                                    in: RoundedRectangle(cornerRadius: 14))
                    }
                }.scrollTargetLayout().padding()
            }
            .scrollPosition(id: $bottom, anchor: .bottom)
            .background(Color(.systemGroupedBackground))
            .navigationTitle(String(localized: "Ветка · загружено ответов ") + String(max(0, posts.count - 1)))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Готово") { dismiss() }.disabled(sending) }
            .interactiveDismissDisabled(sending)
            .safeAreaInset(edge: .bottom) { composer }
            .task(id: [revision, refresh]) { await load() }
        }
    }

    private func quote(_ id: String) -> some View {
        Text(verbatim: "↪ " + (posts.first { $0.id == id }?.protectedPreview ?? String(localized: "Недоступное сообщение")))
            .font(.caption).lineLimit(2).foregroundStyle(.secondary)
    }

    private var composer: some View {
        VStack {
            if let failure { Text(failure).foregroundStyle(.red).font(.caption) }
            if let unread = posts.first?.threadUnread, unread > 0, let last = posts.last {
                if receiptFailed {
                    Text("Не удалось отметить ветку прочитанной. Проверьте последний ответ и соединение.")
                        .font(.caption).foregroundStyle(.red)
                }
                Button(String(localized: "Новых ") + String(unread) + String(localized: " · Прочитать лично")) {
                    markRead(last.id)
                }.disabled(marking).font(.callout)
            }
            if let sendHelp { SessionHelp(session: session, text: sendHelp) }
            if let last = pending.last {
                if let reason = last.reason { Text(verbatim: reason).font(.caption).foregroundStyle(.red) }
                Text(verbatim: (last.failed ? String(localized: "Ошибка отправки · ") : String(localized: "В очереди · ")) + last.body)
                    .font(.caption).lineLimit(1)
            }
            if let reply {
                HStack {
                    quote(reply)
                    Spacer()
                    Button("Отменить ответ", systemImage: "xmark") {
                        self.reply = nil
                        save()
                    }.labelStyle(.iconOnly)
                }
            }
            MentionPicker(session: session, room: room, text: Binding(get: { bodyText }, set: {
                bodyText = $0
                save()
            }))
            HStack {
                TextField("Сообщение в ветке", text: Binding(get: { bodyText }, set: {
                    bodyText = $0
                    save()
                }), axis: .vertical)
                .textFieldStyle(.roundedBorder).lineLimit(1...5).focused($composing)
                Button("Отправить", systemImage: "arrow.up.circle.fill", action: send)
                    .labelStyle(.iconOnly).font(.title)
                    .disabled(bodyText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }.disabled(!loaded || sending || posts.isEmpty).padding().background(.bar)
    }

    private func markRead(_ event: String) {
        marking = true
        receiptFailed = false
        Task {
            defer { marking = false }
            do {
                try await Task.detached { [session, room, target] in
                    try session.markThreadRead(id: room, root: target.id, eventId: event)
                }.value
                refresh += 1
            } catch { receiptFailed = true }
        }
    }

    private func loadOlder() {
        loading = true
        pageFailed = false
        Task {
            defer { loading = false }
            do {
                hasOlder = try await Task.detached { [session, room, target] in
                    try session.loadOlderReplies(id: room, root: target.id)
                }.value
                refresh += 1
            } catch { pageFailed = true }
        }
    }

    private func load() async {
        let initial = !loaded
        do {
            let (items, draft) = try await Task.detached { [session, room, target] in
                let items = try session.threadHistory(id: room, root: target.id)
                let draft = initial ? try session.threadDraft(id: room, root: target.id) : nil
                return (items, draft)
            }.value
            guard !Task.isCancelled else { return }
            let follow = initial || bottom == posts.last?.id
            posts = items
            if follow { bottom = items.last?.id }
            if initial {
                bodyText = draft?.text ?? ""
                reply = target.reply ?? draft?.reply
                loaded = true
                if target.reply != nil { save() }
            }
        } catch {
            guard !Task.isCancelled else { return }
            posts = []
            failure = String(localized: "Ветка недоступна. Проверьте исходное сообщение.")
        }
    }

    private func save() {
        do { try session.saveThreadDraft(id: room, root: target.id, text: bodyText, reply: reply) }
        catch { failure = String(localized: "Не удалось сохранить черновик.") }
    }

    private func send() {
        sending = true
        Task {
            defer { sending = false }
            do {
                _ = try await Task.detached { [session, room, target, reply, bodyText] in
                    try session.enqueueThread(id: room, root: target.id, replyTo: reply, body: bodyText)
                }.value
                failure = nil
                bodyText = ""
                reply = nil
                save()
            } catch { failure = String(localized: "Не удалось добавить ответ в очередь.") }
        }
    }
}
