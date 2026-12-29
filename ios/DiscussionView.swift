import SwiftUI

struct DiscussionSelection: Identifiable {
    let id: String
    let reply: String?
}

struct DiscussionView: View {
    let session: Session
    let room: String
    let online: Bool
    let target: DiscussionSelection
    let revision: Int
    let sendHelp: String?
    let pending: [PendingMessage]
    @Environment(\.dismiss) private var dismiss
    @Environment(DraftWrites.self) private var writes
    @State private var history: [Post]? = []
    private var posts: [Post] { history ?? [] }
    @State private var loaded = false
    @State private var refresh = 0
    @State private var marking = false
    @State private var receiptFailed = false
    @State private var hasOlder = true
    @State private var loading = false
    @State private var pageFailed = false
    @State private var draft = Draft()
    @State private var sending = false
    @State private var saveFailed = false
    @State private var failure: String?
    @State private var bottom: String?
    @State private var composing = false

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
                            HStack {
                                RemotePortrait(session: session, room: room, user: post.sender, name: post.sender, size: 30)
                                Text(verbatim: post.sender).font(.caption.bold()).foregroundStyle(.blue)
                                post.keySourceBadge
                            }
                            if let id = post.replyTo {
                                Button { bottom = id } label: { quote(id) }
                                    .disabled(!posts.contains { $0.id == id })
                            }
                            RichText(post: post)
                            post.timelineWarning
                            if post.edited { Text("изменено").font(.caption).foregroundStyle(.secondary) }
                            if !post.mine {
                                Button("Упомянуть") {
                                    draft.text = appendMention(text: draft.text, sender: post.sender)
                                    save()
                                    composing = true
                                }.font(.caption).disabled(sending)
                            }
                            Button("Ответить") { reply(to: post) }.font(.caption)
                        }
                        .padding(12).frame(maxWidth: .infinity, alignment: .leading)
                        .background(post.id == target.id ? Color.blue.opacity(0.13) : Color(.systemBackground),
                                    in: RoundedRectangle(cornerRadius: 14))
                        .modifier(SwipeReply(enabled: loaded) { reply(to: post) })
                    }
                }.scrollTargetLayout().padding()
            }
            .scrollPosition(id: $bottom, anchor: .bottom)
            .background(Color(.systemGroupedBackground))
            .navigationTitle(String(localized: "Ветка · загружено ответов \(max(0, posts.count - 1))"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Готово") { dismiss() }.disabled(sending) }
            .interactiveDismissDisabled(sending)
            .safeAreaInset(edge: .bottom) {
                VStack {
                    DraftWarning(session: session).font(.caption)
                    composer
                }
            }
            .task(id: [revision, refresh]) { await load() }
        }
    }

    private func reply(to post: Post) {
        draft.reply = post.id
        save()
        composing = true
    }

    private func quote(_ id: String) -> some View {
        ReplyPreview(original: posts.first { $0.id == id })
    }

    private var composer: some View {
        VStack {
            if history == nil {
                Text("Ветка недоступна. Проверьте исходное сообщение.").foregroundStyle(.red).font(.caption)
            }
            if saveFailed {
                Text("Не удалось сохранить черновик.").foregroundStyle(.red).font(.caption)
            }
            if let failure { Text(failure).foregroundStyle(.red).font(.caption) }
            if let unread = posts.first?.threadUnread, unread > 0, let last = posts.last {
                if receiptFailed {
                    Text("Не удалось отметить ветку прочитанной. Проверьте последний ответ и соединение.")
                        .font(.caption).foregroundStyle(.red)
                }
                Button(String(localized: "Новых \(unread) · Прочитать лично")) {
                    markRead(last.id)
                }.disabled(marking).font(.callout)
            }
            if let sendHelp { SessionHelp(session: session, text: sendHelp) }
            if let last = pending.last {
                if let reason = last.reason { Text(verbatim: reason).font(.caption).foregroundStyle(.red) }
                Text(verbatim: (last.failed ? String(localized: "Ошибка отправки · ") : String(localized: "В очереди · ")) + last.body)
                    .font(.caption).lineLimit(1)
            }
            if let reply = draft.reply {
                HStack {
                    quote(reply)
                    Spacer()
                    Button("Отменить ответ", systemImage: "xmark") {
                        draft.reply = nil
                        save()
                    }.labelStyle(.iconOnly)
                }
            }
            let input = Binding(get: { draft }, set: { draft = $0; save() })
            HStack(alignment: .bottom, spacing: 2) {
                ComposerField(mentions: MentionRoom(session: session, room: room, online: online), draft: input, focused: $composing, placeholder: String(localized: "Сообщение в ветке"))
                Button("Отправить", systemImage: "arrow.up.circle.fill", action: send)
                    .labelStyle(.iconOnly).font(.title).frame(width: 44, height: 44)
                    .disabled(!canSubmit(body: draft.text, busy: sending))
            }
        }.disabled(!loaded || posts.isEmpty).padding(8).background(.bar)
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
            history = items
            if follow { bottom = items.last?.id }
            if initial {
                self.draft = Draft(text: draft?.text ?? "", reply: target.reply ?? draft?.reply, html: draft?.html)
                loaded = true
                if target.reply != nil { save() }
            }
        } catch {
            guard !Task.isCancelled else { return }
            history = nil
        }
    }

    private func save() {
        guard !writes.frozen else { return }
        do {
            try session.saveThreadDraftRich(id: room, root: target.id, text: draft.text, reply: draft.reply, html: draft.document.draftHtml())
            writes.observe(session)
            saveFailed = false
        } catch { saveFailed = true }
    }

    private func send() {
        let sent = draft
        guard !writes.frozen, sent.beginSend(&sending) else { return }
        writes.pendingSends += 1
        Task { [writes] in
            defer { writes.pendingSends -= 1; sending = false }
            do {
                _ = try await Task.detached { [session, room, target] in
                    try session.enqueueThreadRich(id: room, root: target.id, replyTo: sent.reply,
                                                  body: sent.text, html: sent.document.html())
                }.value
                failure = nil
                if draft == sent {
                    draft = Draft()
                    save()
                }
                refresh += 1
            } catch { failure = String(localized: "Не удалось добавить ответ в очередь.") }
        }
    }
}
