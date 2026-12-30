import Foundation
import AVFoundation
import LiveKit

public enum MediaTrack: Hashable, Sendable { case microphone, camera }

public enum MediaEvent: Equatable, Sendable {
    case connecting(UInt64), connected(UInt64), failed(UInt64), ended(UInt64)
    case installed(UInt64, String, UInt8), activated(UInt64, UInt8)
    case changed(UInt64, MediaTrack, Bool)
    case reconnecting(UInt64, Bool)
    case endRequested(UInt64), trackFailed(UInt64, MediaTrack)
}

public enum MediaError: Error {
    case invalidAttempt, unavailable, invalidKey, connectionFailed, trackFailed, permissionDenied
}

@MainActor
protocol MediaRoom: AnyObject {
    func connect(url: String, token: String, closed: @escaping () -> Void) async throws -> (String, String)
    func install(_ key: Data, participant: String, index: UInt8)
    func remove(_ participant: String)
    func activate(_ index: UInt8)
    func set(_ track: MediaTrack, enabled: Bool) async throws
    func switchCamera(_ deviceID: String) async throws
    func discardCamera() async throws
    func disconnect() async
}

@MainActor
public final class MediaSession {
    private let makeRoom: () -> MediaRoom
    private let requestAccess: (MediaTrack) async -> Bool
    private let events: (MediaEvent) -> Void
    package private(set) var window: CallWindow?
    private var last: UInt64?
    private var room: MediaRoom?
    private var local: String?
    private var installed = Set<UInt8>()
    private var active = false
    private var closing = false
    private var changing = Set<MediaTrack>()

    public convenience init(events: @escaping (MediaEvent) -> Void) {
        self.init(makeRoom: { LiveRoom() }, requestAccess: { track in
            #if DEBUG && CallLab
            if WindowLab.enabled { return AudioManager.shared.isManualRenderingMode }
            #endif
            return await AVCaptureDevice.requestAccess(for: track == .camera ? .video : .audio)
        }, events: events)
    }

    init(makeRoom: @escaping () -> MediaRoom,
         requestAccess: @escaping (MediaTrack) async -> Bool = { _ in true }, events: @escaping (MediaEvent) -> Void) {
        self.requestAccess = requestAccess
        self.makeRoom = makeRoom
        self.events = events
    }

    deinit {
        if let room, let last {
            Task { @MainActor [window] in
                window?.receive(.ended(last))
                await room.disconnect()
            }
        }
    }

    private func emit(_ event: MediaEvent) {
        window?.receive(event)
        events(event)
    }

    func stopShare(_ id: UInt64) {
        guard last == id, window?.shareState == .active else { return }
        (room as? LiveRoom)?.share?.stop()
    }

    #if os(iOS)
    func present(_ panel: CallWindow) {
        window = panel
        panel.media = self
        (room as? LiveRoom)?.panel = panel
    }

    func toggleShare(_ id: UInt64) {
        guard id == last, active, let live = room as? LiveRoom else { return }
        live.toggleShare()
    }
    #else
    // Present before activating the first key. Subsequent requests only restore this window.
    package func present(_ id: UInt64, title: String, labels: CallWindow.Labels) {
        guard id == last, room != nil else { return }
        if let window { return window.show(id) }
        guard !active else { return }
        let panel = CallWindow(attempt: id, title: title, labels: labels, selectCamera: { [weak self] device in
            Task { await self?.switchCamera(id, device.uniqueID) }
        }) { [weak self] id, action in
            guard let self, self.last == id, self.room != nil else { return }
            switch action {
            case .end:
                guard let previous = self.invalidate(id) else { return }
                self.events(.endRequested(id))
                Task { await self.close(previous, id: id, failed: false) }
            case .share:
                guard self.active, let live = self.room as? LiveRoom else { return }
                live.toggleShare()
            case .set(let track, let enabled):
                Task {
                    do { try await self.set(id, track: track, enabled: enabled) }
                    catch {
                        guard self.last == id, self.room != nil else { return }
                        if enabled { self.emit(.trackFailed(id, track)) }
                        else { await self.finish(id, failed: true) }
                    }
                }
            }
        }
        window = panel
        if let live = room as? LiveRoom {
            live.panel = panel
            panel.devices.start()
        }
        if local != nil { panel.receive(.connected(id)) }
        panel.show(id)
    }
    #endif

    /// Use a strictly increasing attempt number and a short-lived SFU credential.
    public func connect(_ id: UInt64, url: String, token: String, roomName: String, participant: String) async throws {
        guard room == nil, !closing, !roomName.isEmpty, !participant.isEmpty, last.map({ id > $0 }) ?? true else {
            throw MediaError.invalidAttempt
        }
        last = id
        let next = makeRoom()
        room = next
        if let live = next as? LiveRoom {
            live.republishCamera = { [weak self, weak live] in
                guard let self, let live, self.room === live, self.last == id, !self.changing.contains(.camera) else { return }
                let restart = self.window?.videoOn == true
                do { try await self.set(id, track: .camera, enabled: false) }
                catch { self.stopNow(id, failed: true); return }
                guard restart, self.room === live else { return }
                do { try await self.set(id, track: .camera, enabled: true) }
                catch { if self.room === live { self.emit(.trackFailed(id, .camera)) } }
            }
            live.connectionChanged = { [weak self, weak live] recovering in
                guard let self, let live, self.room === live, self.last == id else { return }
                if !recovering && !live.matches(roomName, participant) {
                    self.stopNow(id, failed: true)
                } else {
                    self.emit(.reconnecting(id, recovering))
                }
            }
        }
        emit(.connecting(id))
        do {
            let (name, identity) = try await next.connect(url: url, token: token) { [weak self] in
                Task { @MainActor in await self?.finish(id, failed: true) }
            }
            try Task.checkCancellation()
            guard room === next, name == roomName, identity == participant else {
                throw MediaError.unavailable
            }
            local = identity
            emit(.connected(id))
        } catch {
            await finish(id, failed: true)
            throw MediaError.connectionFailed
        }
    }

    private func connected(_ id: UInt64) throws -> MediaRoom {
        guard id == last, let room, local != nil else { throw MediaError.unavailable }
        return room
    }

    public func install(_ id: UInt64, key: Data, participant: String, index: UInt8) throws {
        let room = try connected(id)
        guard key.count == 16 || key.count == 32, !participant.isEmpty else { throw MediaError.invalidKey }
        room.install(key, participant: participant, index: index)
        if participant == local { installed.insert(index) }
        emit(.installed(id, participant, index))
    }

    func remove(_ id: UInt64, participant: String) throws {
        try connected(id).remove(participant)
    }

    public func activate(_ id: UInt64, index: UInt8) throws {
        let room = try connected(id)
        guard installed.contains(index) else { throw MediaError.invalidKey }
        room.activate(index)
        active = true
        emit(.activated(id, index))
    }

    public func set(_ id: UInt64, track: MediaTrack, enabled: Bool) async throws {
        let current = try connected(id)
        guard !enabled || active, changing.insert(track).inserted else { throw MediaError.unavailable }
        window?.busy(track, true)
        defer {
            if last == id {
                changing.remove(track)
                window?.busy(track, false)
            }
        }
        if enabled {
            #if os(iOS)
            if track == .camera, window?.cameraAllowed == false { return }
            #endif
            guard await requestAccess(track) else { throw MediaError.permissionDenied }
            guard room === current, last == id, !Task.isCancelled else { throw MediaError.unavailable }
            #if os(iOS)
            if track == .camera, window?.cameraAllowed == false { return }
            #endif
        }
        do { try await current.set(track, enabled: enabled) }
        catch { throw MediaError.trackFailed }
        guard room === current, last == id else { throw MediaError.unavailable }
        emit(.changed(id, track, enabled))
    }

    func switchCamera(_ id: UInt64, _ deviceID: String) async {
        guard last == id, active, let live = room, changing.insert(.camera).inserted else { return }
        window?.busy(.camera, true)
        defer {
            if last == id {
                changing.remove(.camera)
                window?.busy(.camera, false)
            }
        }
        do { try await live.switchCamera(deviceID) }
        catch {
            guard room === live else { return }
            do { try await live.discardCamera() }
            catch { await finish(id, failed: true); return }
            guard room === live else { return }
            emit(.changed(id, .camera, false))
            emit(.trackFailed(id, .camera))
        }
    }

    func stopNow(_ id: UInt64, failed: Bool = false) {
        guard let previous = invalidate(id) else { return }
        Task { await close(previous, id: id, failed: failed) }
    }

    public func disconnect(_ id: UInt64) async {
        await finish(id, failed: false)
    }

    private func finish(_ id: UInt64, failed: Bool) async {
        guard let previous = invalidate(id) else { return }
        await close(previous, id: id, failed: failed)
    }

    private func invalidate(_ id: UInt64) -> MediaRoom? {
        guard id == last, let previous = room else { return nil }
        closing = true
        (previous as? LiveRoom)?.share?.stop()
        room = nil
        local = nil
        installed.removeAll()
        active = false
        changing.removeAll()
        window?.receive(.ended(id))
        window = nil
        return previous
    }

    private func close(_ previous: MediaRoom, id: UInt64, failed: Bool) async {
        await previous.disconnect()
        closing = false
        emit(failed ? .failed(id) : .ended(id))
    }
}

private func makeProvider() -> BaseKeyProvider {
    BaseKeyProvider(options: KeyProviderOptions(
        sharedKey: false, ratchetWindowSize: 10, keyRingSize: 256,
        discardFrameWhenCryptorNotReady: true, keyDerivationAlgorithm: .hkdf, keySize: .bits128
    ))
}

@MainActor
private final class LiveRoom: NSObject, MediaRoom, RoomDelegate {
    #if DEBUG && CallLab
    private let lab = WindowLab.create()
    #endif
    private let provider = makeProvider()
    private lazy var room = LiveKit.Room(delegate: self, roomOptions: LiveKit.RoomOptions(
        encryptionOptions: EncryptionOptions(keyProvider: provider)
    ))
    var panel: CallWindow?
    private var peers = [String: Set<UInt8>]()
    private(set) var share: WindowShare?

    func toggleShare() {
        if let share { return share.stop() }
        guard let panel, !peers.isEmpty else { return }
        let next = WindowShare(panel: panel, participant: room.localParticipant) { [weak self] fatal in
            #if DEBUG && CallLab
            self?.lab?.shareEnded()
            #endif
            self?.share = nil
            if fatal { self?.closed?() }
        }
        share = next
        #if DEBUG && CallLab
        if let lab { return lab.choose(next) }
        #endif
        next.choose()
    }
    var connectionChanged: ((Bool) -> Void)?

    private var localCamera: LocalVideoTrack? {
        room.localParticipant.videoTracks.first { $0.source == .camera && !$0.isMuted }?.track as? LocalVideoTrack
    }

    private func refreshVideo() {
        guard let panel else { return }
        let participants = room.remoteParticipants.values.filter {
            guard let id = $0.identity?.stringValue else { return false }
            return peers[id] != nil
        }.sorted { ($0.identity?.stringValue ?? "") < ($1.identity?.stringValue ?? "") }
        var cameras = [String: RemoteVideoTrack]()
        var shared: RemoteVideoTrack?
        var presenter: String?
        for participant in participants {
            guard let id = participant.identity?.stringValue else { continue }
            cameras[id] = participant.videoTracks.first { $0.source == .camera && !$0.isMuted }?.track as? RemoteVideoTrack
            if shared == nil, let track = participant.videoTracks.first(where: {
                $0.source == .screenShareVideo && !$0.isMuted
            })?.track as? RemoteVideoTrack {
                shared = track
                presenter = id
            }
        }
        panel.video(cameras: cameras, local: localCamera, shared: shared, presenter: presenter)
        #if DEBUG && CallLab
        if let lab {
            let microphone = participants.first?.audioTracks.first { $0.source == .microphone }?.track as? RemoteAudioTrack
            lab.receive(microphone, cameras.keys.sorted().first.flatMap { cameras[$0] }, shared)
            lab.memberCount = peers.count
            lab.measure(participants)
        }
        #endif
    }

    nonisolated func room(_ room: Room, didUpdateSpeakingParticipants speakers: [Participant]) {
        Task { @MainActor [weak self] in
            guard let self, self.room === room else { return }
            let speaker = room.activeSpeakers.compactMap { $0.identity?.stringValue }.first {
                $0 == room.localParticipant.identity?.stringValue || self.peers[$0] != nil
            }
            self.panel?.stage.speaking(speaker.map { $0 == room.localParticipant.identity?.stringValue ? "" : $0 })
        }
    }

    private weak var publishedCamera: LocalVideoTrack?
    var republishCamera: (() async -> Void)?

    nonisolated func room(_ room: Room, participant: LocalParticipant, didPublishTrack publication: LocalTrackPublication) {
        Task { @MainActor [weak self] in
            guard let self, let track = self.localCamera, track === publication.track else { return }
            // A full reconnect reuses a stopped camera source. Publish a fresh one.
            if self.publishedCamera === track {
                await self.republishCamera?()
            } else {
                self.publishedCamera = track
                self.refreshVideo()
            }
        }
    }

    nonisolated func room(_ room: Room, participant: LocalParticipant, didUnpublishTrack publication: LocalTrackPublication) {
        Task { @MainActor [weak self] in self?.share?.unpublished(publication) }
    }

    nonisolated func room(_ room: Room, participant: RemoteParticipant, didSubscribeTrack publication: RemoteTrackPublication) {
        Task { @MainActor [weak self] in self?.refreshVideo() }
    }

    nonisolated func room(_ room: Room, participant: RemoteParticipant, didUnsubscribeTrack publication: RemoteTrackPublication) {
        Task { @MainActor [weak self] in self?.refreshVideo() }
    }

    nonisolated func room(_ room: Room, participant: Participant, trackPublication: TrackPublication, didUpdateIsMuted isMuted: Bool) {
        Task { @MainActor [weak self] in self?.refreshVideo() }
    }

    nonisolated func room(_ room: Room, participantDidDisconnect participant: RemoteParticipant) {
        Task { @MainActor [weak self] in self?.refreshVideo() }
    }

    func switchCamera(_ deviceID: String) async throws {
        guard let capturer = localCamera?.capturer as? CameraCapturer,
              capturer.device?.uniqueID != deviceID else { return }
        try await perform(.camera) {
            let list = try await CameraCapturer.captureDevices()
            guard let device = list.first(where: { $0.uniqueID == deviceID && $0.isConnected }) else { return }
            try Task.checkCancellation()
            _ = try await capturer.set(options: CameraCaptureOptions(device: device))
            guard capturer.device?.uniqueID == device.uniqueID else { throw MediaError.trackFailed }
        }
    }

    private var cameraOptions: CameraCaptureOptions?

    // A failed restart leaves the unavailable device in the capturer's options.
    func discardCamera() async throws {
        cameraOptions = nil
        #if DEBUG && CallLab
        lab?.camera.cancel()
        #endif
        let local = room.localParticipant
        if let camera = local.localVideoTracks.first(where: { $0.source == .camera }) {
            try await perform(.camera) {
                try await camera.mute()
                try await local.unpublish(publication: camera)
            }
        }
        refreshVideo()
    }

    func matches(_ name: String, _ participant: String) -> Bool {
        room.name == name && room.localParticipant.identity?.stringValue == participant
    }

    nonisolated func roomIsReconnecting(_ room: Room) {
        Task { @MainActor [weak self] in
            self?.share?.stop()
            self?.connectionChanged?(true)
            #if DEBUG && CallLab
            if let lab = self?.lab {
                lab.recovering = true
                if lab.hangup && room.connectionState == .reconnecting {
                    WindowLab.endedWhileRecovering = true
                    self?.panel?.window.performClose(nil)
                }
            }
            #endif
        }
    }

    nonisolated func roomDidReconnect(_ room: Room) {
        Task { @MainActor [weak self] in
            self?.connectionChanged?(false)
            self?.refreshVideo()
            #if DEBUG && CallLab
            if let lab = self?.lab { lab.restored = lab.recovering }
            #endif
        }
    }

    private var closed: (() -> Void)?
    private var operations = [MediaTrack?: Task<Void, Error>]()

    func connect(url: String, token: String, closed: @escaping () -> Void) async throws -> (String, String) {
        self.closed = closed
        #if DEBUG && CallLab
        lab?.reconnect = { [weak self] in
            Task { try? await self?.room.debug_simulate(scenario: .fullReconnect) }
        }
        #endif
        try await perform { [room] in try await room.connect(url: url, token: token) }
        return (room.name ?? "", room.localParticipant.identity?.stringValue ?? "")
    }

    // Drain pending publication or connection before releasing the room.
    private func perform(_ track: MediaTrack? = nil, _ work: @escaping @MainActor () async throws -> Void) async throws {
        let task = Task {
            try Task.checkCancellation()
            try await work()
        }
        operations[track] = task
        defer { operations[track] = nil }
        try await withTaskCancellationHandler(operation: { try await task.value },
                                              onCancel: { task.cancel() })
    }

    nonisolated func room(_ room: Room, didDisconnectWithError error: LiveKitError?) {
        Task { @MainActor [weak self] in self?.closed?() }
    }

    func install(_ key: Data, participant: String, index: UInt8) {
        provider.setKey(keyData: key, participantId: participant, index: Int32(index))
        if participant != room.localParticipant.identity?.stringValue {
            peers[participant, default: []].insert(index)
            refreshVideo()
        }
    }

    func remove(_ participant: String) {
        // The SDK has no per-participant erase. Invalidate each installed slot before identity reuse.
        guard let slots = peers.removeValue(forKey: participant) else { return }
        for slot in slots {
            let replacement = Data((0..<32).map { _ in UInt8.random(in: .min ... .max) })
            provider.setKey(keyData: replacement, participantId: participant, index: Int32(slot))
        }
        refreshVideo()
    }

    func activate(_ index: UInt8) {
        provider.setCurrentKeyIndex(Int32(index))
        #if DEBUG && CallLab
        lab?.senderIndex = provider.getCurrentKeyIndex()
        #endif
    }

    func set(_ track: MediaTrack, enabled: Bool) async throws {
        // Don't queue camera shutdown behind a screen share waiting for its first frame.
        if track == .camera && !enabled {
            let options = (localCamera?.capturer as? CameraCapturer)?.options
            try await discardCamera()
            cameraOptions = options
            return
        }
        // LiveKit queues setMicrophone behind camera publication waiting for its first frame.
        if track == .microphone,
           let mic = room.localParticipant.localAudioTracks.first(where: { $0.source == .microphone }) {
            try await perform(track) {
                if enabled { try await mic.unmute() }
                else { try await mic.mute() }
            }
            return
        }
        #if DEBUG && CallLab
        if let lab {
            try await perform(track) { [room] in try await lab.set(room.localParticipant, track, enabled) }
            refreshVideo()
            return
        }
        #endif
        try await perform(track) { [room, cameraOptions] in
            switch track {
            case .camera: try await room.localParticipant.setCamera(enabled: true, captureOptions: cameraOptions)
            case .microphone: try await room.localParticipant.setMicrophone(enabled: enabled)
            }
        }
        refreshVideo()
    }

    func disconnect() async {
        let previousShare = share
        previousShare?.stop()
        #if os(macOS)
        let devices = panel?.devices
        #endif
        panel = nil
        peers.removeAll()
        closed = nil
        let pending = operations.values
        for task in pending { task.cancel() }
        if let mic = room.localParticipant.localAudioTracks.first(where: { $0.source == .microphone }) {
            try? await mic.mute()
        }
        #if os(macOS)
        await previousShare?.wait()
        #endif
        for task in pending { _ = await task.result }
        #if DEBUG && CallLab
        lab?.stop()
        #endif
        await room.disconnect()
        #if os(iOS)
        // A ReplayKit permission sheet must never keep the camera connected.
        await previousShare?.wait()
        #endif
        #if DEBUG && CallLab
        if lab != nil && room.connectionState == .disconnected && room.localParticipant.trackPublications.isEmpty {
            WindowLab.openRooms -= 1
        }
        #endif
        #if os(macOS)
        devices?.disconnected()
        #endif
    }
}

@_cdecl("federra_calls_self_test")
public func federra_calls_self_test() -> Int32 {
    let provider = makeProvider()
    let options = provider.options
    guard !options.sharedKey, options.ratchetWindowSize == 10, options.keyRingSize == 256,
          options.discardFrameWhenCryptorNotReady, options.keyDerivationAlgorithm == .hkdf,
          options.keySize == .bits128 else { return 1 }
    let local = Data(repeating: 1, count: 16)
    let remote = Data(repeating: 2, count: 32)
    provider.setKey(keyData: local, participantId: "local", index: 255)
    guard provider.getCurrentKeyIndex() == 0 else { return 2 }
    provider.setCurrentKeyIndex(255)
    provider.setKey(keyData: remote, participantId: "remote", index: 255)
    provider.setKey(keyData: remote, participantId: "remote", index: 3)
    guard provider.getCurrentKeyIndex() == 255,
          provider.exportKey(participantId: "local", index: 255) == local,
          provider.exportKey(participantId: "remote", index: 255) == remote else { return 3 }
    return 0
}
