import AVFoundation
import SwiftUI
import WebKit

extension CallPhase {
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
        case .failed: String(localized: "Защищённый звонок недоступен. Проверьте браузер, защиту комнаты и поддержку MatrixRTC на сервере.")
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
    @Published private(set) var launch: CallLaunch?
    @Published private(set) var permissionDenied = false
    @Published var minimized = false
    @Published var recording = false
    @Published private(set) var starting = false
    private var generation = UUID()

    func refresh(_ session: Session) {
        let current = session.callInfo()
        let denied = launch != nil && (AVCaptureDevice.authorizationStatus(for: .audio) == .denied
            || AVCaptureDevice.authorizationStatus(for: .video) == .denied)
        if denied != permissionDenied { permissionDenied = denied }
        if let event = request?.answer, current?.id != event || current?.phase != .incoming {
            request = nil
        }
        if current != info {
            if current?.id != info?.id || current?.phase.finished != false { launch = nil }
            info = current
        }
    }

    func start(_ request: Request, session: Session) {
        guard !recording, !starting else { return }
        starting = true
        let token = generation
        Task {
            let raw = try? await Task.detached {
                try session.startCall(roomId: request.room, video: request.video, answering: request.answer)
            }.value
            guard generation == token else {
                if let raw { session.endCall(id: raw.id) }
                return
            }
            starting = false
            refresh(session)
            guard let raw, raw.id == info?.id, URL(string: raw.url) != nil, info?.phase.finished == false else { return }
            minimized = false
            launch = raw
        }
    }

    func stop(_ session: Session?) {
        generation = UUID()
        request = nil
        starting = false
        if let session, let call = session.callInfo(), !call.phase.finished {
            session.endCall(id: call.id)
        }
        launch = nil
        info = nil
    }
}

struct CallOverlay: ViewModifier {
    let session: Session?
    let rooms: [Chat]
    let system: SystemCalls?
    @Binding var startingOrRecording: Bool
    @StateObject private var calls = Calls()
    @StateObject private var share = CallShare()
    @EnvironmentObject private var lock: AppLock
    @EnvironmentObject private var playback: VoicePlayback
    @Environment(\.scenePhase) private var phase

    func body(content: Content) -> some View {
        content.environmentObject(calls)
            .safeAreaInset(edge: .top, spacing: 0) {
                if let session, let info = calls.info, !lock.locked {
                    controls(session, info)
                }
            }
            .overlay {
                if let session, let launch = calls.launch, let url = URL(string: launch.url) {
                    CallWindow(url: url, widgetPort: Int(launch.widgetPort), share: share, muteCamera: phase == .background || calls.minimized) {
                        calls.stop(session)
                    }
                    .id(calls.info?.id)
                    .opacity(calls.minimized ? 0 : 1)
                    .allowsHitTesting(!calls.minimized)
                    .accessibilityHidden(calls.minimized)
                    .safeAreaInset(edge: .top, spacing: 0) {
                        if !calls.minimized, let info = calls.info { controls(session, info) }
                    }
                }
            }
            .alert("Element Call", isPresented: Binding(get: { calls.request != nil }, set: {
                if !$0 { calls.request = nil }
            }), presenting: calls.request) { request in
                Button("Открыть") {
                    guard let session, !lock.locked, phase == .active else { return }
                    playback.stop()
                    calls.start(request, session: session)
                }
                Button("Отмена", role: .cancel) {
                    if let event = request.answer { system?.cancelAnswer(event) }
                }
            } message: { _ in
                Text("Element Call 0.30.2 (GitHub) будет обрабатывать ваш Matrix ID, данные устройства, комнаты и участников, а также ключи шифрования звонка.")
            }
            .alert("Показать окно Federra участникам звонка? Будут видны и открытые чаты.", isPresented: $share.requested) {
                Button("Отмена", role: .cancel) { share.stop() }
                Button("Продолжить") { share.start() }
            }
            .onChange(of: phase) { if phase == .background { share.stop() } }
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
            .onChange(of: calls.starting || calls.recording || calls.request != nil, initial: true) {
                startingOrRecording = calls.starting || calls.recording || calls.request != nil
            }
            .onDisappear {
                share.stop()
                system?.locked()
                calls.stop(session)
            }
            .onChange(of: lock.locked) {
                if lock.locked {
                    share.stop()
                    system?.locked()
                    calls.stop(session)
                }
            }
    }

    private func controls(_ session: Session, _ call: CallInfo) -> some View {
        HStack {
            if calls.launch != nil {
                Button { calls.minimized.toggle() } label: {
                    Image(systemName: calls.minimized ? "chevron.up" : "chevron.down")
                        .frame(width: 44, height: 44)
                }.accessibilityLabel(calls.minimized ? Text("Открыть") : Text("Свернуть"))
            }
            VStack(alignment: .leading) {
                Text(verbatim: rooms.first(where: { $0.id == call.room })?.title ?? "Element Call")
                    .lineLimit(1).font(.headline)
                Text(verbatim: call.status).font(.subheadline).monospacedDigit()
            }.accessibilityElement(children: .combine)
            Spacer()
            if calls.launch != nil && calls.permissionDenied && !share.active {
                Link(destination: URL(string: UIApplication.openSettingsURLString)!) {
                    Image(systemName: "gearshape").frame(width: 44, height: 44)
                }.accessibilityLabel("Язык и разрешения")
            }
            if share.active {
                Button("Остановить показ", systemImage: "stop.circle.fill") { share.stop() }
                    .foregroundStyle(.red).frame(minHeight: 44)
            }
            if call.phase == .incoming {
                Button {
                    calls.request = .init(room: call.room, video: call.video, answer: call.id)
                } label: {
                    Image(systemName: call.video ? "video.fill" : "phone.fill")
                        .foregroundStyle(.white).frame(width: 44, height: 44).background(.green, in: Circle())
                }.accessibilityLabel("Принять").disabled(calls.recording || calls.starting)
            }
            if !call.phase.finished {
                Button { session.endCall(id: call.id); calls.refresh(session) } label: {
                    Image(systemName: "phone.down.fill")
                        .foregroundStyle(.white).frame(width: 44, height: 44).background(.red, in: Circle())
                }.accessibilityLabel(call.phase == .incoming ? Text("Отклонить") : Text("Завершить звонок"))
            }
        }.padding(.horizontal).padding(.vertical, 6).background(.regularMaterial)
    }
}

struct CallWindow: UIViewRepresentable {
    let url: URL
    let widgetPort: Int
    let share: CallShare
    let muteCamera: Bool
    let failed: () -> Void

    static func allows(_ destination: URL, main: Bool, launch: URL, widgetPort: Int) -> Bool {
        guard destination.user == nil, destination.password == nil else { return false }
        if main {
            return destination.scheme == "http" && destination.host == "127.0.0.1"
                && destination.port == launch.port && launch.port != nil && destination.path == "/"
                && destination.query == nil && destination.fragment == launch.fragment
        }
        return destination.scheme == "http" && destination.host == "127.0.0.1"
            && destination.port == widgetPort && widgetPort != launch.port && destination.path == "/room"
            && destination.query == nil
    }

    func makeCoordinator() -> Coordinator { Coordinator(self) }
    func makeUIView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        share.install(config.userContentController, port: widgetPort)
        config.websiteDataStore = .nonPersistent()
        config.allowsInlineMediaPlayback = true
        config.mediaTypesRequiringUserActionForPlayback = []
        let web = WKWebView(frame: .zero, configuration: config)
        web.navigationDelegate = context.coordinator
        web.uiDelegate = context.coordinator
        web.scrollView.isScrollEnabled = false
        web.load(URLRequest(url: url))
        return web
    }

    func updateUIView(_ web: WKWebView, context: Context) {
        if muteCamera && web.cameraCaptureState == .active { web.setCameraCaptureState(.muted) }
    }

    static func dismantleUIView(_ web: WKWebView, coordinator: Coordinator) {
        coordinator.owner.share.stop()
        web.configuration.userContentController.removeScriptMessageHandler(forName: "callShare", contentWorld: .page)
        web.uiDelegate = nil
        web.navigationDelegate = nil
        web.setCameraCaptureState(.none)
        web.setMicrophoneCaptureState(.none)
        web.stopLoading()
        web.loadHTMLString("", baseURL: nil)
    }

    final class Coordinator: NSObject, WKNavigationDelegate, WKUIDelegate {
        let owner: CallWindow
        init(_ owner: CallWindow) { self.owner = owner }

        func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                     decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
            guard let target = action.targetFrame, let url = action.request.url,
                  CallWindow.allows(url, main: target.isMainFrame, launch: owner.url, widgetPort: owner.widgetPort) else {
                decisionHandler(.cancel)
                return
            }
            decisionHandler(.allow)
        }

        func webView(_ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin,
                     initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType,
                     decisionHandler: @escaping (WKPermissionDecision) -> Void) {
            func trusted(_ origin: WKSecurityOrigin) -> Bool {
                origin.protocol == "http" && origin.host == "127.0.0.1" && origin.port == owner.widgetPort
            }
            let allowed = !frame.isMainFrame && trusted(origin) && trusted(frame.securityOrigin)
                && UIApplication.shared.applicationState == .active
            decisionHandler(allowed ? .prompt : .deny)
        }

        func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { owner.failed() }
        func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
            owner.failed()
        }
    }
}
