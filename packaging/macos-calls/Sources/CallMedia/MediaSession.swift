import Foundation
import LiveKit

public enum MediaTrack: Equatable, Sendable { case microphone, camera }

public enum MediaEvent: Equatable, Sendable {
    case connecting(UInt64), connected(UInt64), failed(UInt64), ended(UInt64)
    case installed(UInt64, String, UInt8), activated(UInt64, UInt8)
    case changed(UInt64, MediaTrack, Bool)
    case reconnecting(UInt64, Bool)
    case endRequested(UInt64), trackFailed(UInt64, MediaTrack)
}

public enum MediaError: Error {
    case invalidAttempt, unavailable, invalidKey, connectionFailed, trackFailed
}

@MainActor
protocol MediaRoom: AnyObject {
    func connect(url: String, token: String, closed: @escaping () -> Void) async throws -> (String, String)
    func install(_ key: Data, participant: String, index: UInt8)
    func activate(_ index: UInt8)
    func set(_ track: MediaTrack, enabled: Bool) async throws
    func disconnect() async
}

@MainActor
public final class MediaSession {
    private let makeRoom: () -> MediaRoom
    private let events: (MediaEvent) -> Void
    package private(set) var window: CallWindow?
    private var last: UInt64?
    private var room: MediaRoom?
    private var local: String?
    private var installed = Set<UInt8>()
    private var active = false
    private var closing = false
    private var changing = false

    public convenience init(events: @escaping (MediaEvent) -> Void) {
        self.init(makeRoom: { LiveRoom() }, events: events)
    }

    init(makeRoom: @escaping () -> MediaRoom, events: @escaping (MediaEvent) -> Void) {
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

    // Present before activating the first key. Subsequent requests only restore this window.
    package func present(_ id: UInt64, title: String, labels: CallWindow.Labels) {
        guard id == last, room != nil else { return }
        if let window { return window.show(id) }
        guard !active else { return }
        let panel = CallWindow(attempt: id, title: title, labels: labels) { [weak self] id, action in
            guard let self, self.last == id, self.room != nil else { return }
            switch action {
            case .end:
                guard let previous = self.invalidate(id) else { return }
                self.events(.endRequested(id))
                Task { await self.close(previous, id: id, failed: false) }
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
        if local != nil { panel.receive(.connected(id)) }
        panel.show(id)
    }

    /// Use a strictly increasing attempt number and a short-lived SFU credential.
    public func connect(_ id: UInt64, url: String, token: String, roomName: String, participant: String) async throws {
        guard room == nil, !closing, !roomName.isEmpty, !participant.isEmpty, last.map({ id > $0 }) ?? true else {
            throw MediaError.invalidAttempt
        }
        last = id
        let next = makeRoom()
        room = next
        if let live = next as? LiveRoom {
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

    public func activate(_ id: UInt64, index: UInt8) throws {
        let room = try connected(id)
        guard installed.contains(index) else { throw MediaError.invalidKey }
        room.activate(index)
        active = true
        emit(.activated(id, index))
    }

    public func set(_ id: UInt64, track: MediaTrack, enabled: Bool) async throws {
        let current = try connected(id)
        guard !changing, !enabled || active else { throw MediaError.unavailable }
        changing = true
        defer { if last == id { changing = false } }
        do { try await current.set(track, enabled: enabled) }
        catch { throw MediaError.trackFailed }
        guard room === current, last == id else { throw MediaError.unavailable }
        emit(.changed(id, track, enabled))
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
        room = nil
        local = nil
        installed.removeAll()
        active = false
        changing = false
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
    private let provider = makeProvider()
    private lazy var room = Room(delegate: self, roomOptions: RoomOptions(
        encryptionOptions: EncryptionOptions(keyProvider: provider)
    ))
    var connectionChanged: ((Bool) -> Void)?

    func matches(_ name: String, _ participant: String) -> Bool {
        room.name == name && room.localParticipant.identity?.stringValue == participant
    }

    nonisolated func roomIsReconnecting(_ room: Room) {
        Task { @MainActor [weak self] in self?.connectionChanged?(true) }
    }

    nonisolated func roomDidReconnect(_ room: Room) {
        Task { @MainActor [weak self] in self?.connectionChanged?(false) }
    }

    private var closed: (() -> Void)?
    private var operation: Task<Void, Error>?

    func connect(url: String, token: String, closed: @escaping () -> Void) async throws -> (String, String) {
        self.closed = closed
        try await perform { [room] in try await room.connect(url: url, token: token) }
        return (room.name ?? "", room.localParticipant.identity?.stringValue ?? "")
    }

    // Drain pending publication or connection before releasing the room.
    private func perform(_ work: @escaping @MainActor () async throws -> Void) async throws {
        let task = Task {
            try Task.checkCancellation()
            try await work()
        }
        operation = task
        defer { operation = nil }
        try await withTaskCancellationHandler(operation: { try await task.value },
                                              onCancel: { task.cancel() })
    }

    nonisolated func room(_ room: Room, didDisconnectWithError error: LiveKitError?) {
        Task { @MainActor [weak self] in self?.closed?() }
    }

    func install(_ key: Data, participant: String, index: UInt8) {
        provider.setKey(keyData: key, participantId: participant, index: Int32(index))
    }

    func activate(_ index: UInt8) {
        provider.setCurrentKeyIndex(Int32(index))
    }

    func set(_ track: MediaTrack, enabled: Bool) async throws {
        try await perform { [room] in
            switch track {
            case .camera: try await room.localParticipant.setCamera(enabled: enabled)
            case .microphone: try await room.localParticipant.setMicrophone(enabled: enabled)
            }
        }
    }

    func disconnect() async {
        closed = nil
        operation?.cancel()
        _ = await operation?.result
        await room.disconnect()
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
