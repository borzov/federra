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
    let completed: (String?, String?, [Chat]) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var group = false
    @State private var address = ""
    @State private var title = ""
    @State private var contacts: [InviteContact] = []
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
                        Text(verbatim: invitation.title).font(.headline)
                        Text(verbatim: invitation.id).foregroundStyle(.secondary)
                    }
                    Button("Принять") { start() }
                    Button("Отклонить", role: .destructive) { start(accept: false) }
                } else {
                    Picker("Тип чата", selection: $group) {
                        Text("Открыть").tag(false)
                        Text("Создать группу").tag(true)
                    }.pickerStyle(.segmented)
                    .onChange(of: group) { address = ""; failure = nil }
                    if group {
                        TextField("Название группы", text: $title)
                    }
                    Section {
                        TextField(group ? String(localized: "Участники") : String(localized: "Matrix ID или адрес комнаты"), text: $address)
                            .textInputAutocapitalization(.never).autocorrectionDisabled()
                    } footer: {
                        Text(group ? String(localized: "Укажите Matrix ID через запятую. Группа будет закрытой, с шифрованием.") :
                             String(localized: "Введите @имя:сервер для личного чата или #комната:сервер для вступления. Ссылка Matrix открывает уже доступный чат."))
                    }
                    Button(group ? String(localized: "Создать группу") : String(localized: "Открыть или вступить")) {
                        if !group && ChatPicker.requiresJoin(address) { confirmJoin = true }
                        else { start() }
                    }
                        .disabled((group ? title : address).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
                if let failure { Text(failure).foregroundStyle(.red) }
                if invitation == nil { suggestions }
            }
            .disabled(busy)
            .overlay { if busy { ProgressView() } }
            .navigationTitle(invitation == nil ? String(localized: "Новый чат") : String(localized: "Приглашение"))
            .toolbar { Button("Отмена") { dismiss() }.disabled(busy) }
            .interactiveDismissDisabled(busy)
            .alert("Вступить в комнату", isPresented: $confirmJoin) {
                Button("Подтвердить") { start() }
                Button("Отмена", role: .cancel) {}
            } message: {
                Text("Вступить в \(address)? Другие участники увидят ваш Matrix ID.")
            }
            .task {
                guard invitation == nil else { return }
                do { contacts = try await Task.detached { [session] in try session.chatContacts() }.value }
                catch { failure = String(localized: "Не удалось прочитать список чатов") }
            }
        }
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
                ForEach(people.prefix(50), id: \.id) { contact in
                    let selected = picker.selected.contains { $0.id == contact.id }
                    Button {
                        if group { picker.toggle(contact); memberSearch = "" }
                        else { start(user: contact.id) }
                    } label: {
                        HStack {
                            if group { Image(systemName: selected ? "checkmark.circle.fill" : "circle") }
                            VStack(alignment: .leading) {
                                Text(verbatim: contact.name).foregroundStyle(.primary)
                                Text(verbatim: contact.id).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }.accessibilityAddTraits(group && selected ? .isSelected : [])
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
