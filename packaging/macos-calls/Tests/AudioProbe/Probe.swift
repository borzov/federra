import AppKit
import CallMedia
import LiveKit
import AVFoundation

// One detector per attempt. WebRTC delivers PCM on its renderer queue.
private final class Detector: NSObject, AudioRenderer, @unchecked Sendable {
    private let frequency: Double
    init(frequency: Double) { self.frequency = frequency }
    private let lock = NSLock()
    private var blocks: Int32 = 0
    var count: Int32 { lock.withLock { blocks } }

    func render(pcmBuffer buffer: AVAudioPCMBuffer) {
        let n = Int(buffer.frameLength)
        let rate = buffer.format.sampleRate
        guard rate >= 8000, Double(n) >= rate * 0.008 else { return }
        let stride = buffer.stride
        let floats = buffer.floatChannelData?[0]
        let shorts = buffer.int16ChannelData?[0]
        guard floats != nil || shorts != nil else { return }
        // Goertzel power relative to total energy rejects silence and the local tone.
        let coefficient = 2 * cos(2 * .pi * frequency / rate)
        var a = 0.0, b = 0.0, energy = 0.0
        for i in 0..<n {
            let offset = i * stride
            let x = floats.map { Double($0[offset]) } ?? Double(shorts![offset]) / 32768
            energy += x * x
            (a, b) = (x + coefficient * a - b, a)
        }
        let power = a * a + b * b - coefficient * a * b
        guard energy > 0.000001 * Double(n), 2 * power > 0.65 * Double(n) * energy else { return }
        lock.withLock { if blocks < Int32.max { blocks += 1 } }
    }
}

@MainActor
private final class Probe: NSObject, RoomDelegate {
    static var current: Probe?
    static var last: UInt64?
    let id: UInt64
    let expectedRoom: String
    let local: String
    let remote: String
    let share = TestShare()
    let pattern = PatternDetector()
    private var video: RemoteVideoTrack?
    private var screen: RemoteTrackPublication?
    var receivingScreen: Bool { screen != nil }
    let detector: Detector
    let frequency: Double
    let keys = BaseKeyProvider(options: KeyProviderOptions(
        sharedKey: false, ratchetWindowSize: 10, keyRingSize: 256,
        discardFrameWhenCryptorNotReady: true, keyDerivationAlgorithm: .hkdf, keySize: .bits128
    ))
    lazy var room = Room(delegate: self, roomOptions: RoomOptions(
        encryptionOptions: EncryptionOptions(keyProvider: keys)
    ))
    private var track: RemoteAudioTrack?
    private var publication: RemoteTrackPublication?
    private var tone: Task<Void, Never>?
    private var pending: Task<Int32, Never>?
    private var cleanup: Task<Void, Never>?
    private var connected = false
    private var cancelOnReconnect = false
    private var recovered = false
    private var cancelledDuringReconnect = false

    nonisolated func roomIsReconnecting(_ room: Room) {
        Task { @MainActor [weak self] in
            guard let self, self.cancelOnReconnect, room.connectionState == .reconnecting else { return }
            self.cancelledDuringReconnect = true
            await self.stop()
        }
    }

    nonisolated func roomDidReconnect(_ room: Room) {
        Task { @MainActor [weak self] in
            guard let self, self.ready, Probe.current === self,
                  room.name == self.expectedRoom, room.localParticipant.identity?.stringValue == self.local else { return }
            self.recovered = true
        }
    }

    func reconnect(ending: Bool) async -> Int32 {
        recovered = false
        cancelOnReconnect = ending
        do { try await room.debug_simulate(scenario: .fullReconnect) }
        catch { if !cancelledDuringReconnect { return -8 } }
        for _ in 0..<100 {
            if ending && cancelledDuringReconnect && Probe.current == nil && room.connectionState == .disconnected { return 0 }
            if !ending && recovered && ready && room.connectionState == .connected { return 0 }
            try? await Task.sleep(for: .milliseconds(100))
        }
        return -8
    }

    private var keyed = false

    init(_ id: UInt64, expectedRoom: String, local: String, remote: String, peer: Bool) {
        self.expectedRoom = expectedRoom
        self.id = id
        self.local = local
        self.remote = remote
        frequency = peer ? 700 : 1100
        detector = Detector(frequency: peer ? 1100 : 700)
    }

    nonisolated func room(_ room: Room, participant: RemoteParticipant,
                          didSubscribeTrack publication: RemoteTrackPublication) {
        Task { @MainActor [weak self] in
            guard let self, self.cleanup == nil, Probe.current === self,
                  participant.identity?.stringValue == self.remote else { return }
            if publication.source == .screenShareVideo, let video = publication.track as? RemoteVideoTrack {
                self.detachScreen()
                self.screen = publication
                self.video = video
                video.add(videoRenderer: self.pattern)
                return
            }
            guard let audio = publication.track as? RemoteAudioTrack else { return }
            self.track?.remove(audioRenderer: self.detector)
            self.publication = publication
            self.track = audio
            audio.add(audioRenderer: self.detector)
        }
    }

    nonisolated func room(_ room: Room, participant: RemoteParticipant,
                          didUnsubscribeTrack publication: RemoteTrackPublication) {
        Task { @MainActor [weak self] in
            guard let self else { return }
            if self.screen === publication { self.detachScreen() }
            if self.publication === publication { self.detach() }
        }
    }

    nonisolated func room(_ room: Room, didDisconnectWithError error: LiveKitError?) {
        Task { @MainActor [weak self] in await self?.stop() }
    }

    private func detachScreen() {
        video?.remove(videoRenderer: pattern)
        video = nil
        screen = nil
    }

    private func detach() {
        track?.remove(audioRenderer: detector)
        track = nil
        publication = nil
    }

    func stop() async {
        if let cleanup { return await cleanup.value }
        pending?.cancel()
        tone?.cancel()
        share.cancel()
        detachScreen()
        detach()
        let cleanup = Task { [pending, tone, room] in
            _ = await pending?.value
            await tone?.value
            await room.disconnect()
        }
        self.cleanup = cleanup
        await cleanup.value
        if Probe.current === self { Probe.current = nil }
    }

    func run(_ operation: @escaping @MainActor () async -> Int32) async -> Int32 {
        guard pending == nil, cleanup == nil else { return -2 }
        let job = Task { await operation() }
        pending = job
        let result = await withTaskCancellationHandler(operation: { await job.value },
                                                       onCancel: { job.cancel() })
        pending = nil
        guard cleanup == nil else { return -2 }
        if result < 0 { await stop() }
        return result
    }

    func connect(url: String, token: String) async -> Int32 {
        guard !Task.isCancelled, AudioManager.shared.isManualRenderingMode else { return -3 }
        do { try await room.connect(url: url, token: token) } catch { return -4 }
        guard !Task.isCancelled, room.name == expectedRoom, room.localParticipant.identity?.stringValue == local else { return -4 }
        connected = true
        return 0
    }

    var ready: Bool { connected && cleanup == nil }

    func install(_ key: Data, local isLocal: Bool, index: Int32) -> Int32 {
        guard ready else { return -2 }
        keys.setKey(keyData: key, participantId: isLocal ? local : remote, index: index)
        if isLocal {
            keys.setCurrentKeyIndex(index)
            keyed = true
        }
        return 0
    }

    func setShare(_ enabled: Bool) async -> Int32 {
        guard ready, keyed else { return -5 }
        return await run {
            do {
                if enabled { try await self.share.start(self.room.localParticipant) }
                else { try await self.share.stop(self.room.localParticipant) }
                return 0
            } catch { return -6 }
        }
    }

    func publish() async -> Int32 {
        guard ready, keyed, tone == nil else { return -5 }
        return await run { await self.sendTone() }
    }

    private func sendTone() async -> Int32 {
        guard !Task.isCancelled, AudioManager.shared.isManualRenderingMode else { return -3 }
        let audio = await LocalAudioTrack.createTrack(options: .noProcessing)
        guard !Task.isCancelled, ready, AudioManager.shared.isManualRenderingMode else { return -3 }
        do { _ = try await room.localParticipant.publish(audioTrack: audio) } catch { return -6 }
        guard !Task.isCancelled, ready, AudioManager.shared.isManualRenderingMode else { return -3 }
        guard let format = AVAudioFormat(standardFormatWithSampleRate: 48000, channels: 1),
              let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 480),
              let samples = buffer.floatChannelData?[0] else { return -6 }
        buffer.frameLength = 480
        // An integral number of periods per block, so the loop has no phase discontinuity.
        for i in 0..<480 { samples[i] = Float(0.25 * sin(2 * .pi * frequency * Double(i) / 48000)) }
        tone = Task { [weak self] in
            let clock = ContinuousClock()
            var next = clock.now
            while !Task.isCancelled {
                guard AudioManager.shared.isManualRenderingMode else {
                    Task { @MainActor [weak self] in await self?.stop() }
                    return
                }
                AudioManager.shared.mixer.capture(appAudio: buffer)
                next = max(next + .milliseconds(10), clock.now)
                do { try await clock.sleep(until: next) } catch { return }
            }
        }
        return 0
    }
}

private final class Reply: @unchecked Sendable {
    let done = DispatchSemaphore(value: 0)
    var result: Int32 = -7
}

// Rust calls on worker threads only. The main run loop must remain live.
private func call(_ id: UInt64, _ body: @escaping @MainActor @Sendable () async -> Int32) -> Int32 {
    guard !Thread.isMainThread else { return -1 }
    let reply = Reply()
    let task = Task { @MainActor in
        guard !Task.isCancelled else { return }
        reply.result = await body()
        reply.done.signal()
    }
    guard reply.done.wait(timeout: .now() + 30) == .success else {
        task.cancel()
        Task { @MainActor in
            if let probe = Probe.current, probe.id == id { await probe.stop() }
        }
        return -7
    }
    return reply.result
}

@_cdecl("rtc_start")
public func rtc_start(attempt: UInt64, url: UnsafePointer<CChar>, token: UnsafePointer<CChar>,
                      room: UnsafePointer<CChar>, local: UnsafePointer<CChar>, remote: UnsafePointer<CChar>,
                      peer: Int32) -> Int32 {
    guard let url = String(validatingCString: url), let token = String(validatingCString: token),
          let room = String(validatingCString: room), !room.isEmpty,
          let local = String(validatingCString: local), let remote = String(validatingCString: remote),
          !url.isEmpty, !token.isEmpty, !local.isEmpty, !remote.isEmpty, local != remote else { return -1 }
    return call(attempt) {
        guard Probe.current == nil, Probe.last.map({ attempt > $0 }) ?? true else { return -2 }
        do { try AudioManager.shared.setManualRenderingMode(true) } catch { return -3 }
        guard AudioManager.shared.isManualRenderingMode, !Task.isCancelled else { return -3 }
        let probe = Probe(attempt, expectedRoom: room, local: local, remote: remote, peer: peer == 1)
        Probe.current = probe
        Probe.last = attempt
        return await probe.run { await probe.connect(url: url, token: token) }
    }
}

@_cdecl("rtc_key")
public func rtc_key(attempt: UInt64, local: Int32, index: Int32, bytes: UnsafePointer<UInt8>, count: Int32) -> Int32 {
    guard count == 16 || count == 32, (0...255).contains(index) else { return -1 }
    let data = Data(bytes: bytes, count: Int(count))
    return call(attempt) {
        guard let probe = Probe.current, probe.id == attempt else { return -2 }
        return probe.install(data, local: local == 1, index: index)
    }
}

@_cdecl("rtc_publish")
public func rtc_publish(attempt: UInt64) -> Int32 {
    call(attempt) {
        guard let probe = Probe.current, probe.id == attempt else { return -2 }
        return await probe.publish()
    }
}

// Exercise the actual AppKit window while the receiver is decoding both tracks.
@_cdecl("rtc_window")
public func rtc_window(attempt: UInt64) -> Int32 {
    call(attempt) {
        guard let probe = Probe.current, probe.id == attempt, probe.ready,
              let sid = probe.room.localParticipant.sid else { return -2 }
        _ = NSApplication.shared
        var unexpected = false
        let labels = CallWindow.Labels(connecting: "Connecting…", microphone: "Microphone",
                                       camera: "Camera", share: "Share window", end: "End call")
        let panel = CallWindow(attempt: attempt, title: "Federra · MatrixRTC", labels: labels) { _, _ in
            unexpected = true
        }
        defer { panel.receive(.ended(attempt)) }
        panel.updateParticipants(attempt, names: ["Native", "Peer"])
        panel.receive(.connected(attempt))
        panel.receive(.changed(attempt, .microphone, true))
        panel.show(attempt)
        let window = panel.window
        window.miniaturize(nil)
        for _ in 0..<100 where !window.isMiniaturized { try? await Task.sleep(for: .milliseconds(20)) }
        guard window.isMiniaturized else { return -9 }
        let audio = probe.detector.count, video = probe.pattern.count
        for _ in 0..<100 {
            if probe.detector.count > audio && probe.pattern.count > video { break }
            try? await Task.sleep(for: .milliseconds(30))
        }
        guard window.isMiniaturized, probe.detector.count > audio, probe.pattern.count > video else { return -9 }
        panel.show(attempt)
        for _ in 0..<100 where window.isMiniaturized { try? await Task.sleep(for: .milliseconds(20)) }
        guard !unexpected, window.isVisible, !window.isMiniaturized, panel.window === window,
              probe.ready, probe.room.localParticipant.sid == sid else { return -9 }
        return 0
    }
}

@_cdecl("rtc_heard")
public func rtc_heard(attempt: UInt64) -> Int32 {
    call(attempt) {
        guard let probe = Probe.current, probe.id == attempt, probe.ready else { return -2 }
        return probe.detector.count
    }
}

@_cdecl("rtc_stop")
public func rtc_stop(attempt: UInt64) -> Int32 {
    call(attempt) {
        guard let probe = Probe.current else { return Probe.last == attempt ? 0 : -2 }
        guard probe.id == attempt else { return -2 }
        await probe.stop()
        return 0
    }
}

@_cdecl("rtc_share")
public func rtc_share(attempt: UInt64, enabled: Int32) -> Int32 {
    call(attempt) {
        guard let probe = Probe.current, probe.id == attempt else { return -2 }
        return await probe.setShare(enabled == 1)
    }
}

@_cdecl("rtc_changes")
public func rtc_changes(attempt: UInt64) -> Int32 {
    call(attempt) {
        guard let probe = Probe.current, probe.id == attempt, probe.ready else { return -2 }
        return probe.pattern.count
    }
}

@_cdecl("rtc_reconnect")
public func rtc_reconnect(attempt: UInt64, end: Int32) -> Int32 {
    call(attempt) {
        guard let probe = Probe.current, probe.id == attempt, probe.ready else { return -2 }
        return await probe.reconnect(ending: end == 1)
    }
}

@_cdecl("rtc_screen")
public func rtc_screen(attempt: UInt64) -> Int32 {
    call(attempt) {
        guard let probe = Probe.current, probe.id == attempt, probe.ready else { return -2 }
        return probe.receivingScreen ? 1 : 0
    }
}
