import SwiftUI

enum ChatStyle {
    static let paper = Color(.secondarySystemGroupedBackground)
    static let surface = Color(.systemGroupedBackground)
    static let glass = Color(.systemBackground).opacity(0.84)

    static func author(_ id: String, scheme: ColorScheme) -> Color {
        let palette: [Color] = scheme == .dark
            ? [.pink, .cyan, .mint, .orange, .yellow, Color(red: 0.82, green: 0.68, blue: 1)]
            : [Color(red: 0.83, green: 0.08, blue: 0.37), Color(red: 0, green: 0.39, blue: 0.78),
               Color(red: 0, green: 0.49, blue: 0.37), Color(red: 0.73, green: 0.29, blue: 0.03),
               .indigo, Color(red: 0.5, green: 0.24, blue: 0.83)]
        return palette[id.utf8.reduce(0) { ($0 * 31 + Int($1)) % palette.count }]
    }
}

struct DayLabel: View {
    let date: Date

    var body: some View {
        if Calendar.current.isDateInToday(date) { Text("Сегодня") }
        else if Calendar.current.isDateInYesterday(date) { Text("Вчера") }
        else if Calendar.current.isDate(date, equalTo: Date(), toGranularity: .year) {
            Text(date, format: .dateTime.day().month(.wide))
        } else { Text(date, style: .date) }
    }
}

struct ChatBackdrop: View {
    let wallpaper: Wallpaper
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        if wallpaper == .sky {
            LinearGradient(colors: scheme == .dark ?
                [Color(red: 0.106, green: 0.17, blue: 0.275), Color(red: 0.063, green: 0.149, blue: 0.153)] :
                [Color(red: 0.824, green: 0.906, blue: 1), Color(red: 0.835, green: 0.922, blue: 0.941),
                 Color(red: 0.765, green: 0.914, blue: 0.859)],
                startPoint: .topLeading, endPoint: .bottomTrailing)
                .overlay { Image("ChatPattern").resizable(resizingMode: .tile).opacity(0.11).accessibilityHidden(true) }
        } else { wallpaper.color }
    }
}

extension Chat {
    var allowsCalls: Bool { encrypted && !space && !invited }
}

struct ContactStatus: View {
    let activity: ContactActivity?
    var highlight = true
    var body: some View {
        if let activity {
            if activity.online { Text("В сети").foregroundStyle(highlight ? Color.accentColor : Color.secondary) }
            else if let time = activity.lastActive {
                Text(Date(timeIntervalSince1970: Double(time) / 1000),
                     format: .relative(presentation: .numeric, unitsStyle: .abbreviated))
            }
        }
    }
}

struct ChatHeader<Actions: View>: View {
    @Environment(\.dismiss) private var dismiss
    let room: Chat
    let session: Session
    let online: Bool
    let people: RoomPeople?
    let open: () -> Void
    @ViewBuilder let actions: () -> Actions

    var body: some View {
        HStack(spacing: 3) {
            Button("Назад", systemImage: "chevron.left") { dismiss() }
                .labelStyle(.iconOnly).font(.title3).frame(width: 44, height: 44)
            Button(action: open) {
                HStack(spacing: 8) {
                    ChatAvatar(room: room, session: session, online: online,
                               revision: session.avatarRevision(roomId: room.id), size: 37)
                        .frame(width: 44)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: room.title).font(.headline).tracking(-0.35)
                        if let people {
                            if room.direct, people.joined == 2, let peer = people.directPeer {
                                let status = online ? session.syncFeed().contactActivity(users: [peer])[peer] : nil
                                Group {
                                    if status?.online == true || status?.lastActive != nil { ContactStatus(activity: status, highlight: false) }
                                    else { Text(verbatim: peer) }
                                }.font(.footnote).foregroundStyle(.secondary)
                            } else if people.joined > 0 {
                                RoomCounts(people: people, online: online).font(.footnote)
                            }
                        }
                    }.lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                }.frame(minHeight: 44).contentShape(Rectangle())
            }.buttonStyle(.plain).accessibilityHint("Информация о чате")
            Menu(content: actions) {
                Label("Меню чата", systemImage: "ellipsis").labelStyle(.iconOnly)
                    .font(.title3).frame(width: 44, height: 44).contentShape(Rectangle())
            }
        }
        .padding(.horizontal, 10).padding(.top, 2).padding(.bottom, 9)
    }
}

struct PersonRow: View {
    let session: Session
    let room: String
    let id: String
    let name: String
    var activity: ContactActivity?
    var state: String?
    var role: String?
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        HStack(spacing: 12) {
            RemotePortrait(session: session, room: room, user: id, name: name.isEmpty ? id : name, size: 44)
            VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: name.isEmpty ? id : name).font(.callout.weight(.semibold))
                Text(verbatim: id).font(.footnote).foregroundStyle(.secondary).truncationMode(.middle)
                if let state { Text(verbatim: state).font(.caption).foregroundStyle(.orange) }
                if size.isAccessibilitySize { status }
            }.lineLimit(size.isAccessibilitySize ? nil : 1)
            Spacer(minLength: 0)
            if !size.isAccessibilitySize { status.layoutPriority(1) }
        }
        .padding(.vertical, 6).frame(minHeight: 63).contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private var status: some View {
        Group {
            if let role { Text(verbatim: role).multilineTextAlignment(.trailing) }
            else { ContactStatus(activity: activity) }
        }.font(.footnote).foregroundStyle(.secondary)
    }
}

struct DirectorySearch: View {
    @Binding var query: String
    var placeholder: LocalizedStringKey = "Поиск по имени"

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
            TextField(placeholder, text: $query)
                .textInputAutocapitalization(.never).autocorrectionDisabled().submitLabel(.search)
            if !query.isEmpty {
                Button("Очистить", systemImage: "xmark.circle.fill") { query = "" }.labelStyle(.iconOnly)
            }
        }.font(.callout).padding(.horizontal, 13).frame(minHeight: 38)
            .background(Color(.tertiarySystemFill), in: RoundedRectangle(cornerRadius: 13))
    }
}

struct ProfileHeader<Avatar: View, Detail: View>: View {
    let name: String
    @ViewBuilder let avatar: () -> Avatar
    @ViewBuilder let detail: () -> Detail

    var body: some View {
        VStack(spacing: 9) {
            avatar().shadow(color: .black.opacity(0.11), radius: 4, y: 1)
            Text(verbatim: name).font(.title2.bold()).tracking(-0.5)
                .fixedSize(horizontal: false, vertical: true)
            detail().font(.subheadline).foregroundStyle(.secondary)
        }.multilineTextAlignment(.center).frame(maxWidth: .infinity).padding(.vertical, 4)
    }
}

struct ProfileBar<Trailing: View>: View {
    let title: LocalizedStringKey
    var back: (() -> Void)? = nil
    @ViewBuilder let trailing: () -> Trailing
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        HStack {
            Button("Назад", systemImage: "chevron.left") { if let back { back() } else { dismiss() } }
                .labelStyle(.iconOnly).frame(width: 44, height: 44).background(ChatStyle.paper, in: Circle())
            Text(title).font(.headline).multilineTextAlignment(.center).frame(maxWidth: .infinity)
                .accessibilityAddTraits(.isHeader)
            trailing().frame(width: 44, height: 44)
        }.padding(.horizontal, 9).padding(.vertical, 8)
    }
}

struct InsetCard<Content: View>: View {
    @ViewBuilder let content: () -> Content
    var body: some View {
        VStack(spacing: 0, content: content)
            .background(ChatStyle.paper).clipShape(RoundedRectangle(cornerRadius: 19))
    }
}

struct RowIcon: View {
    let symbol: String
    let color: Color

    var body: some View {
        Image(systemName: symbol).font(.callout.weight(.medium)).foregroundStyle(.white)
            .frame(width: 29, height: 29).background(color, in: RoundedRectangle(cornerRadius: 8))
            .accessibilityHidden(true)
    }
}

struct ProfileRow: View {
    let title: LocalizedStringKey
    let symbol: String
    var color: Color = .blue
    var value: String?
    var detail: String?
    var warning = false

    var body: some View {
        HStack(spacing: 12) {
            RowIcon(symbol: symbol, color: color)
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.callout).foregroundStyle(.primary)
                if let detail {
                    Text(verbatim: detail).font(.footnote).foregroundStyle(warning ? Color.red : .secondary)
                }
            }.frame(maxWidth: .infinity, alignment: .leading)
            if let value { Text(verbatim: value).font(.subheadline).foregroundStyle(.secondary) }
            Image(systemName: "chevron.right").font(.caption.weight(.medium)).foregroundStyle(.secondary)
        }
        .padding(.horizontal, 14).padding(.vertical, 10).frame(minHeight: 51)
        .contentShape(Rectangle()).multilineTextAlignment(.leading)
    }
}

struct ShortcutLabel: View {
    let title: LocalizedStringKey
    let symbol: String
    var body: some View {
        VStack(spacing: 5) {
            Image(systemName: symbol).font(.title2.weight(.light))
            Text(title).font(.caption.weight(.medium))
        }
        .multilineTextAlignment(.center).padding(.vertical, 9)
        .frame(maxWidth: .infinity, minHeight: 65).foregroundStyle(.tint)
        .background(ChatStyle.paper, in: RoundedRectangle(cornerRadius: 16))
    }
}

struct PrimaryActionStyle: ButtonStyle {
    var branded = false
    @Environment(\.isEnabled) private var enabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(.callout.weight(.semibold)).multilineTextAlignment(.center)
            .padding(.horizontal, 12).padding(.vertical, 10)
            .frame(maxWidth: .infinity, minHeight: 51)
            .foregroundStyle(branded ? Color.black : .white)
            .background(branded ? Color(red: 1, green: 0.808, blue: 0.04) : Color.accentColor,
                        in: RoundedRectangle(cornerRadius: 16))
            .opacity(!enabled ? 0.55 : configuration.isPressed ? 0.72 : 1)
    }
}

extension View {
    func groupedScreen() -> some View {
        listSectionSpacing(17)
            .contentMargins(.horizontal, 16, for: .scrollContent)
            .environment(\.defaultMinListRowHeight, 51)
            .font(.callout)
            .navigationBarTitleDisplayMode(.inline)
    }

    func primaryRow(branded: Bool = false) -> some View {
        buttonStyle(PrimaryActionStyle(branded: branded)).listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
    }
}
