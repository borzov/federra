import SwiftUI
import UniformTypeIdentifiers

struct BackupView: View {
    let session: Session
    var restoring = false
    var prompting = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @State private var draft: BackupDraft?
    @State private var key = ""
    @State private var operation: Task<Void, Never>?
    @State private var status: String?
    @State private var failure: String?

    var recovery: BackupView { BackupView(session: session, restoring: true) }

    private var busy: Bool { operation != nil }
    private var canRestore: Bool { !key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    var body: some View {
        Group {
            if restoring { recoveryForm } else { backupForm }
        }
        .navigationTitle(restoring ? String(localized: "Восстановить историю") : String(localized: "Шифрование"))
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(busy)
        .interactiveDismissDisabled(busy)
        .disabled(busy)
        .toolbar {
            if prompting && !busy && status == nil {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Позже") { dismiss() }
                }
            }
        }
        .onDisappear { operation?.cancel(); key = ""; draft = nil }
    }

    private var recoveryForm: some View {
        ScrollView {
            VStack(spacing: 18) {
                SecurityMark(symbol: status == nil ? "key.fill" : "checkmark", color: status == nil ? .blue : .green)
                if let status {
                    Text(status).multilineTextAlignment(.center)
                    Button("Готово") { dismiss() }.buttonStyle(PrimaryActionStyle())
                } else if busy {
                    ProgressView(String(localized: "Обмен с сервером…"))
                } else {
                    Text("Введите ключ восстановления Matrix, чтобы прочитать зашифрованные сообщения на этом устройстве.")
                        .multilineTextAlignment(.center)
                    SecureField("Ключ восстановления", text: $key)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.go)
                        .onSubmit(restore)
                        .padding(.horizontal, 16).padding(.vertical, 14)
                        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 16))
                    if let failure { Text(failure).foregroundStyle(.red) }
                    Button("Восстановить", action: restore)
                        .buttonStyle(PrimaryActionStyle())
                        .disabled(!canRestore)
                    if prompting {
                        Text("Позже откройте «Настройки» → «Шифрование» → «Восстановить историю».")
                            .font(.footnote).foregroundStyle(.secondary).multilineTextAlignment(.center)
                    }
                }
            }
            .font(.callout).padding(.horizontal, 20).padding(.vertical, 16)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(Color(.systemGroupedBackground))
    }

    private func restore() {
        guard canRestore else { return }
        run(.restore(key))
    }

    private var backupForm: some View {
        Form {
            if let draft, !busy {
                SecurityMark(symbol: "key.fill").listRowSeparator(.hidden)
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
                Section {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("Резервная копия ключей").font(.headline)
                        Text("Зашифрованная копия ключей на сервере Matrix поможет восстановить историю на новом устройстве.")
                            .font(.subheadline).foregroundStyle(.secondary)
                    }
                    .padding(.vertical, 4)
                    Button { run(.prepare) } label: {
                        SettingsLabel(title: "Создать резервную копию…", icon: "plus", color: .blue)
                    }.buttonStyle(.plain)
                    Button { run(.check) } label: {
                        SettingsLabel(title: "Проверить загрузку ключей", icon: "icloud.and.arrow.up", color: .blue)
                    }.buttonStyle(.plain)
                    if let status { Text(status) }
                }
            }
            if busy { ProgressView(String(localized: "Обмен с сервером…")) }
            if let failure { Text(failure).foregroundStyle(.red) }
            if draft == nil && !busy {
                Section {
                    NavigationLink { recovery } label: {
                        SettingsLabel(title: "Восстановить историю", icon: "key", color: .blue)
                    }
                    NavigationLink { KeyFileView(session: session) } label: {
                        SettingsLabel(title: "Импорт и экспорт ключей", icon: "doc.badge.gearshape", color: .blue)
                    }
                }
            }
        }
        .groupedScreen()
    }

    private enum Action: Sendable {
        case prepare, enable(BackupDraft), check, restore(String)
    }

    private func run(_ action: Action) {
        guard !busy else { return }
        status = nil
        failure = nil
        key = ""
        operation = Task {
            defer { operation = nil }
            do {
                switch action {
                case .prepare:
                    let prepared = try await Task.detached { [session] in try session.prepareBackup() }.value
                    guard !Task.isCancelled else { return }
                    draft = prepared
                case .enable, .check:
                    if case let .enable(prepared) = action {
                        try await Task.detached { try prepared.enable() }.value
                        draft = nil
                    }
                    try await Task.detached { [session] in try session.waitForBackup() }.value
                    status = String(localized: "Загрузка доступных ключей завершена.")
                case .restore(let recovery):
                    try await Task.detached { [session] in try session.recoverKeys(key: recovery) }.value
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

struct KeyFilePassword {
    var password = ""
    var confirmation = ""

    var mismatch: Bool { !confirmation.isEmpty && !password.utf8.elementsEqual(confirmation.utf8) }

    func valid(export: Bool) -> Bool {
        !password.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty &&
            (!export || (!confirmation.isEmpty && !mismatch))
    }
}

struct KeyFileView: View {
    let session: Session
    @State private var export = true
    @State private var secret = KeyFilePassword()
    @State private var importing = false
    @State private var exporting = false
    @State private var operation: Task<Void, Never>?
    @State private var message: String?

    var body: some View {
        Form {
            VStack(spacing: 12) {
                SecurityMark(symbol: "doc.badge.gearshape")
                Text("Для импорта введите пароль от файла. Для экспорта придумайте пароль и повторите его.")
                    .multilineTextAlignment(.center)
            }
            .listRowBackground(Color.clear).listRowSeparator(.hidden)
            Picker("Импорт и экспорт ключей", selection: $export) {
                Text("Экспорт").tag(true)
                Text("Импорт").tag(false)
            }.pickerStyle(.segmented)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())
            Section {
                SecureField("Пароль файла", text: $secret.password)
                if export { SecureField("Повторите пароль файла", text: $secret.confirmation) }
            } footer: {
                if export && secret.mismatch { Text("Пароли не совпадают.").foregroundStyle(.red) }
            }
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            if operation != nil {
                ProgressView()
            } else {
                Button(export ? String(localized: "Экспорт ключей…") : String(localized: "Выбрать файл…")) {
                    message = nil
                    if export { run(file: nil) } else { importing = true }
                }
                .primaryRow()
                .disabled(!secret.valid(export: export))
            }
            if let message { Text(message) }
        }
        .navigationTitle("Импорт и экспорт ключей")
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
                message = String(localized: "Проверьте файл ключей и пароль от него.")
            }
        } onCancellation: { reset() }
    }

    private func reset() {
        secret = KeyFilePassword()
        message = nil
    }

    private func run(file: URL?) {
        guard operation == nil, secret.valid(export: file == nil) else { return }
        let secret = self.secret.password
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
                guard !Task.isCancelled else { return }
                if export { KeyFilePicker.cleanUp() }
                message = export ? String(localized: "Не удалось сохранить файл.")
                                 : String(localized: "Проверьте файл ключей и пароль от него.")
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
