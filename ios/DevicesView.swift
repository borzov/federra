import SwiftUI

struct DevicesView: View {
    let session: Session
    @State private var devices: [DeviceInfo] = []
    @State private var selected: DeviceInfo?
    @State private var busy = false
    @State private var failed = false

    var body: some View {
        List {
            if failed {
                Section {
                    Text("Не удалось обновить список устройств").foregroundStyle(.red)
                    Button("Повторить") { Task { await refresh() } }
                }
            }
            ForEach([true, false], id: \.self) { current in
                let group = devices.filter { $0.current == current }
                if !group.isEmpty {
                    Section(current ? String(localized: "Это устройство") : String(localized: "Другая сессия")) {
                        ForEach(group, id: \.id) { device in
                            Button { selected = device } label: {
                                HStack(spacing: 12) {
                                    RowIcon(symbol: current ? "iphone" : "desktopcomputer", color: device.verified ? .blue : .orange)
                                    VStack(alignment: .leading, spacing: 3) {
                                        Text(verbatim: device.name.isEmpty ? device.id : device.name).font(.callout.weight(.semibold))
                                        HStack {
                                            if device.verified { Text("Проверено") }
                                            else { Text("Не проверено").foregroundStyle(.orange) }
                                            if let time = device.lastSeen {
                                                Text(Date(timeIntervalSince1970: Double(time) / 1000), style: .relative)
                                            }
                                        }.font(.footnote).foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    Image(systemName: "chevron.right").font(.footnote).foregroundStyle(.tertiary)
                                }.contentShape(Rectangle())
                            }.buttonStyle(.plain)
                        }
                    }
                }
            }
            if !busy && !failed && devices.contains(where: { $0.current }) && devices.count == 1 {
                Text("Других сессий нет").foregroundStyle(.secondary)
            }
        }
        .groupedScreen()
        .navigationTitle("Устройства")
        .navigationDestination(item: $selected) { device in
            DeviceDetails(session: session, device: device) {
                devices.removeAll { $0.id == device.id }
                selected = nil
            }
        }
        .overlay { if busy { ProgressView() } }
        .task { await refresh() }
        .refreshable { await refresh() }
    }

    private func refresh() async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            let latest = try await Task.detached { [session] in try session.devices() }.value
            guard !Task.isCancelled else { return }
            devices = latest
            failed = false
        } catch { failed = true }
    }
}

private struct DeviceDetails: View {
    let session: Session
    let device: DeviceInfo
    let completed: () -> Void
    @State private var checking: CheckMode?
    @State private var confirming = false
    @State private var challenge: DeviceChallenge?
    @State private var password = ""
    @State private var busy = false
    @State private var failure: String?

    var body: some View {
        Form {
            SecurityMark(symbol: device.current ? "iphone" : "desktopcomputer")
            Section(device.current ? String(localized: "Это устройство") : String(localized: "Другая сессия")) {
                Text(verbatim: device.name)
                LabeledContent("ID", value: device.id)
                if let ip = device.ip { LabeledContent("IP", value: ip) }
                if let time = device.lastSeen {
                    LabeledContent(String(localized: "Активность"), value: Date(timeIntervalSince1970: Double(time) / 1000).formatted())
                }
            }
            if !device.current {
                Section {
                    if challenge != nil {
                        SecureField("Пароль Matrix", text: $password).textContentType(.password)
                        Button("Подтвердить выход", role: .destructive, action: revoke).disabled(password.isEmpty)
                    } else {
                        let modes = session.syncFeed().checkModes(id: device.id)
                        if modes.contains(.emoji) {
                            Button("Проверить по эмодзи") { checking = .emoji }
                        }
                        if modes.contains(.scanQr) {
                            Button("Сканировать QR-код") { checking = .scanQr }
                        }
                        if modes.contains(.showQr) {
                            Button("Показать QR-код") { checking = .showQr }
                        }
                        Button("Завершить сессию…", role: .destructive) { confirming = true }
                            .confirmationDialog("Завершить сессию на устройстве \(device.id)?",
                                                isPresented: $confirming, titleVisibility: .visible) {
                                Button("Завершить сессию", role: .destructive, action: revoke)
                                Button("Отмена", role: .cancel) {}
                            }
                    }
                } footer: {
                    Text("На этом устройстве потребуется повторный вход. Убедитесь, что у вас останется доступ к ключам.")
                }
            }
            if let failure { Text(failure).foregroundStyle(.red) }
        }
        .disabled(busy)
        .overlay { if busy { ProgressView() } }
        .groupedScreen()
        .navigationTitle("Сведения об устройстве")
        .navigationDestination(item: $checking) { mode in
            VerificationScreen(session: session, target: .device(device, mode))
        }
        .navigationBarBackButtonHidden(busy)
        .interactiveDismissDisabled(busy)
        .onDisappear { password = ""; challenge = nil }
    }

    private func revoke() {
        guard !busy, !device.current else { return }
        busy = true
        failure = nil
        let secret = password
        password = ""
        Task {
            defer { busy = false }
            do {
                challenge = try await Task.detached { [session, device, challenge] in
                    if let challenge {
                        try challenge.confirm(password: secret)
                        return nil as DeviceChallenge?
                    }
                    return try session.revokeDevice(id: device.id)
                }.value
                if challenge == nil { completed() }
            } catch ChatError.DevicePassword {
                failure = String(localized: "Сервер не подтвердил пароль. Проверьте пароль или начните заново.")
            } catch ChatError.UnsupportedAuth {
                failure = String(localized: "Сервер требует другой способ подтверждения. Он пока не поддерживается.")
            } catch {
                challenge = nil
                failure = String(localized: "Завершение сессии не подтверждено. Обновите список устройств.")
            }
        }
    }
}

struct VerificationScreen: View {
    enum Target: Sendable {
        case device(DeviceInfo, CheckMode)
        case contact(String)
        case incoming(ContactRequest)

        var contactID: String? {
            switch self {
            case .device: nil
            case .contact(let id): id
            case .incoming(let request): request.userId
            }
        }

        func start(_ session: Session) throws -> DeviceCheck {
            switch self {
            case .device(let device, let mode): try session.verifyDevice(id: device.id, mode: mode)
            case .contact(let user): try session.verifyUser(userId: user)
            case .incoming(let request): try session.acceptContact(request: request)
            }
        }
    }

    let session: Session
    let target: Target
    @Environment(\.scenePhase) private var phase
    @State private var check: DeviceCheck?
    @State private var state: CheckState = .waiting
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Form {
            SecurityMark(symbol: isQR ? "qrcode" : "checkmark.shield")
            if case .device(let device, _) = target {
                Section("Устройство") {
                    Text(verbatim: device.name)
                    Text(verbatim: device.id).font(.body.monospaced())
                }
            } else if let id = target.contactID {
                Text(verbatim: id).font(.body.monospaced())
            }
            Section {
                switch state {
                case .waiting:
                    if target.contactID != nil {
                        Text("Ждём ответа собеседника…")
                    } else {
                        Text("На втором устройстве откройте «Настройки → Устройства» и примите запрос проверки.")
                    }
                    ProgressView()
                case .qr(let width, let modules):
                    Text("Отсканируйте код со своего второго устройства. Не пересылайте его.")
                    if phase == .active {
                        VerificationCode(width: Int(width), modules: modules)
                    }
                case .scan:
                    if let check { VerificationScanner(check: check) }
                case .scanned:
                    Text("Вы только что отсканировали код выбранным устройством?")
                    Button("Да, это я") { respond(.match) }
                    Button("Нет, отменить", role: .destructive) { respond(.cancel) }
                case .compare(let symbols):
                    if target.contactID != nil {
                        Text("Сверьте с собеседником все семь эмодзи по порядку лично или по знакомому каналу связи.")
                    } else {
                        Text("Сравните все семь эмодзи на обоих устройствах в том же порядке.")
                    }
                    if phase == .active {
                        LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 4)) {
                            ForEach(symbols.indices, id: \.self) { i in
                                Text(verbatim: symbols[i]).font(.largeTitle)
                                    .frame(maxWidth: .infinity, minHeight: 58)
                                    .background(Color(.secondarySystemFill), in: RoundedRectangle(cornerRadius: 12))
                            }
                        }.environment(\.layoutDirection, .leftToRight)
                        Button("Все совпадают") { respond(.match) }
                        Button("Не совпадают", role: .destructive) { respond(.mismatch) }
                    }
                case .confirmed:
                    if target.contactID != nil { Text("Ждём ответа собеседника…") }
                    else { Text("Ждём подтверждения второго устройства…") }
                case .done:
                    if target.contactID != nil { Label("Контакт проверен", systemImage: "checkmark.circle") }
                    else { Label("Устройство проверено", systemImage: "checkmark.circle") }
                case .cancelled:
                    Text("Проверка отменена")
                case .failed:
                    Text("Проверка не завершена. Убедитесь, что оба устройства в сети, и начните заново.")
                }
            }
            Button(state == .done || state == .failed || state == .cancelled ? String(localized: "Закрыть") : String(localized: "Отменить")) {
                dismiss()
            }
        }
        .groupedScreen()
        .navigationTitle(isQR ? String(localized: "Проверка по QR-коду") : String(localized: "Проверка по эмодзи"))
        .task {
            do {
                let flow = try await Task.detached { [session, target] in try target.start(session) }.value
                guard !Task.isCancelled else { _ = flow.answer(choice: .cancel); return }
                check = flow
                while let update = await flow.next() {
                    guard !Task.isCancelled else { return }
                    state = update
                }
            } catch { state = .failed }
        }
        .onDisappear { _ = check?.answer(choice: .cancel) }
    }

    private var isQR: Bool {
        if case .device(_, let mode) = target { return mode != .emoji }
        return false
    }

    private func respond(_ choice: CheckAnswer) {
        if check?.answer(choice: choice) == true {
            state = choice == .match ? .confirmed : .cancelled
        }
    }
}
