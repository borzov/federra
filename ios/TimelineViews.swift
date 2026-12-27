import SwiftUI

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
        continued = !showDate && !unread && post.sender == previous.sender && post.mine == previous.mine
            && post.timestamp >= previous.timestamp && post.timestamp - previous.timestamp < 300_000
            && previous.reactions.isEmpty && post.replyTo == nil && previous.threadRoot == post.threadRoot
            && previous.threadReplies == 0 && post.threadReplies == 0 && previous.poll == nil && post.poll == nil
    }
}

extension Post {
    func readBy(_ readers: [String]) -> ArraySlice<String> {
        readers.prefix(Int(clamping: readerCount))
    }
}

struct MessageStatus: View {
    let post: Post
    let date: Date
    let people: RoomPeople?
    @State private var showingReaders = false

    var body: some View {
        HStack(spacing: 4) {
            if post.pinned { Image(systemName: "pin.fill").accessibilityLabel("Закреплено") }
            if post.edited { Text("изменено") }
            Text(date, style: .time)
            if post.mine {
                if post.seen {
                    Button {
                        showingReaders = true
                    } label: {
                        HStack(spacing: 3) {
                            Image(systemName: "checkmark.circle.fill")
                            Text(String(post.readerCount))
                        }
                        .foregroundStyle(Color.accentColor)
                        .padding(10).contentShape(Rectangle()).padding(-10)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Прочитали")
                    .accessibilityValue(String(post.readerCount))
                    .sheet(isPresented: $showingReaders) {
                        NavigationStack {
                            List(post.readBy(people?.readers ?? []), id: \.self) { id in
                                VStack(alignment: .leading) {
                                    if let name = people?.names[id], name != id {
                                        Text(verbatim: name).font(.headline)
                                    }
                                    Text(verbatim: id).font(.subheadline).foregroundStyle(.secondary)
                                }
                            }
                            .navigationTitle("Прочитали")
                            .navigationBarTitleDisplayMode(.inline)
                            .toolbar { Button("Готово") { showingReaders = false } }
                        }
                        .presentationDetents([.medium, .large])
                    }
                } else {
                    Image(systemName: "checkmark").accessibilityLabel("Отправлено")
                }
            }
        }
        .font(.caption2)
        .foregroundStyle(.secondary)
    }
}

enum UnreadJump: Equatable {
    case message(String, Int)
    case earlier(Int)

    init?(posts: [Post], first: String?, badge: UInt64, hasOlder: Bool) {
        if let first, let start = posts.firstIndex(where: { $0.id == first }) {
            self = .message(first, posts[start...].filter { !$0.mine && $0.threadRoot == nil }.count)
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
