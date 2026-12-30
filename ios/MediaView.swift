import AVFoundation
import CoreLocation
import ImageIO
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

struct AttachmentOptions: View {
    let canBrowseRoom: Bool
    let selected: ([PhotosPickerItem]) -> Void
    let photos: (Bool) -> Void
    let file: () -> Void
    let poll: () -> Void
    let location: () -> Void
    let gallery: () -> Void
    let paste: ([NSItemProvider]) -> Void
    @Binding var next: (() -> Void)?
    @Environment(\.dismiss) private var dismiss
    @State private var picked: [PhotosPickerItem] = []

    private func choose(_ action: @escaping () -> Void) {
        next = action
        dismiss()
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                PhotosPicker(selection: $picked, maxSelectionCount: 10, selectionBehavior: .continuousAndOrdered,
                             matching: .any(of: [.images, .videos]), preferredItemEncoding: .compatible) {
                    Label("Фото или видео", systemImage: "photo")
                }
                .photosPickerStyle(.inline)
                .photosPickerAccessoryVisibility(.hidden)
                .photosPickerDisabledCapabilities([.search, .collectionNavigation, .selectionActions])
                .frame(height: 264)
                .clipShape(RoundedRectangle(cornerRadius: 14))
                if picked.isEmpty {
                    InsetCard {
                        option("Фото или видео", "photo.on.rectangle") { photos(false) }
                        option("Файл", "doc", file)
                        option("Опрос", "chart.bar", poll)
                        option("Геопозиция", "mappin", location)
                    }
                    InsetCard {
                        option("Стикер из фото", "face.smiling") { photos(true) }
                        if canBrowseRoom { option("Медиа и файлы", "photo.stack", gallery) }
                    }
                    PasteButton(supportedContentTypes: [.data]) { providers in choose { paste(providers) } }
                } else {
                    Button {
                        choose { [picked] in selected(picked) }
                    } label: {
                        HStack {
                            Text("Продолжить")
                            Text(verbatim: "· \(picked.count)")
                        }
                    }.buttonStyle(PrimaryActionStyle())
                }
            }.padding(.horizontal, 15).padding(.top, 26)
        }.background(ChatStyle.surface)
    }

    private func option(_ title: LocalizedStringKey, _ icon: String, _ action: @escaping () -> Void) -> some View {
        Button { choose(action) } label: {
            HStack(spacing: 14) {
                Image(systemName: icon).frame(width: 22).foregroundStyle(.secondary)
                Text(title).font(.callout)
            }.padding(.horizontal, 14).frame(maxWidth: .infinity, minHeight: 49, alignment: .leading)
                .contentShape(Rectangle())
        }.buttonStyle(.plain).overlay(alignment: .bottom) { Divider().padding(.leading, 14) }
    }
}

struct MediaMenu: View {
    let session: Session
    let room: Chat
    let timeline: Timeline?
    @State private var attachments = false
    @State private var next: (() -> Void)?
    @State private var importing = false
    @State private var batch: UploadBatch?
    @Binding var covered: Bool
    @Binding var sending: Bool
    @Binding var failure: String?
    let reload: () async -> Void
    @State private var showPoll = false
    @State private var showGallery = false
    @State private var showLocation = false
    @State private var showPhotos = false
    @State private var sticker = false
    @State private var selection = [PhotosPickerItem]()

    private var presenting: Bool {
        attachments || next != nil || importing || showPhotos || batch != nil || showPoll || showLocation || showGallery
    }

    var body: some View {
        Button { covered = true; attachments = true } label: {
            Label("Вложения", systemImage: "paperclip").labelStyle(.iconOnly).font(.title3).frame(width: 44, height: 44)
        }
        .onChange(of: presenting) { _, visible in covered = visible }
        .sheet(isPresented: $attachments, onDismiss: {
            let action = next
            next = nil
            action?()
        }) {
            AttachmentOptions(canBrowseRoom: timeline != nil, selected: { sticker = false; selection = $0 },
                              photos: { sticker = $0; showPhotos = true }, file: { importing = true },
                              poll: { showPoll = true }, location: { showLocation = true },
                              gallery: { showGallery = true }, paste: { providers in
                                  prepare { try await UploadBatch.prepare(providers, load: Self.pastedFile) }
                              }, next: $next)
                .presentationDetents([.fraction(0.62), .large]).presentationDragIndicator(.visible)
        }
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
            } catch ChatError.AttachmentBatch { failure = String(localized: "Выберите до 10 файлов.") }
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
                    Button("Определить мою геопозицию", systemImage: "location.fill", action: location.locate)
                    if location.waiting { ProgressView() }
                }.disabled(location.waiting)
                if let failure = location.failure { Text(failure) }
                Button(String(localized: "Отправить в «\(title)»")) {
                    send(location.point)
                    dismiss()
                }.primaryRow().disabled(location.waiting || location.point.isEmpty)
            }
            .navigationTitle("Геопозиция").groupedScreen()
            .toolbar { Button("Отмена") { dismiss() } }
        }
    }
}

struct VoiceButton: View {
    @EnvironmentObject private var calls: Calls
    @EnvironmentObject private var playback: VoicePlayback
    let session: Session
    let room: Chat
    @Binding var showing: Bool
    let reload: () async -> Void

    var body: some View {
        Button {
            playback.stop()
            showing = true
        } label: {
            Label("Записать голосовое", systemImage: "mic").labelStyle(.iconOnly).font(.title3)
                .foregroundStyle(.white).frame(width: 44, height: 44).background(.tint, in: Circle())
        }
        .disabled(calls.info != nil || calls.starting)
        .sheet(isPresented: $showing) {
            VoiceRecorder(session: session, room: room, reload: reload)
                .onAppear { calls.recording = true }
                .onDisappear { calls.recording = false }
                .presentationDetents([.height(245), .medium, .large]).presentationDragIndicator(.visible)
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
        ScrollView {
            VStack(spacing: 10) {
                Text(verbatim: room.title).font(.headline).lineLimit(1)
                if recording.notice == nil {
                    HStack(spacing: 3) {
                        ForEach(0..<36, id: \.self) { index in
                            let i = recording.peaks.count - 36 + index
                            let amplitude = i < 0 ? 0 : CGFloat(recording.peaks[i])
                            Capsule().fill(Color.accentColor).frame(maxWidth: 6).frame(height: 3 + amplitude * 27)
                        }
                    }.frame(height: 30).accessibilityHidden(true)
                }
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
                Button("Отмена", role: .cancel) { dismiss() }.frame(minHeight: 44)
            }.padding(.top, 18)
        }
        .scrollBounceBehavior(.basedOnSize)
        .padding(.horizontal)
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

extension EnvironmentValues {
    @Entry var mediaTransfer: Transfer?
}

struct MediaPreview: View {
    @EnvironmentObject private var calls: Calls
    @Environment(\.mediaTransfer) private var mediaTransfer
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

    var tile = false
    var openTile: (() -> Void)?

    var body: some View {
        let visual = post.media == .photo || post.media == .sticker || post.media == .video
        VStack(alignment: .leading, spacing: 6) {
            if visual {
                Button {
                    if let openTile { openTile() }
                    else if let request { request.cancel(); self.request = nil }
                    else { download(small: false) }
                } label: {
                    RoundedRectangle(cornerRadius: 12).fill(.secondary.opacity(0.10))
                        .aspectRatio(tile ? 1 : 1.5, contentMode: .fit)
                        .frame(maxWidth: tile ? .infinity : 237)
                        .overlay {
                            if let image {
                                if tile { Image(uiImage: image).resizable().scaledToFill() }
                                else { Image(uiImage: image).resizable().scaledToFit() }
                            } else if request != nil { ProgressView() }
                            else { Image(systemName: "arrow.down.circle").font(.title) }
                        }
                        .overlay(alignment: .bottomTrailing) {
                            if post.media == .video {
                                Image(systemName: "play.fill").padding(8).background(.ultraThinMaterial, in: Circle()).padding(6)
                            }
                        }
                        .clipShape(RoundedRectangle(cornerRadius: tile ? 0 : 12))
                }
                .accessibilityLabel(openTile != nil || request == nil ? String(localized: "Открыть") : String(localized: "Отменить загрузку"))
                .accessibilityValue(Text(verbatim: post.filename ?? post.body))
                .task(id: post.id) {
                    do { try await Task.sleep(for: .milliseconds(130)) } catch { return }
                    if request == nil && image == nil { download(small: true) }
                }
            }
            if let ms = post.durationMs, !tile {
                Text(String(format: "%@ · %llu:%02llu", post.media == .voice ? String(localized: "Голосовое") : String(localized: "Длительность"),
                            ms / 60000, ms / 1000 % 60)).font(.caption).monospacedDigit()
            }
            if playback.owner == voiceID, let player = playback.player {
                VoiceControls(player: player)
            } else if let request, openTile == nil, !tile {
                Button("Отменить загрузку") {
                    request.cancel()
                    self.request = nil
                    if playback.owner == voiceID { playback.stop() }
                }
            } else if !visual {
                Button(post.media == .voice || post.media == .audio ? String(localized: "Прослушать") : String(localized: "Открыть")) {
                    download(small: false)
                }.disabled((post.media == .voice || post.media == .audio) && calls.busy)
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
        let transfer = mediaTransfer ?? Transfer()
        request = transfer
        if post.media == .voice { playback.reserve(voiceID) }
        notice = nil
        Task {
            defer { if request === transfer { request = nil } }
            do {
                let data = try await Task.detached { [session, room, post] in
                    if small { return try transfer.previewTile(session: session, id: room, eventId: post.id) }
                    let data = try transfer.download(session: session, id: room, eventId: post.id, preview: false)
                    if post.media == .voice && data.starts(with: "OggS".utf8) { return try opusToWav(data: data) }
                    return data
                }.value
                guard request === transfer else { return }
                if small { image = UIImage(data: data); return }
                if (post.media == .voice || post.media == .audio) && calls.busy { return }
                if post.media == .voice { try playback.play(data, for: voiceID); return }
                let ext = ((post.filename ?? "") as NSString).pathExtension.lowercased()
                let safe = ["png","jpg","jpeg","webp","gif","heic","mp4","mov","m4v","mp3","m4a","wav","aac","ogg","pdf"]
                let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
                    .appendingPathExtension(safe.contains(ext) ? ext : "dat")
                try data.write(to: url, options: [.atomic, .completeFileProtection])
                preview = url
            } catch ChatError.Cancelled {} catch {
                guard request === transfer else { return }
                if small { return }
                if playback.owner == voiceID { playback.stop() }
                notice = (error as? ChatError).map { errorMessage(error: $0) }
                    ?? String(localized: "Не удалось открыть вложение.")
            }
        }
    }
}

func galleryDay(_ timestamp: UInt64, calendar: Calendar = .current) -> Date {
    calendar.startOfDay(for: Date(timeIntervalSince1970: Double(timestamp) / 1000))
}

struct MediaGallery: View {
    let session: Session
    let room: String
    let timeline: Timeline
    @State private var items: [Post] = []
    @State private var loading = false
    @State private var status = ""
    @State private var viewer: String?
    @State private var query = ""
    @State private var filter = GalleryFilter.visual
    @State private var more = false

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                ProfileBar(title: "Медиа и файлы") {
                    NavigationLink { StorageSettings(session: session) } label: {
                        Label("Данные и хранилище", systemImage: "internaldrive")
                            .labelStyle(.iconOnly).frame(width: 44, height: 44).background(ChatStyle.paper, in: Circle())
                    }
                }
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 16) {
                        FilterTab(selected: $filter, value: .visual, title: Text("Медиа"))
                        FilterTab(selected: $filter, value: .documents, title: Text("Файлы"))
                        FilterTab(selected: $filter, value: .audio, title: Text("Аудио"))
                        FilterTab(selected: $filter, value: .links, title: Text("Ссылки"))
                    }.padding(.horizontal, 16)
                }.disabled(loading)
                Divider()
                if filter != .visual {
                    DirectorySearch(query: $query, placeholder: "Поиск").padding(.horizontal).padding(.top, 12)
                }
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        let matches = items.filter { post in
                            filter == .visual || query.isEmpty || (post.filename ?? post.body).localizedCaseInsensitiveContains(query)
                                || post.sender.localizedCaseInsensitiveContains(query)
                        }
                        let days = Dictionary(grouping: matches) { galleryDay($0.timestamp) }
                        ForEach(days.keys.sorted(by: >), id: \.self) { day in
                            DayLabel(date: day).font(.footnote.weight(.semibold)).foregroundStyle(.secondary)
                                .padding(.horizontal, 28).padding(.top, 22).padding(.bottom, 8)
                            let columns = Array(repeating: GridItem(.flexible(), spacing: 2, alignment: .top),
                                                count: filter == .visual ? 2 : 1)
                            LazyVGrid(columns: columns, spacing: 2) {
                                ForEach(days[day] ?? [], id: \.id) { post in
                                    if filter == .visual {
                                        MediaPreview(session: session, room: room, post: post, tile: true, openTile: { viewer = post.id })
                                    } else {
                                        entry(post).padding(.horizontal, 14).background(ChatStyle.paper)
                                    }
                                }
                            }
                            .clipShape(RoundedRectangle(cornerRadius: filter == .visual ? 0 : 19))
                            .padding(.horizontal, filter == .visual ? 0 : 16)
                        }
                        if loading { ProgressView().frame(maxWidth: .infinity) }
                        else if !status.isEmpty {
                            Text(status)
                            Button("Повторить") { Task { await load(before: items.last?.id) } }
                        } else {
                            if matches.isEmpty { ContentUnavailableView("Ничего не найдено", systemImage: "photo.on.rectangle") }
                            if more {
                                Button("Показать более ранние") { Task { await load(before: items.last?.id) } }
                                    .frame(maxWidth: .infinity, minHeight: 44)
                            }
                        }
                    }
                }.id(filter).scrollDismissesKeyboard(.interactively)
            }
            .background(ChatStyle.surface).toolbar(.hidden, for: .navigationBar)
        }
        .fullScreenCover(isPresented: Binding(get: { viewer != nil }, set: { if !$0 { viewer = nil } })) {
            if let viewer {
                let ordered = items.sorted { $0.timestamp > $1.timestamp }
                GalleryViewer(session: session, room: room, timeline: timeline, posts: ordered, selected: viewer)
            }
        }
        .task(id: filter) {
            query = ""
            items = []
            await load(before: nil)
        }
    }

    private func entry(_ post: Post) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: filter == .links ? "link" : filter == .audio ? "waveform" : "doc.fill")
                .font(.title2).foregroundStyle(.blue).frame(width: 44, height: 44)
                .background(.blue.opacity(0.10), in: RoundedRectangle(cornerRadius: 12))
            VStack(alignment: .leading, spacing: 4) {
                if filter == .links { RichText(post: post) }
                else {
                    Text(verbatim: post.filename ?? post.body).font(.headline).lineLimit(2).truncationMode(.middle)
                    MediaPreview(session: session, room: room, post: post)
                }
                Text(verbatim: post.sender).font(.caption).foregroundStyle(.secondary)
                Divider()
            }
        }.padding(.vertical, 5)
    }

    private func load(before: String?) async {
        guard !loading else { return }
        loading = true
        status = ""
        defer { loading = false }
        do {
            let page = try await Task.detached { [timeline, filter] in
                try timeline.galleryPage(before: before, filter: filter)
            }.value
            guard !Task.isCancelled else { return }
            more = page.count == 50 && page.last?.id != before
            if before == nil { items = page }
            else { items.append(contentsOf: page) }
        } catch { status = String(localized: "Не удалось открыть галерею") }
    }
}

private struct GalleryViewer: View {
    let session: Session
    let room: String
    let timeline: Timeline
    let posts: [Post]
    @State var selected: String
    @Environment(\.dismiss) private var dismiss
    @State private var context: ArchiveHit?
    @State private var missing = false

    var body: some View {
        VStack(spacing: 12) {
            if let current = posts.first(where: { $0.id == selected }) {
                HStack {
                    VStack(alignment: .leading) {
                        Text(verbatim: current.sender).font(.headline).lineLimit(1)
                        Text(Date(timeIntervalSince1970: Double(current.timestamp) / 1000), format: .dateTime.day().month().year().hour().minute())
                            .font(.footnote).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button("Закрыть", systemImage: "xmark.circle.fill") { dismiss() }
                        .labelStyle(.iconOnly).font(.title).frame(width: 44, height: 44)
                }.padding(.horizontal)
            }
            TabView(selection: $selected) {
                ForEach(posts, id: \.id) { post in
                    Group {
                        if post.id == selected {
                            if post.media == .video {
                                MediaPreview(session: session, room: room, post: post)
                            } else { GalleryPhoto(session: session, room: room, post: post) }
                        } else { Color.clear }
                    }.tag(post.id)
                }
            }.tabViewStyle(.page(indexDisplayMode: .never))
            if missing { Text("Исходное сообщение недоступно").font(.caption) }
            Button("К исходному сообщению", systemImage: "bubble.left") {
                let id = selected
                Task {
                    let result = try? await Task.detached { [timeline] in try timeline.archiveEvent(event: id) }.value
                    guard selected == id else { return }
                    context = result
                    missing = result == nil
                }
            }.frame(minHeight: 44)
        }
        .onChange(of: selected) { missing = false }
        .background(.black).preferredColorScheme(.dark).tint(.white)
        .sheet(item: $context) { ArchiveView(hit: $0, timeline: timeline, session: session, room: room) }
    }
}

private struct GalleryPhoto: View {
    let session: Session
    let room: String
    let post: Post
    @State private var image: UIImage?
    @State private var failed = false
    @State private var retry = 0

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFit().accessibilityLabel(Text(verbatim: post.filename ?? post.body))
            } else if failed {
                Button("Повторить", systemImage: "arrow.clockwise") { retry += 1 }
            } else { ProgressView() }
        }
        .task(id: retry) {
            failed = false
            let request = Transfer()
            let decoded = await withTaskCancellationHandler {
                await Task.detached { [session, room, post] () -> UIImage? in
                    guard let data = try? request.download(session: session, id: room, eventId: post.id, preview: false),
                          let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
                    let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                                                     kCGImageSourceCreateThumbnailWithTransform: true,
                                                     kCGImageSourceThumbnailMaxPixelSize: 2048]
                    guard let cg = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
                    return UIImage(cgImage: cg)
                }.value
            } onCancel: { request.cancel() }
            guard !Task.isCancelled else { return }
            image = decoded
            failed = image == nil
        }
    }
}
