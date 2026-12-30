import SwiftUI
import AVKit
import LiveKit

@MainActor
package final class CallWindow: ObservableObject {
    enum ShareState { case idle, starting, active, stopping, failed }
    let attempt: UInt64
    let group: Bool
    weak var media: MediaSession?
    var sharingChanged: ((Bool) -> Void)?
    var stage: CallWindow { self }
    @Published private(set) var names = [String: String]()
    @Published private(set) var cameras = [String: VideoTrack]()
    @Published private(set) var local: LocalVideoTrack?
    @Published private(set) var shared: VideoTrack?
    @Published private(set) var presenter: String?
    @Published private(set) var speaker: String?
    @Published var pin: String?
    @Published private(set) var active = false
    @Published private(set) var recovering = false
    @Published private(set) var videoOn = false
    @Published private(set) var audioOn = false
    @Published private(set) var changing = Set<MediaTrack>()
    @Published var problem: MediaTrack?
    @Published var shareState = ShareState.idle {
        didSet {
            if (oldValue == .active) != (shareState == .active) { sharingChanged?(shareState == .active) }
        }
    }
    private(set) var cameraAllowed = true
    private var closed = false
    var sharing: Bool { shareState == .starting || shareState == .active }
    var canShare: Bool { active && !recovering && !names.isEmpty && UIApplication.shared.applicationState != .background }
    var people: [String] { names.keys.sorted() + [""] }
    var featured: String { pin ?? speaker ?? people[0] }

    init(attempt: UInt64, group: Bool) {
        self.attempt = attempt
        self.group = group
    }

    func receive(_ event: MediaEvent) {
        guard !closed else { return }
        switch event {
        case .activated(attempt, _): active = true
        case .changed(attempt, .camera, let enabled): videoOn = enabled
        case .changed(attempt, .microphone, let enabled): audioOn = enabled
        case .trackFailed(attempt, let track): problem = track
        case .reconnecting(attempt, let value): recovering = value
        case .ended(attempt), .failed(attempt):
            updateParticipants(attempt, names: [:])
            active = false
            local = nil
            videoOn = false
            audioOn = false
            speaker = nil
            pin = nil
            closed = true
            media = nil
        default: break
        }
    }

    func updateParticipants(_ id: UInt64, names: [String: String]) {
        guard id == attempt, !closed else { return }
        self.names = names
        if let speaker, !people.contains(speaker) { self.speaker = nil }
        if let pin, !people.contains(pin) { self.pin = nil }
        cameras = cameras.filter { names[$0.key] != nil }
        if let presenter, names[presenter] == nil { shared = nil; self.presenter = nil }
        if names.isEmpty && sharing { media?.toggleShare(id) }
    }

    func speaking(_ id: String?) {
        guard !closed else { return }
        speaker = id.flatMap { people.contains($0) ? $0 : nil }
    }

    func video(cameras: [String: VideoTrack], local: LocalVideoTrack?, shared: VideoTrack?, presenter: String?) {
        guard !closed else { return }
        self.cameras = cameras.filter { names[$0.key] != nil }
        self.local = local
        self.presenter = presenter.flatMap { names[$0] == nil ? nil : $0 }
        self.shared = self.presenter == nil ? nil : shared
    }

    func busy(_ track: MediaTrack, _ value: Bool) {
        if value { changing.insert(track) } else {
            changing.remove(track)
            if track == .camera && videoOn && !cameraAllowed { set(.camera, false) }
        }
    }

    func set(_ track: MediaTrack, _ enabled: Bool) {
        guard active, !changing.contains(track), let media else { return }
        if track == .camera && enabled { cameraAllowed = true }
        problem = nil
        busy(track, true)
        Task {
            do { try await media.set(attempt, track: track, enabled: enabled) }
            catch {
                guard !closed else { return }
                if enabled { problem = track }
                else { media.stopNow(attempt, failed: true) }
            }
        }
    }

    func suspendCamera() {
        cameraAllowed = false
        if videoOn { set(.camera, false) }
    }

    func suspendVideo() {
        suspendCamera()
        if sharing { media?.toggleShare(attempt) }
    }

    func flip() {
        guard let camera = local?.capturer as? CameraCapturer,
              let device = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video,
                  position: camera.device?.position == .front ? .back : .front) else { problem = .camera; return }
        Task { await media?.switchCamera(attempt, device.uniqueID) }
    }
}

private struct CallVideo: UIViewRepresentable {
    let track: VideoTrack
    var fit = false
    func makeUIView(context: Context) -> VideoView { VideoView() }
    func updateUIView(_ view: VideoView, context: Context) {
        view.layoutMode = fit ? .fit : .fill
        view.track = track
    }
    static func dismantleUIView(_ view: VideoView, coordinator: ()) { view.track = nil }
}

private struct Routes: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView { AVRoutePickerView() }
    func updateUIView(_ view: AVRoutePickerView, context: Context) {}
}

struct CallScreen<Portrait: View>: View {
    let call: CallInfo
    let title: String
    @ObservedObject var calls: Calls
    @ObservedObject var panel: CallWindow
    let end: () -> Void
    let chat: () -> Void
    @ViewBuilder let portrait: () -> Portrait
    @Environment(\.accessibilityReduceMotion) private var reduced
    @Environment(\.scenePhase) private var phase
    @State private var more = false
    @State private var members = false
    @State private var confirm = false
    @State private var expanded = false
    @State private var corner = 0
    @State private var speaker = AudioManager.shared.isSpeakerOutputPreferred

    private var incoming: Bool { call.phase == .incoming }
    private var shareLabel: LocalizedStringKey { panel.shareState == .active ? "Вы показываете Federra" : "Подключение…" }
    private var group: Bool { panel.group || panel.names.count > 1 }
    private var remote: VideoTrack? { panel.cameras.values.first }
    private var single: Bool { !group && panel.shared == nil && (remote != nil || panel.local != nil) }
    private var status: String {
        if call.phase == .failed, let problem = calls.problem { return problem }
        if call.phase != .active { return call.status }
        if let id = panel.presenter { return name(id) + " " + String(localized: "показывает окно") + " · " + call.status }
        if group { return "\(panel.people.count) " + String(localized: "в звонке") + " · " + call.status }
        return call.status
    }

    var body: some View {
        if calls.minimized || call.phase.finished {
            banner
        } else {
            GeometryReader { geo in
                let wide = geo.size.width > geo.size.height
                let focus = expanded && panel.shared != nil && wide && !panel.sharing
                ZStack {
                    backdrop
                    VStack(spacing: 8) {
                        if incoming {
                            hero(wide)
                            answers
                        } else {
                            if !focus { header }
                            if panel.shared != nil || group {
                                stage(wide)
                            } else if single {
                                preview(wide)
                            } else { hero(wide) }
                            if !focus {
                                notice
                                strip(wide)
                            }
                        }
                    }
                    .padding(.horizontal, 11).padding(.vertical, wide ? 2 : 8)
                    .frame(maxWidth: 640).frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                .buttonStyle(.plain).foregroundStyle(.white)
                .environment(\.colorScheme, .dark)
                .animation(reduced ? nil : .easeInOut(duration: 0.22), value: panel.featured)
                .animation(reduced ? nil : .easeInOut(duration: 0.22), value: corner)
            }
            .onChange(of: panel.presenter) { expanded = false }
            .sheet(isPresented: $more) { menu.presentationDetents([.medium, .large]) }
            .sheet(isPresented: $members) { people.presentationDetents([.medium, .large]) }
            .alert("Показать Federra?", isPresented: $confirm) {
                Button("Отмена", role: .cancel) {}
                Button("Начать показ") {
                    guard phase == .active, panel.canShare, !panel.sharing else { return }
                    panel.media?.toggleShare(panel.attempt)
                }
            } message: {
                Text("Участники увидят всё, что вы откроете в Federra, включая чаты и фото. Звук приложения не передаётся. При выходе из приложения показ остановится.")
            }
        }
    }

    @ViewBuilder private var backdrop: some View {
        Color(red: 0.065, green: 0.09, blue: 0.14).ignoresSafeArea()
        if single {
            if let remote { CallVideo(track: remote).ignoresSafeArea() }
            else if let local = panel.local { CallVideo(track: local).ignoresSafeArea() }
            LinearGradient(colors: [.black.opacity(0.55), .clear, .clear, .black.opacity(0.42)],
                           startPoint: .top, endPoint: .bottom).ignoresSafeArea()
        } else if incoming || (!group && panel.shared == nil) {
            portrait().scaleEffect(9).blur(radius: 56).opacity(0.65).accessibilityHidden(true)
            LinearGradient(colors: [.clear, .black.opacity(0.76)], startPoint: .top, endPoint: .bottom).ignoresSafeArea()
        }
    }

    private func hero(_ wide: Bool) -> some View {
        VStack(spacing: wide ? 6 : 16) {
            Spacer(minLength: 0)
            portrait().clipShape(Circle()).overlay(Circle().strokeBorder(.white.opacity(0.22), lineWidth: 5))
                .scaleEffect(wide ? 0.54 : 1).frame(height: wide ? 84 : 152)
            Text(verbatim: title).font(.title.bold()).lineLimit(2).minimumScaleFactor(0.7).multilineTextAlignment(.center)
            if incoming {
                Label(call.video ? "Входящий видеозвонок" : "Входящий звонок", systemImage: call.video ? "video" : "phone")
            } else {
                Label(status, systemImage: "lock").monospacedDigit()
            }
            Spacer(minLength: 0)
        }.frame(maxWidth: .infinity)
    }

    private var answers: some View {
        HStack(spacing: 4) {
            answer("Отклонить", "phone.down.fill", .red, nil)
            if call.video {
                answer("Без камеры", "mic", .white, false)
                answer("С видео", "video", .green, true)
            } else { answer("Принять", "phone.fill", .green, false) }
        }.padding(.bottom, 15)
    }

    private func answer(_ label: LocalizedStringKey, _ icon: String, _ color: Color, _ video: Bool?) -> some View {
        Button {
            if let video { calls.request = .init(room: call.room, video: video, answer: call.id) }
            else { end() }
        } label: {
            VStack(spacing: 10) {
                Image(systemName: icon).font(.title2).foregroundStyle(color == .white ? .black : .white)
                    .frame(width: 68, height: 68).background(color, in: Circle())
                Text(label).font(.subheadline.weight(.semibold)).lineLimit(2).minimumScaleFactor(0.75)
            }.frame(maxWidth: .infinity)
        }.disabled(video != nil && (calls.recording || calls.starting))
    }

    private func circle(_ icon: String, _ title: LocalizedStringKey, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon).frame(width: 44, height: 44)
                .background(.black.opacity(0.36), in: Circle()).overlay(Circle().strokeBorder(.white.opacity(0.13)))
        }.accessibilityLabel(Text(title))
    }

    private var header: some View {
        HStack {
            circle("chevron.down", "Свернуть") { calls.minimized = true }
            Spacer()
            if group || single || panel.shared != nil {
                VStack(spacing: 3) {
                    Text(verbatim: title).font(.headline)
                    Label(status, systemImage: "lock").monospacedDigit().font(.caption)
                }.lineLimit(1).minimumScaleFactor(0.7)
            }
            Spacer()
            if group { circle("person.2", "Участники") { members = true } }
            else { circle("message", "В чат", action: chat) }
        }
    }

    private func preview(_ wide: Bool) -> some View {
        GeometryReader { geo in
            if panel.local != nil && remote != nil {
                Button { corner = (corner + 1) % 4 } label: {
                    tile("", allowPin: false)
                        .frame(width: wide ? 86 : 108, height: wide ? 112 : 148)
                }
                .accessibilityLabel("Переместить своё видео")
                .frame(maxWidth: .infinity, maxHeight: .infinity,
                       alignment: [.bottomTrailing, .bottomLeading, .topLeading, .topTrailing][corner])
                .simultaneousGesture(DragGesture(coordinateSpace: .named("preview")).onEnded { drag in
                    let left = drag.location.x < geo.size.width / 2
                    corner = drag.location.y < geo.size.height / 2 ? (left ? 2 : 3) : (left ? 1 : 0)
                })
            }
        }.coordinateSpace(name: "preview")
    }

    private func name(_ id: String) -> String { panel.names[id] ?? String(localized: "Вы") }

    private func tile(_ id: String, allowPin: Bool = true) -> some View {
        let pinned = panel.pin == id
        let talking = panel.speaker == id && !panel.recovering
        let shape = RoundedRectangle(cornerRadius: 18, style: .continuous)
        return ZStack {
            Color.white.opacity(0.1)
            if let track = panel.cameras[id] { CallVideo(track: track) }
            else if id.isEmpty, let local = panel.local { CallVideo(track: local) }
            else {
                Text(verbatim: String(name(id).prefix(1))).font(.title.bold())
                    .frame(width: 62, height: 62).background(.blue.gradient, in: Circle())
            }
        }.clipShape(shape)
        .overlay(alignment: .bottomLeading) {
            HStack(spacing: 4) {
                if talking { Image(systemName: "waveform").foregroundStyle(.mint) }
                if id.isEmpty && !panel.audioOn { Image(systemName: "mic.slash") }
                Text(verbatim: name(id)).lineLimit(1)
            }.font(.caption.weight(.semibold)).padding(7).background(.black.opacity(0.6), in: Capsule()).padding(7)
        }
        .overlay(alignment: .topTrailing) {
            if allowPin {
                circle(pinned ? "pin.fill" : "pin", pinned ? "Открепить" : "Закрепить") { panel.pin = pinned ? nil : id }
            }
        }
        .overlay(shape.strokeBorder(talking ? Color.mint : Color.white.opacity(0.12), lineWidth: talking ? 3 : 1))
    }

    private func stage(_ wide: Bool) -> some View {
        let others = panel.people.filter { panel.shared != nil || $0 != panel.featured }
        return (wide ? AnyLayout(HStackLayout(spacing: 6)) : AnyLayout(VStackLayout(spacing: 6))) {
            if let shared = panel.shared {
                CallVideo(track: shared, fit: true).background(.black).clipShape(RoundedRectangle(cornerRadius: 16))
                    .overlay(alignment: .bottomTrailing) {
                        circle(expanded ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right",
                               expanded ? "Показать участников" : "Развернуть показ") { expanded.toggle() }.padding(6)
                    }
            } else { tile(panel.featured) }
            if !(expanded && panel.shared != nil), !others.isEmpty {
                GeometryReader { size in
                    ScrollView(wide ? .vertical : .horizontal) {
                        (wide ? AnyLayout(VStackLayout(spacing: 6)) : AnyLayout(HStackLayout(spacing: 6))) {
                            ForEach(others, id: \.self) { id in
                                tile(id, allowPin: panel.shared == nil)
                                    .frame(width: wide ? size.size.width : max(100, (size.size.width + 6) / CGFloat(others.count) - 6),
                                           height: wide ? max(92, (size.size.height + 6) / CGFloat(others.count) - 6) : size.size.height)
                            }
                        }
                    }
                }.frame(width: wide ? 152 : nil, height: wide ? nil : (panel.shared == nil && panel.pin == nil ? 192 : 120))
            }
        }
    }

    private func share() {
        if panel.sharing { panel.media?.toggleShare(panel.attempt) }
        else { confirm = true }
    }

    private func controls(_ label: LocalizedStringKey, _ icon: String, _ color: Color = .clear,
                          action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(spacing: 3) {
                Image(systemName: icon).font(.title3).frame(width: 48, height: 44)
                    .foregroundStyle(color == .white ? .black : .white).background(color, in: Capsule())
                Text(label).font(.caption2.bold()).minimumScaleFactor(0.65).lineLimit(1)
            }.frame(maxWidth: .infinity).contentShape(Rectangle())
        }
    }

    private func strip(_ wide: Bool) -> some View {
        HStack(spacing: 0) {
            controls(panel.audioOn ? "Микрофон" : "Микр. выкл.", panel.audioOn ? "mic" : "mic.slash", panel.audioOn ? .clear : .white) {
                panel.set(.microphone, !panel.audioOn)
            }.accessibilityLabel(panel.audioOn ? Text("Выключить микрофон") : Text("Включить микрофон"))
                .disabled(!panel.active || panel.changing.contains(.microphone))
            controls("Камера", panel.videoOn ? "video" : "video.slash", panel.videoOn ? .clear : .white) {
                panel.set(.camera, !panel.videoOn)
            }.accessibilityValue(panel.videoOn ? Text("Включено") : Text("Выключено"))
                .disabled(!panel.active || panel.changing.contains(.camera))
            controls(panel.sharing ? "Стоп" : "Показ", panel.sharing ? "stop.fill" : "rectangle.on.rectangle",
                     panel.sharing ? .blue : .clear, action: share)
                .disabled(!panel.sharing && (!panel.canShare || panel.shareState == .stopping))
            controls("Ещё", "ellipsis") { more = true }
            controls("Завершить", "phone.down.fill", .red, action: end)
        }
        .padding(.vertical, wide ? 3 : 13).padding(.horizontal, 6)
        .frame(maxWidth: 430)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 38, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 38, style: .continuous).strokeBorder(.white.opacity(0.15)))
    }

    @ViewBuilder private var notice: some View {
        if panel.sharing {
            HStack {
                Label(shareLabel, systemImage: "rectangle.on.rectangle")
                Button("Стоп", action: share).bold().frame(minWidth: 44, minHeight: 44)
            }.font(.subheadline).padding(.horizontal).background(.blue, in: Capsule())
        }
        if panel.recovering || call.phase == .reconnecting {
            Label("Восстановление связи…", systemImage: "arrow.clockwise")
                .font(.footnote).padding(10).background(.black.opacity(0.65), in: Capsule())
        } else if panel.problem != nil || panel.shareState == .failed {
            HStack {
                Text(panel.problem == .camera ? "Камера недоступна. Проверьте доступ в настройках." :
                        panel.problem != nil ? "Микрофон недоступен" : "Не удалось показать окно. Проверьте доступ и повторите попытку.")
                Button("Повторить") {
                    if let track = panel.problem { panel.set(track, true) }
                    else { share() }
                }.bold().frame(minHeight: 44)
            }.font(.footnote).padding(.horizontal).background(.black.opacity(0.7), in: RoundedRectangle(cornerRadius: 18))
        }
    }

    private var banner: some View {
        HStack {
            VStack(alignment: .leading) {
                Text(verbatim: title).font(.subheadline.bold()).lineLimit(1)
                Group {
                    if panel.sharing { Text(shareLabel) }
                    else { Text(verbatim: status) }
                }.font(.caption).lineLimit(call.phase == .failed ? nil : 2).monospacedDigit()
            }.frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle()).onTapGesture { calls.minimized = false }
            if !call.phase.finished {
                if panel.sharing { Button("Стоп", action: share).frame(minWidth: 44, minHeight: 44) }
                circle("chevron.up", "Открыть") { calls.minimized = false }
                circle(panel.audioOn ? "mic" : "mic.slash", "Микрофон") { panel.set(.microphone, !panel.audioOn) }
                    .disabled(!panel.active || panel.changing.contains(.microphone))
                circle("phone.down.fill", "Завершить", action: end).background(.red, in: Circle())
            } else if call.phase == .failed && calls.problem == String(localized: "Разрешите доступ к микрофону в настройках.") {
                Link("Язык и разрешения", destination: URL(string: UIApplication.openSettingsURLString)!)
            }
        }.padding(8).foregroundStyle(.white).background(Color(red: 0.08, green: 0.14, blue: 0.22))
    }

    private var menu: some View {
        NavigationStack {
            List {
                HStack {
                    Label("Вывод звука", systemImage: "speaker.wave.2")
                    Spacer()
                    Routes().frame(width: 44, height: 44)
                }
                Toggle("Динамик", isOn: $speaker)
                    .onChange(of: speaker) { AudioManager.shared.isSpeakerOutputPreferred = speaker }
                if panel.videoOn {
                    Button("Повернуть камеру", systemImage: "camera.rotate") { more = false; panel.flip() }
                        .disabled(panel.changing.contains(.camera))
                }
                NavigationLink { peopleList } label: { Label("Участники", systemImage: "person.2") }
                Button(panel.sharing ? "Остановить показ" : "Показать Federra", systemImage: "rectangle.on.rectangle") {
                    more = false
                    share()
                }.disabled(!panel.sharing && (!panel.canShare || panel.shareState == .stopping))
                Button("Вернуться в чат", systemImage: "message") { more = false; chat() }
                Link("Язык и разрешения", destination: URL(string: UIApplication.openSettingsURLString)!)
            }.navigationTitle("Звонок").navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Готово") { more = false } }
        }
    }

    private var people: some View {
        NavigationStack { peopleList.toolbar { Button("Готово") { members = false } } }
    }

    private var peopleList: some View {
        List(panel.people, id: \.self) { id in
            HStack {
                VStack(alignment: .leading) {
                    Text(verbatim: name(id))
                    if !id.isEmpty { Text(verbatim: id).font(.caption).foregroundStyle(.secondary) }
                }
                Spacer()
                if group && panel.shared == nil {
                    Button(panel.pin == id ? "Открепить" : "Закрепить") {
                        panel.pin = panel.pin == id ? nil : id
                        members = false
                        more = false
                    }
                }
            }
        }.navigationTitle("Участники").navigationBarTitleDisplayMode(.inline)
    }
}
