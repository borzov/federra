import LocalAuthentication
import SwiftUI

@MainActor
final class AppLock: ObservableObject {
    nonisolated static let key = "federra.appLock"
    @Published private(set) var locked: Bool
    @Published private(set) var checking = false
    @Published private(set) var error: String?
    private let defaults: UserDefaults
    private let evaluate: (LAContext, String) async throws -> Bool
    private var context: LAContext?
    private var promptOnActivation: Bool

    init(defaults: UserDefaults = .standard,
         evaluate: @escaping (LAContext, String) async throws -> Bool = { context, reason in
             try await context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason)
         }) {
        self.evaluate = evaluate
        self.defaults = defaults
        let enabled = defaults.bool(forKey: Self.key)
        locked = enabled
        promptOnActivation = enabled
    }

    func background() {
        context?.invalidate()
        context = nil
        checking = false
        error = nil
        locked = defaults.bool(forKey: Self.key)
        promptOnActivation = locked
    }

    @discardableResult
    func activate() -> Task<Void, Never>? {
        guard promptOnActivation else { return nil }
        promptOnActivation = false
        return authenticate()
    }

    @discardableResult
    func authenticate(setting: Bool? = nil) -> Task<Void, Never>? {
        guard !checking else { return nil }
        if setting != nil && locked { return nil }
        if setting == nil && !locked { return nil }
        let request = LAContext()
        error = nil
        checking = true
        context = request
        let reason = setting == nil
            ? String(localized: "Разблокируйте Federra, чтобы открыть чаты.")
            : String(localized: "Подтвердите изменение блокировки Federra.")
        return Task {
            guard context === request else { return }
            defer {
                if context === request {
                    context = nil
                    checking = false
                }
            }
            do {
                guard try await evaluate(request, reason) else { return }
            } catch {
                guard context === request else { return }
                self.error = (error as? LAError)?.code == .passcodeNotSet
                    ? String(localized: "Для блокировки Federra настройте код-пароль в настройках устройства.")
                    : String(localized: "Не удалось подтвердить личность. Повторите попытку.")
                return
            }
            // Ignore authentication that finished after the app went into the background.
            guard context === request else { return }
            if let setting {
                defaults.set(setting, forKey: Self.key)
            } else {
                locked = false
            }
        }
    }
}

struct LockControls: View {
    @EnvironmentObject private var lock: AppLock
    @AppStorage(AppLock.key) private var enabled = false

    var body: some View {
        Section {
            Toggle(isOn: Binding(
                get: { enabled },
                set: { lock.authenticate(setting: $0) }
            )) {
                SettingsLabel(title: "Блокировка приложения", icon: "lock", color: .blue)
            }.disabled(lock.checking)
            if let error = lock.error { Text(error).foregroundStyle(.red) }
        } footer: {
            Text("При запуске и после ухода в фон потребуется Face ID, Touch ID или код-пароль устройства.")
        }
    }
}

struct ProtectedInbox: View {
    @ObservedObject var notifications: Notifications
    @Environment(\.scenePhase) private var phase
    @EnvironmentObject private var playback: VoicePlayback
    @StateObject private var lock = AppLock()
    @State private var opened = false

    var body: some View {
        ZStack {
            Color(.systemBackground).ignoresSafeArea()
            if opened || !lock.locked {
                Inbox(notifications: notifications)
                    .environment(\.openURL, OpenURLAction { url in
                        guard let room = linkedRoom(link: url.absoluteString) else { return .systemAction }
                        notifications.route = NoticeRoute(room: room, tag: nil, event: linkedEvent(link: url.absoluteString))
                        return .handled
                    })
                    .environmentObject(lock)
                    .disabled(lock.locked)
                    .accessibilityHidden(lock.locked || phase != .active)
                    .onAppear { opened = true }
            }
        }
        .onAppear { notifications.lock = lock }
        .background(PrivacyCover(lock: lock, active: phase == .active))
        .onChange(of: phase, initial: true) { _, next in
            if next == .background {
                lock.background()
                if lock.locked { playback.stop() }
            } else if next == .active {
                lock.activate()
            }
        }
        .onOpenURL { url in
            if let room = linkedRoom(link: url.absoluteString) {
                notifications.route = NoticeRoute(room: room, tag: nil, event: linkedEvent(link: url.absoluteString))
            }
        }
    }
}

// A separate window covers presented sheets and alerts as well as the chat.
private struct PrivacyCover: UIViewRepresentable {
    @ObservedObject var lock: AppLock
    let active: Bool

    final class Anchor: UIView {
        private var cover: UIWindow?
        var screen: LockScreen? { didSet { update() } }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            update()
        }

        private func update() {
            guard let window, let scene = window.windowScene, let screen else {
                let restoreKey = cover?.isKeyWindow == true
                cover?.isHidden = true
                cover = nil
                if restoreKey { self.window?.makeKey() }
                return
            }
            if let host = cover?.rootViewController as? UIHostingController<LockScreen> {
                host.rootView = screen
            } else {
                let overlay = UIWindow(windowScene: scene)
                overlay.windowLevel = .alert + 1
                overlay.rootViewController = UIHostingController(rootView: screen)
                overlay.backgroundColor = .systemBackground
                overlay.isHidden = false
                cover = overlay
            }
            if screen.lock.locked {
                window.endEditing(true)
                cover?.makeKey()
            }
        }
    }

    func makeUIView(context: Context) -> Anchor { Anchor() }
    func updateUIView(_ view: Anchor, context: Context) {
        view.screen = active && !lock.locked ? nil : LockScreen(lock: lock, active: active)
    }
}

private struct LockScreen: View {
    @ObservedObject var lock: AppLock
    let active: Bool

    var body: some View {
        VStack(spacing: 18) {
            Raven(size: 98)
            Text(verbatim: "Federra").font(.title.bold())
            if active && lock.locked {
                if lock.checking {
                    ProgressView()
                } else {
                    if let error = lock.error { Text(error).multilineTextAlignment(.center) }
                    Button("Разблокировать", systemImage: "lock.open") { lock.authenticate() }.buttonStyle(.borderedProminent)
                }
            }
        }
        .padding()
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color(.systemBackground).ignoresSafeArea())
    }
}
