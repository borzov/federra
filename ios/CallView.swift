import SwiftUI

extension CallPhase {
    func showInvitation(active: Bool, locked: Bool) -> Bool {
        self == .incoming && active && !locked
    }

    var finished: Bool {
        switch self {
        case .ended, .missed, .failed, .declined, .untrusted: true
        default: false
        }
    }
}

extension CallInfo {
    var status: String {
        switch phase {
        case .incoming: String(localized: "Входящий звонок")
        case .outgoing, .connecting: String(localized: "Подключение…")
        case .reconnecting: String(localized: "Восстановление связи…")
        case .active: String(format: "%lld:%02lld", seconds / 60, seconds % 60)
        case .ended: String(localized: "Звонок завершён")
        case .declined: String(localized: "Звонок отклонён")
        case .missed: String(localized: "Пропущенный звонок")
        case .failed: String(localized: "Не удалось установить зашифрованное соединение для звонка.")
        case .untrusted: String(localized: "В чате есть неподписанные устройства — ключи им не отправляются в строгом режиме")
        }
    }
}

@MainActor
final class Calls: ObservableObject {
    struct Request: Identifiable {
        let room: String
        let video: Bool
        let answer: String?
        let id = UUID()
    }
    @Published var request: Request?
    @Published private(set) var info: CallInfo?
    @Published private(set) var service: String?
    private(set) var problem: String?
    @Published var window: CallWindow?
    @Published var minimized = false {
        didSet { if minimized { allowInitialVideo = false; window?.suspendCamera() } }
    }
    private var allowInitialVideo = false
    @Published var recording = false
    @Published var failed = false
    var coversChat: Bool { info?.phase.finished == false && !minimized }
    var busy: Bool { starting || info?.phase.finished == false }
    var starting: Bool { request != nil }
    static weak var owner: Calls?
    private weak var session: Session?
    let waiting = CallWindow(attempt: 0, group: false)

    func background() {
        allowInitialVideo = false
        window?.suspendVideo()
    }

    func attach(_ panel: CallWindow) {
        if !allowInitialVideo || minimized || UIApplication.shared.applicationState == .background {
            panel.suspendCamera()
        }
        window = panel
    }

    func matches(_ config: DesktopCall.Config) -> Bool {
        guard Self.owner === self, let call = session?.callInfo(), call.id == info?.id, call.id == config.callId,
              call.room == config.roomId, call.phase != .incoming, !call.phase.finished else { return false }
        return window == nil
    }

    func refresh(_ session: Session) {
        let current = session.callInfo()
        let pending = current.flatMap { ($0.phase == .connecting || $0.phase == .outgoing) ? session.callServiceRequest(id: $0.id) : nil }
        if pending != service { service = pending }
        if current != info {
            problem = current.flatMap { $0.phase == .failed ? session.iosCallProblem(id: $0.id) : nil }
            if current?.id != info?.id || current?.phase.finished != false {
                window = nil
                minimized = false
                if Self.owner === self { Self.owner = nil }
            }
            info = current
        }
    }

    func start(_ request: Request, session: Session, title: String) {
        guard !recording else { return }
        do {
            try session.startIosCall(roomId: request.room, title: title, video: request.video, answer: request.answer)
            refresh(session)
            allowInitialVideo = request.video
            self.session = session
            Self.owner = self
            minimized = false
        } catch {
            refresh(session)
            failed = true
        }
    }

    func stop(_ session: Session?) {
        request = nil
        if let session, let call = session.callInfo(), !call.phase.finished {
            session.endCall(id: call.id)
        }
        if Self.owner === self { Self.owner = nil }
        window = nil
        service = nil
        problem = nil
        info = nil
    }
}

struct CallOverlay: ViewModifier {
    let session: Session?
    let rooms: [Chat]
    let openChat: (Chat) -> Void
    let system: SystemCalls?
    @Binding var startingOrRecording: Bool
    @StateObject private var calls = Calls()
    @EnvironmentObject private var lock: AppLock
    @EnvironmentObject private var playback: VoicePlayback
    @Environment(\.scenePhase) private var phase

    private var visible: CallInfo? {
        guard !lock.locked, let info = calls.info else { return nil }
        if info.phase == .incoming && !info.phase.showInvitation(active: phase == .active, locked: lock.locked) { return nil }
        return info
    }

    func body(content: Content) -> some View {
        content.environmentObject(calls)
            .accessibilityHidden(visible != nil && calls.coversChat)
            .safeAreaInset(edge: .top, spacing: 0) {
                if let info = visible, !calls.coversChat {
                    screen(info)
                }
            }
            .overlay {
                if let info = visible, calls.coversChat {
                    screen(info).accessibilityAddTraits(.isModal)
                        .onAppear {
                            UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder),
                                                            to: nil, from: nil, for: nil)
                        }
                }
            }
            .alert("Не удалось установить зашифрованное соединение для звонка.", isPresented: $calls.failed) {
                Button("Закрыть", role: .cancel) {}
            }
            .alert("Передать серверу звонка ваш Matrix ID и временный токен OpenID?", isPresented: Binding(
                get: { visible != nil && phase == .active && calls.service != nil }, set: { _ in }
            ), presenting: calls.service) { service in
                Button("Принять") {
                    if let id = visible?.id { session?.approveCallService(id: id, service: service) }
                }
                Button("Отмена", role: .cancel) { calls.stop(session) }
            } message: { service in Text(verbatim: service) }
            .onChange(of: calls.request?.id) {
                guard let request = calls.request else { return }
                calls.request = nil
                guard let session, !lock.locked, phase == .active else {
                    if let event = request.answer { system?.cancelAnswer(event) }
                    return
                }
                if system?.requestAnswer(request) == true { return }
                playback.stop()
                calls.start(request, session: session, title: rooms.first { $0.id == request.room }?.title ?? "Federra")
            }
            .onChange(of: phase) {
                if phase == .background { calls.background() }
            }
            .task(id: phase) {
                guard let session else { return }
                while !Task.isCancelled {
                    if lock.locked {
                        system?.locked()
                    } else {
                        calls.refresh(session)
                        system?.reconcile(calls.info, active: phase == .active, calls: calls)
                    }
                    try? await Task.sleep(for: .seconds(1))
                }
            }
            .onChange(of: calls.starting || calls.recording, initial: true) {
                startingOrRecording = calls.starting || calls.recording
            }
            .onDisappear {
                system?.locked()
                calls.stop(session)
            }
            .onChange(of: lock.locked) {
                if lock.locked {
                    system?.locked()
                    calls.stop(session)
                }
            }
    }

    @ViewBuilder private func screen(_ info: CallInfo) -> some View {
        if let session {
            let room = rooms.first { $0.id == info.room }
            CallScreen(call: info, title: room?.title ?? "Federra", calls: calls, panel: calls.window ?? calls.waiting, end: {
                session.endCall(id: info.id)
                calls.refresh(session)
            }, chat: {
                if let room { openChat(room) }
                calls.minimized = true
            }) {
                if let room {
                    ChatAvatar(room: room, session: session, online: true, revision: nil, size: 152)
                } else { Raven(size: 152) }
            }.id(info.id)
        }
    }
}
