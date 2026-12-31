import SwiftUI

func showAuthor(sender: String, direct: Bool, peer: String?, joined: UInt64) -> Bool {
    !direct || joined != 2 || sender != peer
}

struct ChatViewport: Equatable {
    let height: CGFloat
    let atEnd: Bool

    func shouldFollow(from previous: Self, dragging: Bool) -> Bool {
        !dragging && previous.atEnd && previous.height > height && height > 0 && !atEnd
    }
}

struct ChatScrollView<Content: View>: View {
    let reader: ScrollViewProxy
    @Binding var bottom: String?
    let last: String?
    @ViewBuilder let content: () -> Content
    @State private var viewport: ChatViewport?
    @GestureState private var dragging = false

    var body: some View {
        ScrollView {
            content()
                .onGeometryChange(for: ChatViewport?.self) { proxy in
                    guard let bounds = proxy.bounds(of: .scrollView) else { return nil }
                    return ChatViewport(height: bounds.height, atEnd: proxy.size.height <= bounds.maxY + 1)
                } action: { current in
                    defer { viewport = current }
                    // The bottom ID may already have changed by the time the viewport shrinks.
                    if let current, let viewport, let last, current.shouldFollow(from: viewport, dragging: dragging) {
                        reader.scrollTo(last, anchor: .bottom)
                    }
                }
        }
        .simultaneousGesture(DragGesture().updating($dragging) { _, active, _ in active = true })
        .scrollDismissesKeyboard(.interactively)
        .defaultScrollAnchor(bottom == nil || bottom == last ? .bottom : nil)
        .scrollPosition(id: $bottom, anchor: .bottom)
    }
}

enum HistoryEdge {
    static func needsPage(top: CGFloat, viewport: CGFloat) -> Bool {
        viewport > 0 && top >= -viewport / 2
    }

    static func stalled(previous: String?, next: String?, more: Bool) -> Bool {
        more && previous == next
    }
}

struct ReplyPreview: View {
    let original: Post?
    var author: String?
    var tint: Color = .blue

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: author ?? original?.sender ?? String(localized: "Ответ на сообщение"))
                .font(.subheadline.bold()).foregroundStyle(tint).lineLimit(1)
            Text(verbatim: original?.protectedPreview ?? String(localized: "Исходное сообщение недоступно"))
                .font(.subheadline).foregroundStyle(.primary).lineLimit(2)
        }
        .padding(.vertical, 5).padding(.horizontal, 9)
        .background(tint.opacity(0.09))
        .overlay(alignment: .leading) { Rectangle().fill(tint).frame(width: 3) }
        .clipShape(RoundedRectangle(cornerRadius: 6))
    }
}

struct MessageLayout {
    let date: Date
    let showDate: Bool
    let continued: Bool

    init(previous: Post?, post: Post, unread: Bool, calendar: Calendar = .current) {
        date = Date(timeIntervalSince1970: Double(post.timestamp) / 1000)
        guard let previous, previous.timestamp > 0, post.timestamp > 0 else {
            showDate = post.timestamp > 0
            continued = false
            return
        }
        let prior = Date(timeIntervalSince1970: Double(previous.timestamp) / 1000)
        showDate = !calendar.isDate(prior, inSameDayAs: date)
        continued = previous.system == nil && post.system == nil && !showDate && !unread && post.sender == previous.sender && post.mine == previous.mine
            && post.timestamp >= previous.timestamp && post.timestamp - previous.timestamp < 300_000
            && previous.reactions.isEmpty && post.replyTo == nil && previous.threadRoot == post.threadRoot
            && previous.threadReplies == 0 && post.threadReplies == 0 && previous.poll == nil && post.poll == nil
    }
}

extension Post {
    var acceptsReadReceipt: Bool {
        if case .membership = system { return false }
        return true
    }

    func readBy(_ readers: [String]) -> ArraySlice<String> {
        readers.prefix(Int(clamping: readerCount))
    }

    func wroteLater(_ activity: [String], readers: [String]) -> [String] {
        guard activityCount > readerCount else { return [] }
        let confirmed = Set(readBy(readers))
        return activity.prefix(Int(clamping: activityCount)).filter { !confirmed.contains($0) }
    }
}

struct ReaderList: View {
    let session: Session
    let room: String
    let post: Post
    let people: RoomPeople?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            let readers = people?.readers ?? []
            let later = post.wroteLater(people?.activity ?? [], readers: readers)
            List {
                if later.isEmpty {
                    rows(post.readBy(readers))
                } else {
                    if post.readerCount > 0 {
                        Section("Прочитали") { rows(post.readBy(readers)) }
                    }
                    Section("Написали позже") { rows(later[...]) }
                }
            }
            .navigationTitle(later.isEmpty ? String(localized: "Прочитали") : String(localized: "Активность")).groupedScreen()
            .toolbar { Button("Готово") { dismiss() } }
        }
    }

    private func rows(_ ids: ArraySlice<String>) -> some View {
        ForEach(ids, id: \.self) { id in
            PersonRow(session: session, room: room, id: id, name: people?.names[id] ?? id)
                .listRowInsets(EdgeInsets(top: 0, leading: 14, bottom: 0, trailing: 14))
        }
    }
}

struct MessageStatus: View {
    let session: Session
    let room: String
    let post: Post
    let date: Date
    let people: RoomPeople?
    @AppStorage("chat.readers") private var readers = true
    @Environment(\.colorScheme) private var scheme
    @State private var showingReaders = false

    var body: some View {
        HStack(spacing: 4) {
            if post.pinned { Image(systemName: "pin.fill").accessibilityLabel("Закреплено") }
            if post.edited { Text("изменено") }
            post.keySourceBadge
            Text(date, style: .time)
            if post.mine {
                if (post.seen || post.activityCount > 0) && readers {
                    Button {
                        showingReaders = true
                    } label: {
                        HStack(spacing: -6) {
                            Image(systemName: "checkmark")
                            if post.seen { Image(systemName: "checkmark") }
                        }
                        .padding(10).contentShape(Rectangle()).padding(-10)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(post.activityCount > post.readerCount ? Text("Активность") : Text("Прочитали"))
                    .accessibilityValue(String(max(post.readerCount, post.activityCount)))
                    .sheet(isPresented: $showingReaders) {
                        ReaderList(session: session, room: room, post: post, people: people)
                            .presentationDetents([.medium, .large])
                    }
                } else {
                    Image(systemName: "checkmark").accessibilityLabel("Отправлено")
                }
            }
        }
        .font(.caption2).monospacedDigit()
        .foregroundStyle(post.mine ? (scheme == .dark ? Color.mint : Color(red: 0.14, green: 0.44, blue: 0.32)) : Color.secondary)
    }
}

enum UnreadJump: Equatable {
    case message(String, Int)
    case earlier(Int)

    init?(posts: [Post], first: String?, badge: UInt64, hasOlder: Bool) {
        if let first, let start = posts.firstIndex(where: { $0.id == first }) {
            self = .message(first, posts[start...].filter { $0.system == nil && !$0.mine && $0.threadRoot == nil }.count)
        } else if hasOlder && badge > 0 {
            self = .earlier(Int(clamping: badge))
        } else {
            return nil
        }
    }

    var count: Int {
        switch self {
        case .message(_, let count), .earlier(let count): return count
        }
    }
}

func readingPosition(_ visible: String?, old: [Post], new: [Post], older: Bool) -> String? {
    guard let visible, older || visible != old.last?.id else { return new.last?.id }
    if new.contains(where: { $0.id == visible }) { return visible }
    guard let index = old.firstIndex(where: { $0.id == visible }) else { return new.last?.id }
    let live = Set(new.map(\.id))
    return old[index...].first(where: { live.contains($0.id) })?.id ?? new.last?.id
}

struct PinRequest: Equatable {
    var room: String
    var ids: [String]
    var missing: [String]
    var blocked: [String]

    func visible(_ local: [Post], response: (PinRequest, PinnedPosts)?) -> [Post] {
        var items = [String: Post]()
        if let (request, result) = response, request == self {
            for post in result.posts where missing.contains(post.id) { items[post.id] = post }
        }
        for post in local { items[post.id] = post }
        return ids.reversed().compactMap { items.removeValue(forKey: $0) }.filter { !blocked.contains($0.sender) }
    }
}

struct RoomPins: View {
    let session: Session
    let timeline: Timeline
    let room: String
    @State private var pins: PinnedPosts?
    @State private var selection: ArchiveHit?

    var body: some View {
        List {
            if let pins {
                if pins.incomplete { Text("Часть закреплённых сообщений недоступна").foregroundStyle(.secondary) }
                if pins.posts.isEmpty && !pins.incomplete { ContentUnavailableView("Ничего не найдено", systemImage: "pin") }
                ForEach(pins.posts, id: \.id) { post in
                    Button {
                        selection = ArchiveHit(posts: [post], target: post.id)
                    } label: {
                        HStack(spacing: 12) {
                            RemotePortrait(session: session, room: room, user: post.sender, name: post.sender, size: 44)
                            VStack(alignment: .leading, spacing: 4) {
                                Text(verbatim: post.sender).font(.subheadline.bold()).lineLimit(1)
                                Text(verbatim: post.protectedPreview).lineLimit(3).foregroundStyle(.primary)
                            }
                        }
                    }.buttonStyle(.plain)
                }
            } else { ProgressView() }
        }
        .navigationTitle("Закреплённые").groupedScreen()
        .task {
            let result = try? await Task.detached { [session, room] in try session.fetchPinnedPosts(id: room) }.value
            guard !Task.isCancelled else { return }
            pins = result ?? PinnedPosts(posts: [], incomplete: true)
        }
        .sheet(item: $selection) { ArchiveView(hit: $0, timeline: timeline, pinned: true, session: session, room: room) }
    }
}

struct PinnedBar: View {
    let session: Session
    let timeline: Timeline
    let page: History
    let request: PinRequest
    let online: Bool
    let jump: (String) -> Void
    @State private var response: (PinRequest, PinnedPosts)?
    @State private var selection: ArchiveHit?

    var body: some View {
        let local = page.posts.filter(\.pinned) + page.pinnedPosts
        let items = request.visible(local, response: response)
        let result = response?.0 == request ? response?.1 : nil
        let unavailable = !request.missing.isEmpty && (result?.incomplete ?? !online)
        HStack {
            if let first = items.first {
                Button { open(first) } label: {
                    HStack {
                        RoundedRectangle(cornerRadius: 2).fill(.blue).frame(width: 3, height: 32)
                        VStack(alignment: .leading, spacing: 2) {
                            Label("Закреплено", systemImage: "pin.fill").font(.caption.bold())
                            Text(verbatim: preview(first)).lineLimit(1).foregroundStyle(.primary)
                        }
                        Spacer(minLength: 0)
                    }
                    .frame(minHeight: 44).contentShape(Rectangle())
                }
                if items.count > 1 || unavailable {
                    Menu {
                        ForEach(items, id: \.id) { post in
                            Button { open(post) } label: { Text(verbatim: preview(post)) }
                        }
                        if unavailable { notice }
                    } label: {
                        Image(systemName: "ellipsis.circle").frame(width: 44, height: 44)
                    }.accessibilityLabel("Закреплено")
                }
            } else if unavailable {
                notice
            } else if !request.missing.isEmpty && result == nil {
                ProgressView().controlSize(.small).accessibilityLabel("Закреплено")
            }
        }
        .font(.subheadline).lineLimit(1).padding(.horizontal)
        .task(id: online && !request.missing.isEmpty && result == nil ? request : nil) {
            guard online, !request.missing.isEmpty, result == nil else { return }
            let data = try? await Task.detached(priority: .utility) { [session, request] in
                try session.fetchPinnedPosts(id: request.room)
            }.value
            guard !Task.isCancelled else { return }
            response = (request, data ?? PinnedPosts(posts: [], incomplete: true))
        }
        .onChange(of: online) { _, connected in
            if connected && result?.incomplete == true { response = nil }
        }
        .onChange(of: items) { _, current in
            if let selection, !current.contains(where: { $0.id == selection.target }) { self.selection = nil }
        }
        .sheet(item: $selection) { hit in
            if let post = items.first(where: { $0.id == hit.target }) {
                ArchiveView(hit: ArchiveHit(posts: [post], target: post.id), timeline: timeline, pinned: true, session: session, room: request.room, people: page.people)
            }
        }
    }

    @ViewBuilder private var notice: some View {
        Text("Часть закреплённых сообщений недоступна").foregroundStyle(.secondary)
        if online { Button("Повторить") { response = nil }.frame(minHeight: 44) }
    }

    private func preview(_ post: Post) -> String {
        post.protectedPreview.prefix(100).split(whereSeparator: \.isNewline).joined(separator: " ")
    }

    private func open(_ post: Post) {
        if page.posts.contains(where: { $0.id == post.id }) {
            jump(post.id)
        } else {
            selection = ArchiveHit(posts: [post], target: post.id)
        }
    }
}

struct SwipeReply: ViewModifier {
    let enabled: Bool
    let reply: () -> Void
    @Environment(\.layoutDirection) private var direction
    @GestureState private var distance: CGFloat = 0

    static func progress(_ delta: CGSize, rtl: Bool) -> CGFloat {
        let x = rtl ? delta.width : -delta.width
        guard x > abs(delta.height) * 2 else { return 0 }
        return min(x, 72)
    }

    func body(content: Content) -> some View {
        let rtl = direction == .rightToLeft
        content
            .offset(x: rtl ? distance : -distance)
            .background(alignment: .trailing) {
                Image(systemName: "arrowshape.turn.up.left.fill")
                    .foregroundStyle(.tint).padding(12).opacity(min(distance / 52, 1))
                    .accessibilityHidden(true)
            }
            .simultaneousGesture(DragGesture(minimumDistance: 24, coordinateSpace: .global)
                .updating($distance) { value, state, _ in
                    if enabled { state = Self.progress(value.translation, rtl: rtl) }
                }
                .onEnded { value in
                    if enabled && Self.progress(value.translation, rtl: rtl) >= 52 { reply() }
                })
    }
}

struct ReactionBar: View {
    let reactions: [Reaction]
    let informed: Bool
    let toggle: (String) -> Void
    let more: () -> Void
    @State private var confirm: Reaction?

    var body: some View {
        HStack(spacing: 4) {
            ForEach(reactions.prefix(4), id: \.key) { item in
                Button {
                    if informed { toggle(item.key) } else { confirm = item }
                } label: {
                    HStack(spacing: 3) {
                        Text(verbatim: item.key).lineLimit(1)
                        Text(String(item.count)).font(.caption.weight(.semibold))
                        if item.mine { Image(systemName: "checkmark").font(.caption2.bold()) }
                    }
                    .padding(.horizontal, 8).frame(minHeight: 32)
                    .background(Color.accentColor.opacity(item.mine ? 0.23 : 0.09), in: Capsule())
                }
                .accessibilityLabel(Text(verbatim: item.mine ? String(localized: "Убрать реакцию \(item.key)") : item.key))
                .accessibilityValue(String(item.count))
                .accessibilityAddTraits(item.mine ? .isSelected : [])
            }
            Button("Выбрать реакцию", systemImage: "plus.circle", action: more)
                .labelStyle(.iconOnly).frame(minWidth: 32, minHeight: 32).foregroundStyle(.tint)
        }
        .buttonStyle(.plain)
        .alert("Реакция", isPresented: Binding(get: { confirm != nil }, set: { if !$0 { confirm = nil } }),
               presenting: confirm) { item in
            Button { toggle(item.key) } label: {
                Text(verbatim: item.mine ? String(localized: "Убрать реакцию \(item.key)") : item.key)
            }
            Button("Отмена", role: .cancel) {}
        } message: { _ in Text("Сервер видит реакцию и ID сообщения.") }
    }
}

struct ChatActivity {
    var active: Bool
    var locked: Bool
    var online: Bool
    var searching: Bool
    var covered: Bool

    var canNavigate: Bool { active && !locked && !searching && !covered }
    var canPublish: Bool { canNavigate && online }

    func readTarget(posts: [Post], firstUnread: String?, unread: UInt64, marked: Bool,
                    latest: String?, visible: String?, callEnd: String? = nil) -> String? {
        guard canPublish, !marked, let last = posts.last(where: \.acceptsReadReceipt)?.id,
              last == visible, (callEnd ?? last) == latest else { return nil }
        let start: Int
        if let firstUnread {
            guard let index = posts.firstIndex(where: { $0.id == firstUnread }) else { return nil }
            start = index
        } else {
            guard unread > 0 else { return nil }
            start = 0
        }
        return posts[start...].contains(where: \.undecrypted) ? nil : latest
    }
}

// Serialize start/stop requests even if the previous request is still on the wire.
actor TypingPublisher {
    func send(_ typing: Bool, session: Session, room: String) {
        guard !Task.isCancelled else { return }
        try? session.sendTyping(id: room, typing: typing)
    }
}
