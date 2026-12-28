import SwiftUI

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

struct ChatAvatar: View {
    let room: Chat
    let session: Session
    let online: Bool
    let revision: UInt64?

    private struct PhotoKey: Equatable {
        let online: Bool
        let revision: UInt64?
    }
    @State private var photo: UIImage?

    var body: some View {
        ZStack {
            if let photo {
                Image(uiImage: photo).resizable().scaledToFill()
            } else {
                let colors: [Color] = [.blue, .indigo, .teal, .purple, .pink, .orange]
                let index = room.id.utf8.reduce(0) { ($0 * 31 + Int($1)) % colors.count }
                Circle().fill(colors[index].gradient)
                Text(verbatim: String(room.title.prefix(1)).uppercased())
                    .font(.title3.bold()).foregroundStyle(.white)
            }
        }
        .frame(width: 52, height: 52)
        .clipShape(Circle())
        .accessibilityHidden(true)
        .task(id: PhotoKey(online: online, revision: revision)) {
            guard !room.invited else { photo = nil; return }
            // Skip rows that scroll out of view before starting blocking SDK work.
            try? await Task.sleep(for: .milliseconds(100))
            guard !Task.isCancelled else { return }
            let image = await Task.detached(priority: .utility) { [session, id = room.id] () -> UIImage? in
                guard let data = try? session.roomAvatar(id: id) else { return nil }
                return UIImage(data: data)?.preparingForDisplay()
            }.value
            if !Task.isCancelled { photo = image }
        }
    }
}
