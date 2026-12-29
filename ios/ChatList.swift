import SwiftUI

enum ChatStamp {
    case time, yesterday, weekday, date, fullDate

    static func style(for date: Date, now: Date, calendar: Calendar = .current) -> Self {
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: date),
                                           to: calendar.startOfDay(for: now)).day ?? -1
        switch days {
        case 0: return .time
        case 1: return .yesterday
        case 2...6: return .weekday
        default: return calendar.isDate(date, equalTo: now, toGranularity: .year) ? .date : .fullDate
        }
    }

    @ViewBuilder static func label(_ date: Date, now: Date) -> some View {
        switch style(for: date, now: now) {
        case .time: Text(date, style: .time)
        case .yesterday: Text("Вчера")
        case .weekday: Text(date, format: .dateTime.weekday(.abbreviated))
        case .date: Text(date, format: .dateTime.day().month(.abbreviated))
        case .fullDate: Text(date, format: .dateTime.day().month(.twoDigits).year(.twoDigits))
        }
    }
}

struct AccountLocation {
    let tab: ChatListFilter.Tab
    let room: String?

    func chat(in rooms: [Chat]) -> Chat? {
        rooms.first { $0.id == room && !$0.invited && !$0.space }
    }
}

struct ChatListFilter {
    enum Tab: Hashable {
        case standard(Int)
        case folder(String)

        mutating func validate(folders: [String]) {
            if case .folder(let name) = self, !folders.contains(name) { self = .standard(0) }
        }
    }

    var tab: Tab = .standard(0)
    var search = ""

    mutating func reset() { self = ChatListFilter() }

    static func folders(in rooms: [Chat]) -> [String] {
        Set(rooms.lazy.filter { !$0.invited && !$0.archived && !$0.space }.flatMap(\.folders)).sorted()
    }

    func visibleRooms(_ rooms: [Chat]) -> [Chat] {
        rooms.filter { room in
            switch tab {
            case .folder(let name):
                guard !room.invited, !room.archived, !room.space, room.folders.contains(name) else { return false }
            case .standard(let index):
                guard roomMatchesFilter(filter: UInt32(clamping: index), invited: room.invited, space: room.space,
                                        archived: room.archived, direct: room.direct,
                                        unread: max(room.unread, room.markedUnread ? 1 : 0),
                                        favourite: room.favourite) else { return false }
            }
            return search.isEmpty || roomTitleMatches(title: room.title, query: search)
        }
    }
}

struct ChatTabs: View {
    @Binding var selected: ChatListFilter.Tab
    let folders: [String]
    @Environment(\.dynamicTypeSize) private var typeSize
    private let names: [LocalizedStringKey] = ["Все", "Личные", "Группы", "Новые", "Избранное"]

    var body: some View {
        Group {
            if typeSize.isAccessibilitySize {
                Picker("Показать", selection: $selected) {
                    ForEach(names.indices, id: \.self) { i in
                        Text(names[i]).tag(ChatListFilter.Tab.standard(i))
                    }
                    ForEach(folders, id: \.self) { name in
                        Text(verbatim: name).tag(ChatListFilter.Tab.folder(name))
                    }
                }.pickerStyle(.menu)
            } else {
                ScrollViewReader { proxy in
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 16) {
                            tab(.standard(0), Text(names[0]))
                            tab(.standard(3), Text(names[3]))
                            ForEach(folders, id: \.self) { name in
                                tab(.folder(name), Text(verbatim: name))
                            }
                            if !folders.isEmpty { Divider().frame(height: 18) }
                            ForEach([1, 2, 4], id: \.self) { i in
                                tab(.standard(i), Text(names[i]))
                            }
                        }.padding(.horizontal, 16)
                    }
                    .onChange(of: selected, initial: true) { _, tab in proxy.scrollTo(tab) }
                }
            }
        }
        .onChange(of: folders, initial: true) { _, names in selected.validate(folders: names) }
    }

    private func tab(_ value: ChatListFilter.Tab, _ title: Text) -> some View {
        FilterTab(selected: $selected, value: value, title: title)
    }
}

struct FilterTab<Value: Hashable>: View {
    @Binding var selected: Value
    let value: Value
    let title: Text

    var body: some View {
        let active = selected == value
        return Button { selected = value } label: {
            title.font(.subheadline.weight(.semibold)).lineLimit(1)
                .foregroundStyle(active ? Color.accentColor : .secondary)
                .frame(minWidth: 44, maxWidth: 220, minHeight: 44)
                .overlay(alignment: .bottom) {
                    if active { Capsule().fill(Color.accentColor).frame(height: 3) }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(active ? .isSelected : [])
        .id(value)
    }
}

struct Portrait: View {
    let name: String
    let photo: UIImage?
    let size: CGFloat

    var body: some View {
        ZStack {
            if let photo {
                Image(uiImage: photo).resizable().scaledToFill()
            } else {
                let colors: [Color] = [.blue, .indigo, .teal, .purple, .pink, .orange]
                let index = name.utf8.reduce(0) { ($0 * 31 + Int($1)) % colors.count }
                Circle().fill(colors[index].gradient)
                Text(verbatim: name.drop(while: { $0 == "@" }).prefix(1).uppercased())
                    .font(.system(size: size * 0.42, weight: .semibold)).foregroundStyle(.white)
            }
        }.frame(width: size, height: size).clipShape(Circle()).accessibilityHidden(true)
    }
}

struct ChatAvatar: View {
    let room: Chat
    let session: Session
    let online: Bool
    let revision: UInt64?
    var size: CGFloat = 54

    var body: some View {
        RemotePortrait(session: session, room: room.id, name: room.title, size: size,
                       online: online, revision: revision, invited: room.invited)
    }
}

struct RemotePortrait: View {
    let session: Session
    let room: String
    var user: String?
    let name: String
    let size: CGFloat
    var online = true
    var revision: UInt64?
    var invited = false
    @State private var photo: UIImage?

    private struct Key: Hashable {
        let session: ObjectIdentifier
        let room: String
        let user: String?
        let online: Bool
        let revision: UInt64?
        let invited: Bool
    }

    var body: some View {
        Portrait(name: name, photo: photo, size: size)
            .task(id: Key(session: ObjectIdentifier(session), room: room, user: user,
                          online: online, revision: revision, invited: invited)) {
                photo = nil
                guard !invited else { return }
                try? await Task.sleep(for: .milliseconds(100))
                guard !Task.isCancelled else { return }
                let image = await loadPortrait { [session, room, user] request -> UIImage in
                    let data = try session.portrait(room: room, user: user, request: request)
                    guard let image = UIImage(data: data)?.preparingForDisplay() else { throw ChatError.Attachment }
                    return image
                }
                if !Task.isCancelled { photo = image }
            }
    }
}

func loadPortrait<T>(_ work: @escaping @Sendable (Transfer) throws -> T) async -> T? {
    let request = Transfer()
    return await withTaskCancellationHandler {
        try? await Task.detached(priority: .utility) { try work(request) }.value
    } onCancel: { request.cancel() }
}

extension ProfilePhoto {
    var image: UIImage? { photo.flatMap { UIImage(data: $0) } }
}
