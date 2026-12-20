import SwiftUI

struct StartChat: View {
    let session: Session
    let invitation: Chat?
    let completed: (String?, [Chat]) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var group = false
    @State private var address = ""
    @State private var title = ""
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
                    Button(group ? String(localized: "Создать группу") : String(localized: "Открыть или вступить")) { start() }
                        .disabled((group ? title : address).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
                if let failure { Text(failure).foregroundStyle(.red) }
            }
            .disabled(busy)
            .overlay { if busy { ProgressView() } }
            .navigationTitle(invitation == nil ? String(localized: "Новый чат") : String(localized: "Приглашение"))
            .toolbar { Button("Отмена") { dismiss() }.disabled(busy) }
            .interactiveDismissDisabled(busy)
        }
    }

    private func start(accept: Bool = true) {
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
                    return (target, try session.cachedChats())
                }.value
                completed(id, chats)
            } catch ChatError.Address {
                failure = String(localized: "Проверьте адрес комнаты и Matrix ID участников.")
            } catch {
                failure = String(localized: "Не удалось выполнить действие. Проверьте подключение и доступ к комнате.")
            }
        }
    }
}
