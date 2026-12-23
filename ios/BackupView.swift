import SwiftUI

struct BackupView: View {
    let session: Session
    var restoring = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @State private var draft: BackupDraft?
    @State private var key = ""
    @State private var busy = false
    @State private var status: String?
    @State private var failure: String?

    var body: some View {
        Form {
            if let draft, !busy {
                Section("Сохраните ключ") {
                    Text("Запишите ключ целиком и храните отдельно от устройства. Не отправляйте его в чат.")
                    if phase == .active {
                        Text(verbatim: draft.key()).font(.body.monospaced())
                            .textSelection(.enabled).privacySensitive()
                        Button("Скопировать ключ (очистится через 60 с)", systemImage: "doc.on.doc") {
                            UIPasteboard.general.setItems(
                                [[UIPasteboard.typeAutomatic: draft.key()]],
                                options: [
                                    .localOnly: true,
                                    .expirationDate: Date().addingTimeInterval(60),
                                ]
                            )
                        }
                    }
                    Button(failure == nil ? String(localized: "Ключ сохранён. Создать копию") : String(localized: "Повторить настройку")) { run(.enable(draft)) }
                        .disabled(phase != .active)
                    Button("Назад", role: .cancel) { self.draft = nil; failure = nil }
                }
            } else if !busy {
                if restoring {
                    Text("Введите ключ восстановления Matrix, чтобы прочитать зашифрованные сообщения на этом устройстве.")
                } else {
                    Section("Ключи комнат") {
                        Text("Создайте первую зашифрованную копию ключей комнат на сервере Matrix.")
                        Button("Создать резервную копию…") { run(.prepare) }
                        Button("Проверить загрузку ключей") { run(.check) }
                    }
                }
                Section {
                    SecureField("Ключ восстановления", text: $key)
                    Button(restoring ? String(localized: "Восстановить") : String(localized: "Восстановить или продолжить")) { run(.restore(key)) }.disabled(key.isEmpty)
                }
            }
            if busy { ProgressView(String(localized: "Обмен с сервером…")) }
            if let failure { Text(failure).foregroundStyle(.red) }
            if let status { Text(status) }
        }
        .navigationTitle(restoring ? String(localized: "Восстановить историю") : String(localized: "Резервная копия"))
        .navigationBarBackButtonHidden(busy)
        .interactiveDismissDisabled(busy)
        .disabled(busy)
        .onDisappear { key = ""; draft = nil }
    }

    private enum Action: Sendable {
        case prepare, enable(BackupDraft), check, restore(String)
    }

    private func run(_ action: Action) {
        guard !busy else { return }
        busy = true
        status = nil
        failure = nil
        key = ""
        Task {
            defer { busy = false }
            do {
                switch action {
                case .prepare:
                    draft = try await Task.detached { [session] in try session.prepareBackup() }.value
                case .enable, .check:
                    if case let .enable(prepared) = action {
                        try await Task.detached { try prepared.enable() }.value
                        draft = nil
                    }
                    try await Task.detached { [session] in try session.waitForBackup() }.value
                    status = String(localized: "Загрузка доступных ключей завершена.")
                case .restore(let recovery):
                    try await Task.detached { [session] in try session.recoverKeys(key: recovery) }.value
                    if restoring { dismiss() }
                    status = String(localized: "Ключ принят. Расшифровка истории может занять время.")
                }
            } catch ChatError.BackupExists {
                failure = String(localized: "Копия или хранилище ключей уже существует. Введите прежний ключ восстановления.")
            } catch ChatError.BackupPending {
                failure = String(localized: "Настройка не завершена. Введите сохранённый ключ, чтобы продолжить.")
            } catch ChatError.BackupInactive {
                failure = String(localized: "На этом устройстве резервная копия не подключена.")
            } catch ChatError.BackupSetup {
                failure = String(localized: "Не удалось подтвердить создание копии. Сохраните ключ и проверьте подключение.")
            } catch ChatError.BackupUpload {
                failure = String(localized: "Загрузка ключей не подтверждена. Не выходите из аккаунта. Повторите проверку загрузки.")
            } catch ChatError.Recovery {
                failure = String(localized: "Проверьте ключ восстановления и соединение с сервером.")
            } catch {
                failure = String(localized: "Проверьте соединение и повторите попытку.")
            }
        }
    }
}
