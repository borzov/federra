import AVFoundation
import CoreLocation
import PhotosUI
import QuickLook
import SwiftUI
import UniformTypeIdentifiers

private struct PickedAttachment: Transferable {
    let file: PreparedFile

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .image) { try Self(file: PreparedFile(path: $0.file.path)) }
        FileRepresentation(importedContentType: .movie) { try Self(file: PreparedFile(path: $0.file.path)) }
    }
}

private struct PickedSticker: Transferable {
    let url: URL

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .image) { try copy($0.file) }
        FileRepresentation(importedContentType: .movie) { try copy($0.file) }
    }

    private static func copy(_ file: URL) throws -> Self {
        guard let size = try file.resourceValues(forKeys: [.fileSizeKey]).fileSize,
              size <= 25 * 1024 * 1024 else { throw ChatError.AttachmentSize }
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            .appendingPathExtension(file.pathExtension)
        try FileManager.default.copyItem(at: file, to: url)
        return Self(url: url)
    }
}

struct MediaMenu: View {
    let session: Session
    let room: Chat
    let timeline: Timeline?
    @State private var importing = false
    @State private var batch: UploadBatch?
    @Binding var sending: Bool
    @Binding var failure: String?
    let reload: () async -> Void
    @State private var showPoll = false
    @State private var showGallery = false
    @State private var showLocation = false
    @State private var showPhotos = false
    @State private var sticker = false
    @State private var selection = [PhotosPickerItem]()

    var body: some View {
        Menu {
            Button("Фото или видео", systemImage: "photo") { sticker = false; showPhotos = true }
            Button("Файл", systemImage: "doc") { importing = true }
            PasteButton(supportedContentTypes: [.data]) { providers in
                prepare { try await UploadBatch.prepare(providers, load: Self.pastedFile) }
            }
            Button("Стикер из фото", systemImage: "face.smiling") { sticker = true; showPhotos = true }
            Button("Геопозиция", systemImage: "mappin") { showLocation = true }
            Button("Опрос", systemImage: "chart.bar") { showPoll = true }
            Divider()
            Button("Медиа и файлы", systemImage: "photo.stack") { showGallery = true }
        } label: { Label("Вложения", systemImage: "paperclip").labelStyle(.iconOnly).font(.title3).frame(width: 44, height: 44) }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.data], allowsMultipleSelection: true) { result in
            prepare {
                try await UploadBatch.prepare(result.get()) { url in
                    let access = url.startAccessingSecurityScopedResource()
                    defer { if access { url.stopAccessingSecurityScopedResource() } }
                    return try PreparedFile(path: url.path)
                }
            }
        }
        .photosPicker(isPresented: $showPhotos, selection: $selection, maxSelectionCount: sticker ? 1 : 10,
                      selectionBehavior: .ordered, matching: sticker ? .images : .any(of: [.images, .videos]),
                      preferredItemEncoding: .compatible)
        .onChange(of: selection) { _, items in
            guard let first = items.first else { return }
            selection = []
            if sticker {
                send { [session, room] in
                    guard let picked = try await first.loadTransferable(type: PickedSticker.self) else {
                        throw ChatError.Attachment
                    }
                    defer { try? FileManager.default.removeItem(at: picked.url) }
                    _ = try session.enqueueSticker(id: room.id, path: picked.url.path)
                }
            } else {
                prepare {
                    try await UploadBatch.prepare(items) { item in
                        guard let picked = try await item.loadTransferable(type: PickedAttachment.self) else {
                            throw ChatError.Attachment
                        }
                        return picked.file
                    }
                }
            }
        }
        .sheet(item: $batch) { UploadView(batch: $0, session: session, room: room, reload: reload) }
        .sheet(isPresented: $showPoll) { PollForm(session: session, room: room.id) }
        .sheet(isPresented: $showLocation) {
            LocationComposer(title: room.title) { point in
                send { [session, room] in _ = try session.enqueueLocation(id: room.id, point: point) }
            }.presentationDetents([.medium])
        }
        .sheet(isPresented: $showGallery) {
            if let timeline { MediaGallery(session: session, room: room.id, timeline: timeline) }
        }
    }

    static func pastedFile(_ provider: NSItemProvider) async throws -> PreparedFile {
        let types = provider.registeredContentTypes
        guard let type = types.first(where: { $0.conforms(to: .image) || $0.conforms(to: .movie) })
                ?? types.first(where: { $0.conforms(to: .data) && !$0.conforms(to: .url) }) else {
            throw ChatError.Attachment
        }
        return try await withCheckedThrowingContinuation { continuation in
            provider.loadFileRepresentation(forTypeIdentifier: type.identifier) { url, _ in
                guard let url else { continuation.resume(throwing: ChatError.Attachment); return }
                continuation.resume(with: Result { try PreparedFile(path: url.path) })
            }
        }
    }

    private func prepare(_ load: @escaping () async throws -> UploadBatch) {
        guard !sending else { return }
        sending = true
        Task {
            defer { sending = false }
            do {
                batch = try await load()
                failure = nil
            } catch ChatError.AttachmentBatch { failure = String(localized: "Выберите до 10 файлов общим размером до 100 МиБ.") }
            catch ChatError.AttachmentSize { failure = String(localized: "Вложение превышает 25 МиБ.") }
            catch { failure = String(localized: "Не удалось открыть выбранный файл.") }
        }
    }

    private func send(_ work: @escaping @Sendable () async throws -> Void) {
        guard !sending else { return }
        sending = true
        Task {
            defer { sending = false }
            do {
                try await Task.detached(operation: work).value
                failure = nil
                await reload()
            } catch ChatError.Coordinates { failure = String(localized: "Проверьте широту и долготу.") }
            catch ChatError.AttachmentSize { failure = String(localized: "Вложение превышает 25 МиБ.") }
            catch { failure = String(localized: "Не удалось отправить вложение. Проверьте формат и подключение.") }
        }
    }
}

private final class LocationRequest: NSObject, ObservableObject, CLLocationManagerDelegate {
    private let manager = CLLocationManager()
    @Published var point = ""
    @Published var waiting = false
    @Published var failure: String?

    func locate() {
        waiting = true
        failure = nil
        manager.delegate = self
        if manager.authorizationStatus == .notDetermined { manager.requestWhenInUseAuthorization() }
        else { locationManagerDidChangeAuthorization(manager) }
    }

    func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        guard waiting else { return }
        switch manager.authorizationStatus {
        case .authorizedAlways, .authorizedWhenInUse: manager.requestLocation()
        case .notDetermined: break
        default:
            waiting = false
            failure = String(localized: "Геолокация отключена. Можно ввести координаты вручную.")
        }
    }

    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard waiting else { return }
        waiting = false
        guard let location = locations.last, location.horizontalAccuracy >= 0 else {
            failure = String(localized: "Не удалось получить координаты.")
            return
        }
        let value = location.coordinate
        point = "\(value.latitude), \(value.longitude)"
    }

    func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        waiting = false
        failure = String(localized: "Не удалось получить координаты.")
    }
}

private struct LocationComposer: View {
    @Environment(\.dismiss) private var dismiss
    @StateObject private var location = LocationRequest()
    let title: String
    let send: (String) -> Void

    var body: some View {
        NavigationStack {
            Form {
                Section("Широта, долгота") {
                    TextField("55.75, 37.61", text: $location.point).keyboardType(.numbersAndPunctuation)
                    Button("Определить мою геопозицию", action: location.locate)
                    if location.waiting { ProgressView() }
                }.disabled(location.waiting)
                if let failure = location.failure { Text(failure) }
                Button(String(localized: "Отправить в «\(title)»")) {
                    send(location.point)
                    dismiss()
                }.disabled(location.waiting || location.point.isEmpty)
            }
            .navigationTitle("Геопозиция")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Отмена") { dismiss() } }
        }
    }
}

struct VoiceButton: View {
    @EnvironmentObject private var calls: Calls
    @EnvironmentObject private var playback: VoicePlayback
    let session: Session
    let room: Chat
    let reload: () async -> Void
    @State private var showing = false

    var body: some View {
        Button("Записать голосовое", systemImage: "mic.circle.fill") {
            playback.stop()
            showing = true
        }
        .labelStyle(.iconOnly).font(.title).frame(width: 44, height: 44)
        .disabled(calls.info != nil || calls.starting)
        .sheet(isPresented: $showing) {
            VoiceRecorder(session: session, room: room, reload: reload)
                .onAppear { calls.recording = true }
                .onDisappear { calls.recording = false }
                .presentationDetents([.medium, .large])
        }
    }
}

struct VoiceClip {
    let data: Data
    let duration: UInt64

    init(taking url: URL) throws {
        defer { try? FileManager.default.removeItem(at: url) }
        data = try Data(contentsOf: url)
        let seconds = try AVAudioPlayer(data: data).duration
        guard seconds.isFinite, seconds > 0, seconds <= 301 else { throw ChatError.Microphone }
        duration = max(1, UInt64(seconds * 1000))
    }
}

@MainActor
final class VoiceRecording: NSObject, ObservableObject, AVAudioRecorderDelegate {
    static let settings: [String: Any] = [
        AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 24000,
        AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 64000
    ]
    @Published private(set) var elapsed = 0.0
    @Published private(set) var clip: VoiceClip?
    @Published private(set) var notice: String?
    private(set) var peaks = [Float]()
    private var recorder: AVAudioRecorder?
    private var cancelled = false

    func start() async {
        guard await AVAudioApplication.requestRecordPermission() else {
            notice = String(localized: "Разрешите доступ к микрофону в настройках.")
            return
        }
        guard !Task.isCancelled, !cancelled else { return }
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".m4a")
        do {
            let audio = AVAudioSession.sharedInstance()
            try audio.setCategory(.playAndRecord, options: .defaultToSpeaker)
            let mic = try AVAudioRecorder(url: url, settings: Self.settings)
            recorder = mic
            try audio.setActive(true)
            mic.delegate = self
            mic.isMeteringEnabled = true
            guard mic.record(forDuration: 300) else { throw ChatError.Microphone }
            while mic.isRecording {
                try await Task.sleep(for: .milliseconds(250))
                guard recorder === mic, mic.isRecording else { return }
                mic.updateMeters()
                elapsed = mic.currentTime
                if peaks.count < 1024 { peaks.append(min(1, pow(10, mic.peakPower(forChannel: 0) / 20))) }
            }
        } catch is CancellationError { cancel() }
        catch {
            cancel()
            try? FileManager.default.removeItem(at: url)
            notice = String(localized: "Не удалось начать запись.")
        }
    }

    func stop() { recorder?.stop() }

    func cancel() {
        cancelled = true
        guard let recorder else { return }
        recorder.delegate = nil
        recorder.stop()
        recorder.deleteRecording()
        self.recorder = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    nonisolated func audioRecorderDidFinishRecording(_ recorder: AVAudioRecorder, successfully flag: Bool) {
        let url = recorder.url
        Task { @MainActor in
            guard self.recorder?.url == url else { return }
            self.recorder = nil
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
            if flag { clip = try? VoiceClip(taking: url) }
            if clip == nil {
                try? FileManager.default.removeItem(at: url)
                notice = String(localized: "Не удалось прочитать запись.")
            }
        }
    }
}

private struct VoiceRecorder: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @EnvironmentObject private var playback: VoicePlayback
    @StateObject private var recording = VoiceRecording()
    @State private var owner = UUID()
    @State private var sending = false
    @State private var failure: String?
    let session: Session
    let room: Chat
    let reload: () async -> Void

    var body: some View {
        VStack(spacing: 18) {
            Text(verbatim: room.title).font(.headline).lineLimit(1)
            if let notice = recording.notice { Text(notice) }
            else if let clip = recording.clip {
                if playback.owner == owner, let player = playback.player {
                    VoiceControls(player: player)
                } else {
                    Button("Прослушать", systemImage: "play.fill") { play(clip) }
                }
                if let failure { Text(failure).foregroundStyle(.red) }
                if sending { ProgressView() }
                else {
                    Button("Отправить голосовое", systemImage: "arrow.up", action: { send(clip) })
                        .buttonStyle(.borderedProminent)
                }
            } else {
                Text(String(format: "%d:%02d / 5:00", Int(recording.elapsed) / 60, Int(recording.elapsed) % 60))
                    .monospacedDigit().font(.title)
                Button("Остановить и прослушать", systemImage: "stop.circle.fill") { recording.stop() }
                    .buttonStyle(.borderedProminent).disabled(recording.elapsed == 0)
            }
            Button("Отмена", role: .cancel) { dismiss() }
        }
        .padding()
        .disabled(sending)
        .interactiveDismissDisabled(sending)
        .task { await recording.start() }
        .onChange(of: recording.clip != nil) { if let clip = recording.clip { play(clip) } }
        .onChange(of: phase) { if phase == .background { close() } }
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.interruptionNotification)) { _ in close() }
        .onDisappear { cleanup() }
    }

    private func play(_ clip: VoiceClip) {
        playback.reserve(owner)
        do { try playback.play(clip.data, for: owner) }
        catch { failure = String(localized: "Не удалось прочитать запись.") }
    }

    private func cleanup() {
        if playback.owner == owner { playback.stop() }
        recording.cancel()
    }

    private func close() {
        cleanup()
        dismiss()
    }

    private func send(_ clip: VoiceClip) {
        guard !sending else { return }
        sending = true
        playback.stop()
        Task {
            defer { sending = false }
            do {
                _ = try await Task.detached { [session, room, peaks = recording.peaks] in
                    try session.enqueueVoice(id: room.id, data: clip.data, durationMs: clip.duration, waveform: peaks)
                }.value
                dismiss()
                await reload()
            } catch { failure = String(localized: "Не удалось отправить вложение. Проверьте формат и подключение.") }
        }
    }
}

@MainActor
final class VoicePlayback: ObservableObject {
    @Published private(set) var owner: UUID?
    private(set) var player: AVAudioPlayer?

    func reserve(_ id: UUID) {
        stop()
        owner = id
    }

    func play(_ data: Data, for id: UUID) throws {
        guard owner == id else { return }
        let audio = AVAudioSession.sharedInstance()
        let next = try AVAudioPlayer(data: data)
        guard next.duration.isFinite, next.duration > 0 else { throw ChatError.Attachment }
        next.enableRate = true
        try audio.setCategory(.playback, mode: .spokenAudio)
        try audio.setActive(true)
        player = next
        guard next.play() else { stop(); throw ChatError.Attachment }
        objectWillChange.send()
    }

    func stop() {
        if let player {
            player.stop()
            self.player = nil
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        }
        owner = nil
    }
}

private struct VoiceControls: View {
    let player: AVAudioPlayer
    @EnvironmentObject private var playback: VoicePlayback
    @State private var playing = true
    @State private var position = 0.0
    @State private var seeking = false
    @State private var rate: Float = 1

    var body: some View {
        HStack {
            Button {
                if playing { player.pause() }
                else if !player.play() { playback.stop(); return }
                playing.toggle()
            } label: {
                Image(systemName: playing ? "pause.fill" : "play.fill").frame(width: 32, height: 44)
            }.accessibilityLabel(playing ? Text("Пауза") : Text("Продолжить"))
            Slider(value: Binding(get: { position }, set: { position = $0; player.currentTime = $0 }),
                   in: 0...player.duration, onEditingChanged: { seeking = $0 }).accessibilityLabel("Перемотка")
            Text(String(format: "%d:%02d", Int(position) / 60, Int(position) % 60))
                .monospacedDigit().font(.caption)
            Button {
                rate = rate == 2 ? 1 : rate + 0.5
                player.rate = rate
            } label: { Text(verbatim: String(format: "%g×", rate)).frame(minWidth: 40, minHeight: 44) }
            Button("Остановить", systemImage: "xmark") { playback.stop() }.labelStyle(.iconOnly)
        }
        .task(id: playing) {
            guard playing else { return }
            while !Task.isCancelled && playback.player === player {
                if !player.isPlaying { playback.stop(); return }
                if !seeking { position = player.currentTime }
                try? await Task.sleep(for: .milliseconds(200))
            }
        }
    }
}

struct MediaPreview: View {
    @EnvironmentObject private var playback: VoicePlayback
    @Environment(\.scenePhase) private var phase
    @State private var voiceID = UUID()
    let session: Session
    let room: String
    let post: Post
    @State private var image: UIImage?
    @State private var preview: URL?
    @State private var request: Transfer?
    @State private var notice: String?

    var body: some View {
        VStack(alignment: .leading) {
            if let ms = post.durationMs {
                Text(String(format: "%@ · %llu:%02llu", post.media == .voice ? String(localized: "Голосовое") : String(localized: "Длительность"),
                            ms / 60000, ms / 1000 % 60)).font(.caption).monospacedDigit()
            }
            if post.media == .photo || post.media == .sticker {
                // Keep the same space while the user requests a thumbnail and after it arrives.
                ZStack {
                    if let image {
                        Image(uiImage: image).resizable().scaledToFit()
                    } else {
                        Button("Миниатюра", systemImage: "photo") { download(small: true) }
                            .disabled(request != nil)
                    }
                }
                .frame(maxWidth: 240).frame(height: 180)
                .background(.secondary.opacity(0.08), in: RoundedRectangle(cornerRadius: 10))
            }
            if playback.owner == voiceID, let player = playback.player {
                VoiceControls(player: player)
            } else if let request {
                Button("Отменить загрузку") {
                    request.cancel()
                    self.request = nil
                    if playback.owner == voiceID { playback.stop() }
                }
            } else {
                Button(post.media == .voice || post.media == .audio ? String(localized: "Прослушать") : String(localized: "Открыть")) {
                    download(small: false)
                }
            }
            if let notice { Text(notice).font(.caption).foregroundStyle(.secondary) }
        }
        .buttonStyle(.borderless)
        .onChange(of: phase) { _, state in
            if state == .background && playback.owner == voiceID { playback.stop() }
        }
        .quickLookPreview($preview)
        .onChange(of: preview) { old, new in
            if let old, old != new { try? FileManager.default.removeItem(at: old) }
        }
        .onDisappear {
            if playback.owner == voiceID { playback.stop() }
            request?.cancel()
            request = nil
            if let preview { try? FileManager.default.removeItem(at: preview) }
            preview = nil
            image = nil
        }
    }

    private func download(small: Bool) {
        let transfer = Transfer()
        request = transfer
        if post.media == .voice { playback.reserve(voiceID) }
        notice = nil
        Task {
            defer { if request === transfer { request = nil } }
            do {
                let data = try await Task.detached { [session, room, post] in
                    let data = try transfer.download(session: session, id: room, eventId: post.id, preview: small)
                    if post.media == .voice && data.starts(with: "OggS".utf8) { return try opusToWav(data: data) }
                    return data
                }.value
                guard request === transfer else { return }
                if small { image = UIImage(data: data); return }
                if post.media == .voice { try playback.play(data, for: voiceID); return }
                let ext = ((post.filename ?? "") as NSString).pathExtension.lowercased()
                let safe = ["png","jpg","jpeg","webp","gif","heic","mp4","mov","m4v","mp3","m4a","wav","aac","ogg","pdf"]
                let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
                    .appendingPathExtension(safe.contains(ext) ? ext : "dat")
                try data.write(to: url, options: [.atomic, .completeFileProtection])
                preview = url
            } catch ChatError.Cancelled {} catch {
                guard request === transfer else { return }
                if playback.owner == voiceID { playback.stop() }
                notice = String(localized: "Не удалось открыть вложение.")
            }
        }
    }
}

struct MediaGallery: View {
    let session: Session
    let room: String
    let timeline: Timeline
    @Environment(\.dismiss) private var dismiss
    @State private var items: [Post] = []
    @State private var loading = false
    @State private var status = ""

    var body: some View {
        NavigationStack {
            List {
                if loading { ProgressView() }
                if !status.isEmpty { Text(status) }
                if items.isEmpty && !loading { Text("В локальной истории нет вложений.") }
                ForEach(items, id: \.id) { post in
                    VStack(alignment: .leading) {
                        Text(verbatim: post.filename ?? post.body).lineLimit(2)
                        Text(verbatim: post.sender).font(.caption).foregroundStyle(.secondary)
                        MediaPreview(session: session, room: room, post: post)
                    }
                }
                if items.count == 50 {
                    Button("Показать более ранние") { Task { await load(before: items.last?.id) } }
                }
                if !items.isEmpty { Button("К последним") { Task { await load(before: nil) } } }
            }
            .disabled(loading)
            .navigationTitle("Медиа и файлы")
            .toolbar {
                Button("Очистить кэш") {
                    Task {
                        do {
                            try await Task.detached { [session] in try session.clearMediaCache() }.value
                            status = String(localized: "Кэш вложений очищен")
                            items = []
                            await load(before: nil)
                        } catch { status = String(localized: "Не удалось очистить кэш") }
                    }
                }
                Button("Готово") { dismiss() }
            }
        }.task { await load(before: nil) }
    }

    private func load(before: String?) async {
        guard !loading else { return }
        loading = true
        defer { loading = false }
        do {
            let page = try await Task.detached { [timeline] in try timeline.gallery(before: before) }.value
            if page.isEmpty && before != nil { status = String(localized: "Достигнуто начало истории") }
            else { items = page }
        } catch { status = String(localized: "Не удалось открыть галерею") }
    }
}
