import SwiftUI

struct ChatPicker {
    private(set) var selected: [InviteContact] = []

    static func rooms(_ rooms: [Chat], matching text: String) -> [Chat] {
        let query = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return rooms.filter {
            !$0.invited && !$0.space && (query.isEmpty ? !$0.archived :
                roomTitleMatches(title: $0.title, query: query) || $0.id.localizedCaseInsensitiveContains(query))
        }
    }

    static func contacts(_ contacts: [InviteContact], matching text: String) -> [InviteContact] {
        let query = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return contacts.filter {
            query.isEmpty || $0.name.localizedCaseInsensitiveContains(query) || $0.id.localizedCaseInsensitiveContains(query)
        }
    }

    static func byActivity(_ contacts: [InviteContact], _ activity: [String: ContactActivity]) -> [InviteContact] {
        func rank(_ contact: InviteContact) -> UInt64 {
            let value = activity[contact.id]
            return value?.online == true ? .max : value?.lastActive ?? 0
        }
        return contacts.sorted { rank($0) > rank($1) }
    }

    static func requiresJoin(_ text: String) -> Bool {
        let value = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return value.hasPrefix("#") || value.hasPrefix("!")
    }

    mutating func toggle(_ contact: InviteContact) {
        if let index = selected.firstIndex(where: { $0.id == contact.id }) {
            selected.remove(at: index)
        } else { selected.append(contact) }
    }

    func address(_ manual: String) -> String {
        var ids = selected.map(\.id)
        for id in manual.split(whereSeparator: { $0 == "," || $0.isWhitespace }).map(String.init) where !ids.contains(id) {
            ids.append(id)
        }
        return ids.joined(separator: ",")
    }
}

struct StartChat: View {
    let session: Session
    let invitation: Chat?
    let rooms: [Chat]
    let online: Bool
    let revision: Int
    let completed: (String?, String?, [Chat]) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var group = false
    @State private var joining = false
    @State private var address = ""
    @State private var title = ""
    @State private var contacts: [InviteContact] = []
    @State private var activity: [String: ContactActivity] = [:]
    @State private var picker = ChatPicker()
    @State private var memberSearch = ""
    @State private var confirmJoin = false
    @State private var busy = false
    @State private var failure: String?

    var body: some View {
        NavigationStack {
            Form {
                if let invitation {
                    Section {
                        ChatAvatar(room: invitation, session: session, online: false, revision: nil, size: 80)
                            .frame(maxWidth: .infinity)
                        Text(verbatim: invitation.title).font(.headline).frame(maxWidth: .infinity)
                        Text(verbatim: invitation.id).foregroundStyle(.secondary)
                    }
                    Button("Принять") { start() }
                    Button("Отклонить", role: .destructive) { start(accept: false) }
                } else {
                    if group {
                        TextField("Название группы", text: $title)
                    }
                    Section {
                        TextField(group ? String(localized: "Участники") : String(localized: "Matrix ID или адрес комнаты"), text: $address)
                            .textInputAutocapitalization(.never).autocorrectionDisabled()
                    } footer: {
                        if group || !address.isEmpty { Text(group ? String(localized: "Укажите Matrix ID через запятую. Группа будет закрытой, с шифрованием.") :
                             String(localized: "Введите @имя:сервер для личного чата или #комната:сервер для вступления. Ссылка Matrix открывает уже доступный чат.")) }
                    }
                    if group || joining || !address.isEmpty {
                        Button(group ? String(localized: "Создать") : String(localized: "Открыть или вступить")) {
                            if !group && ChatPicker.requiresJoin(address) { confirmJoin = true }
                            else { start() }
                        }.disabled((group ? title : address).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                    if !group && !joining {
                        Section {
                            Button("Создать группу", systemImage: "person.2") { group = true; address = ""; failure = nil }
                            Button("Вступить в комнату", systemImage: "link") { joining = true; failure = nil }
                        }
                    }
                }
                if let failure { Text(failure).foregroundStyle(.red) }
                if invitation == nil && !joining { suggestions }
            }
            .disabled(busy)
            .overlay { if busy { ProgressView() } }
            .navigationBarTitleDisplayMode(.inline)
            .navigationTitle(screenTitle)
            .toolbar {
                if group || joining {
                    ToolbarItem(placement: .topBarLeading) {
                        Button("Назад", systemImage: "chevron.left") {
                            group = false
                            joining = false
                            address = ""
                            failure = nil
                        }.disabled(busy)
                    }
                }
                ToolbarItem(placement: .topBarTrailing) { Button("Отмена") { dismiss() }.disabled(busy) }
            }
            .interactiveDismissDisabled(busy)
            .alert("Вступить в комнату", isPresented: $confirmJoin) {
                Button("Подтвердить") { start() }
                Button("Отмена", role: .cancel) {}
            } message: {
                Text("Вступить в \(address)? Другие участники увидят ваш Matrix ID.")
            }
            .onChange(of: revision) { updateActivity() }
            .onChange(of: online) { updateActivity() }
            .task {
                guard invitation == nil else { return }
                do {
                    contacts = try await Task.detached { [session] in try session.chatContacts() }.value
                    updateActivity()
                }
                catch { failure = String(localized: "Не удалось прочитать список чатов") }
            }
        }
    }

    private var screenTitle: String {
        if group { return String(localized: "Создать группу") }
        if joining { return String(localized: "Вступить в комнату") }
        return invitation == nil ? String(localized: "Новый чат") : String(localized: "Приглашение")
    }

    private func updateActivity() {
        activity = online ? session.syncFeed().contactActivity(users: contacts.map(\.id)) : [:]
    }

    @ViewBuilder private var suggestions: some View {
        let people = ChatPicker.contacts(contacts, matching: group ? memberSearch : address)
        if group && !picker.selected.isEmpty {
            Section("Выбрано") {
                ForEach(picker.selected, id: \.id) { contact in
                    Button { picker.toggle(contact) } label: {
                        Label { Text(verbatim: contact.id) } icon: { Image(systemName: "minus.circle") }
                    }
                }
            }
        }
        if !people.isEmpty || group {
            Section("Знакомые участники") {
                if group {
                    TextField("Найти участника", text: $memberSearch)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                }
                ForEach(ChatPicker.byActivity(people, activity).prefix(50), id: \.id) { contact in
                    let selected = picker.selected.contains { $0.id == contact.id }
                    Button {
                        if group { picker.toggle(contact); memberSearch = "" }
                        else { start(user: contact.id) }
                    } label: {
                        HStack {
                            if group { Image(systemName: selected ? "checkmark.circle.fill" : "circle") }
                            RemotePortrait(session: session, room: contact.room, user: contact.id, name: contact.name, size: 44)
                            VStack(alignment: .leading) {
                                Text(verbatim: contact.name).font(.headline)
                                Text(verbatim: contact.id).font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer(minLength: 2)
                            if let status = activity[contact.id] {
                                if status.online { Text("В сети").font(.caption).foregroundStyle(.secondary) }
                                else if let time = status.lastActive {
                                    Text(Date(timeIntervalSince1970: Double(time) / 1000), format: .relative(presentation: .numeric, unitsStyle: .abbreviated))
                                        .font(.caption).foregroundStyle(.secondary)
                                }
                            }
                        }
                    }.buttonStyle(.plain).accessibilityAddTraits(group && selected ? .isSelected : [])
                }
            }
        }
        if !group {
            let matches = ChatPicker.rooms(rooms, matching: address)
            if !matches.isEmpty {
                Section("Чаты") {
                    ForEach(matches.prefix(50), id: \.id) { chat in
                        Button { completed(chat.id, nil, rooms) } label: {
                            VStack(alignment: .leading) {
                                Text(verbatim: chat.title)
                                Text(verbatim: chat.id).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            }
        }
    }

    private func start(accept: Bool = true, user: String? = nil) {
        guard !busy else { return }
        let address = group ? picker.address(address) : (user ?? address).trimmingCharacters(in: .whitespacesAndNewlines)
        busy = true
        failure = nil
        let name = group ? title : nil
        Task {
            defer { busy = false }
            do {
                let (id, chats) = try await Task.detached { [session, invitation, address] in
                    let target: String?
                    if let invitation {
                        try session.respondToInvite(id: invitation.id, accept: accept)
                        target = accept ? invitation.id : nil
                    } else {
                        target = try session.startChat(address: address, group: name)
                    }
                    return (target, try? session.cachedChats())
                }.value
                completed(id, group ? nil : linkedEvent(link: address), chats ?? rooms)
            } catch ChatError.JoinForbidden {
                failure = String(localized: "Сервер отклонил вход в комнату. Уточните у администратора, нужно ли приглашение.")
            } catch ChatError.MissingRoom {
                failure = String(localized: "Комната недоступна")
            } catch ChatError.Address {
                failure = String(localized: "Проверьте адрес комнаты и Matrix ID участников.")
            } catch {
                failure = String(localized: "Не удалось выполнить действие. Проверьте подключение и доступ к комнате.")
            }
        }
    }
}
