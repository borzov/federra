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
    let people: RoomPeople?
    @Environment(\.colorScheme) private var scheme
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
            VStack(spacing: 0) {
                ScrollViewReader { reader in
                    ChatScrollView(reader: reader, bottom: $bottom, last: posts.last?.id) {
                        LazyVStack(alignment: .leading, spacing: 10) {
                            if loaded && hasOlder {
                                Button(loading ? String(localized: "Загрузка…") : (pageFailed ? String(localized: "Повторить загрузку ответов") : String(localized: "Загрузить ответы"))) {
                                    loadOlder()
                                }.disabled(loading).frame(maxWidth: .infinity)
                            }
                            ForEach(posts, id: \.id) { post in
                                entry(post)
                            }
                        }.scrollTargetLayout().padding()
                    }
                }
                VStack {
                    DraftWarning(session: session).font(.caption)
                    composer
                }
            }
            .background(Color(.systemGroupedBackground))
            .navigationTitle("Ветка")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Готово") { dismiss() }.disabled(sending) }
            .interactiveDismissDisabled(sending)
            .task(id: [revision, refresh]) { await load() }
        }
    }

    private func entry(_ post: Post) -> some View {
        let root = post.id == target.id
        let name = people?.names[post.sender] ?? post.sender
        return HStack(alignment: .bottom, spacing: 7) {
            if !root && !post.mine {
                RemotePortrait(session: session, room: room, user: post.sender, name: name, size: 32)
            }
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Text(verbatim: name).font(.subheadline.weight(.semibold)).lineLimit(1)
                        .foregroundStyle(root ? .primary : ChatStyle.author(post.sender, scheme: scheme))
                    Menu {
                        Button("Ответить", systemImage: "arrowshape.turn.up.left") { reply(to: post) }
                        if !post.mine {
                            Button("Упомянуть", systemImage: "at") {
                                draft.text = appendMention(text: draft.text, sender: post.sender)
                                save()
                                composing = true
                            }
                        }
                    } label: {
                        Label("Ещё", systemImage: "ellipsis").labelStyle(.iconOnly)
                            .padding(12).contentShape(Rectangle()).padding(-12)
                    }.disabled(sending)
                }
                if let id = post.replyTo {
                    Button { bottom = id } label: { quote(id) }
                        .disabled(!posts.contains { $0.id == id })
                }
                post.timelineWarning
                HStack(alignment: .bottom, spacing: 6) {
                    RichText(post: post)
                    MessageStatus(session: session, room: room, post: post,
                                  date: Date(timeIntervalSince1970: Double(post.timestamp) / 1000), people: people)
                }
            }
            .padding(.horizontal, 11).padding(.vertical, 8)
            .frame(maxWidth: root ? .infinity : nil, alignment: .leading)
            .background(post.mine && !root ? outgoingBubble(scheme) : ChatStyle.paper, in: RoundedRectangle(cornerRadius: 18))
            .modifier(SwipeReply(enabled: loaded && !sending) { reply(to: post) })
        }
        .frame(maxWidth: .infinity, alignment: post.mine ? .trailing : .leading)
    }

    private func reply(to post: Post) {
        draft.reply = post.id
        save()
        composing = true
    }

    private func quote(_ id: String) -> some View {
        let post = posts.first { $0.id == id }
        return ReplyPreview(original: post, author: post.flatMap { people?.names[$0.sender] })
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
            if let sendHelp = people?.sendHelp { SessionHelp(session: session, text: sendHelp) }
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
