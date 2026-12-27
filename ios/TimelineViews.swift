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
