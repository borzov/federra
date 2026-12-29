import SwiftUI
import UniformTypeIdentifiers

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
            SecurityMark(symbol: draft != nil ? "key.fill" : restoring ? "icloud.and.arrow.down" : "icloud.and.arrow.up")
            if let draft, !busy {
                Section("Сохраните ключ") {
                    Text("Запишите ключ целиком и храните отдельно от устройства. Не отправляйте его в чат.")
                    if phase == .active {
                        Text(verbatim: draft.key()).font(.body.monospaced()).padding(10)
                            .background(Color(.secondarySystemFill), in: RoundedRectangle(cornerRadius: 12))
                            .privacySensitive()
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
                        .primaryRow().disabled(phase != .active)
                    Button("Назад", role: .cancel) { self.draft = nil; failure = nil }
                }
            } else if !busy {
                if restoring {
                    Text("Введите ключ восстановления Matrix, чтобы прочитать зашифрованные сообщения на этом устройстве.")
                } else {
                    Section("Ключи комнат") {
                        Text("Создайте первую зашифрованную копию ключей комнат на сервере Matrix.")
                        Button { run(.prepare) } label: {
                            SettingsLabel(title: "Создать резервную копию…", icon: "plus", color: .blue)
                        }.buttonStyle(.plain)
                        Button("Проверить загрузку ключей") { run(.check) }
                    }
                }
                Section {
                    SecureField("Ключ восстановления", text: $key)
                    Button(restoring ? String(localized: "Восстановить") : String(localized: "Восстановить или продолжить")) {
                        run(.restore(key))
                    }.primaryRow().disabled(key.isEmpty)
                }
                Section {
                    NavigationLink { KeyFileView(session: session) } label: { SettingsLabel(title: "Файл ключей E2EE", icon: "doc.badge.gearshape", color: .blue) }
                }
            }
            if busy { ProgressView(String(localized: "Обмен с сервером…")) }
            if let failure { Text(failure).foregroundStyle(.red) }
            if let status { Text(status) }
        }
        .navigationTitle(restoring ? String(localized: "Восстановить историю") : String(localized: "Резервная копия"))
        .groupedScreen()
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

struct KeyFileView: View {
    let session: Session
    @State private var export = true
    @State private var password = ""
    @State private var confirmation = ""
    @State private var importing = false
    @State private var exporting = false
    @State private var operation: Task<Void, Never>?
    @State private var message: String?

    var body: some View {
        Form {
            SecurityMark(symbol: "doc.badge.gearshape")
            Section {
                Picker("Файл ключей E2EE", selection: $export) {
                    Text("Экспорт").tag(true)
                    Text("Импорт").tag(false)
                }.pickerStyle(.segmented)
                SecureField("Парольная фраза для файла ключей", text: $password)
                if export { SecureField("Повторите парольную фразу", text: $confirmation) }
            } footer: {
                Text("Экспортируйте или импортируйте зашифрованные ключи комнат в файл с защитой парольной фразой.")
            }
            if operation != nil {
                ProgressView()
            } else {
                Button(export ? String(localized: "Экспорт ключей…") : String(localized: "Импорт ключей…")) {
                    message = nil
                    if export { run(file: nil) } else { importing = true }
                }
                .primaryRow()
                .disabled(password.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ||
                          (export && !password.utf8.elementsEqual(confirmation.utf8)))
            }
            if let message { Text(message) }
        }
        .navigationTitle("Файл ключей E2EE")
        .groupedScreen()
        .disabled(operation != nil)
        .navigationBarBackButtonHidden(operation != nil)
        .interactiveDismissDisabled(operation != nil)
        .onChange(of: export) { reset() }
        .onDisappear { operation?.cancel(); reset(); KeyFilePicker.cleanUp() }
        .sheet(isPresented: $exporting, onDismiss: KeyFilePicker.cleanUp) {
            KeyFilePicker { saved in
                exporting = false
                if saved { message = String(localized: "Ключи комнат экспортированы") }
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.data], allowsMultipleSelection: false) { result in
            if case .success(let files) = result, let file = files.first {
                run(file: file)
            } else {
                reset()
                message = String(localized: "Проверьте файл ключей и парольную фразу.")
            }
        } onCancellation: { reset() }
    }

    private func reset() {
        password = ""
        confirmation = ""
        message = nil
    }

    private func run(file: URL?) {
        let secret = password
        reset()
        operation = Task {
            defer { operation = nil }
            do {
                if let file {
                    let count = try await Task.detached { [session] in
                        let scoped = file.startAccessingSecurityScopedResource()
                        defer { if scoped { file.stopAccessingSecurityScopedResource() } }
                        guard let size = try file.resourceValues(forKeys: [.fileSizeKey]).fileSize,
                              size <= 25 * 1024 * 1024 else { throw ChatError.AttachmentSize }
                        return try session.importKeyFile(data: Data(contentsOf: file), passphrase: secret)
                    }.value
                    guard !Task.isCancelled else { return }
                    message = String(localized: "Импортировано ключей: \(count)")
                } else {
                    let data = try await Task.detached { [session] in try session.exportKeyFile(passphrase: secret) }.value
                    guard !Task.isCancelled else { return }
                    try data.write(to: KeyFilePicker.file, options: [.atomic, .completeFileProtection])
                    exporting = true
                }
            } catch ChatError.AttachmentSize {
                message = String(localized: "Вложение превышает 25 МиБ.")
            } catch {
                message = export ? String(localized: "Не удалось сохранить файл.")
                                 : String(localized: "Проверьте файл ключей и парольную фразу.")
            }
        }
    }
}

// Keep the picker's source at a known private path even if iOS terminates the app mid-export.
struct KeyFilePicker: UIViewControllerRepresentable {
    static let file = FileManager.default.temporaryDirectory.appendingPathComponent("federra-keys.txt")
    let finish: (Bool) -> Void

    static func cleanUp() {
        try? FileManager.default.removeItem(at: file)
    }

    func makeCoordinator() -> Coordinator { Coordinator(finish: finish) }

    func makeUIViewController(context: Context) -> UIDocumentPickerViewController {
        let picker = UIDocumentPickerViewController(forExporting: [Self.file], asCopy: true)
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ controller: UIDocumentPickerViewController, context: Context) {}

    final class Coordinator: NSObject, UIDocumentPickerDelegate {
        let finish: (Bool) -> Void
        init(finish: @escaping (Bool) -> Void) { self.finish = finish }
        func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) { finish(false) }
        func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
            finish(!urls.isEmpty)
        }
    }
}
