import AppKit

@MainActor
final class DesktopCall {
    struct Config: Decodable {
        let url, participant, room, title: String
        let connecting, microphone, camera, share, end, reconnecting: String
        let video: Bool
        let devices, output, system, stopShare, shareFailed, cancel: String
    }

    static var current: DesktopCall?
    static var last: UInt64 = 0
    let id: UInt64
    private let notify: (Int32) -> Void
    private var config: Config?
    private var remote: String?
    private var publishing = false
    private var stopped = false
    private let room: MediaRoom?
    lazy var session: MediaSession = {
        let events: (MediaEvent) -> Void = { [weak self] event in self?.receive(event) }
        if let room { return MediaSession(makeRoom: { room }, events: events) }
        return MediaSession(events: events)
    }()

    init(id: UInt64, room: MediaRoom? = nil, notify: @escaping (Int32) -> Void) {
        self.id = id
        self.room = room
        self.notify = notify
    }

    private func receive(_ event: MediaEvent) {
        guard !stopped, let config else { return }
        switch event {
        case .connecting(id):
            session.present(id, title: config.title, labels: .init(
                connecting: config.connecting, microphone: config.microphone,
                camera: config.camera, share: config.share, end: config.end,
                devices: config.devices, output: config.output, system: config.system,
                stopShare: config.stopShare, shareFailed: config.shareFailed, cancel: config.cancel))
        case .connected(id): notify(1)
        case .changed(id, .microphone, let enabled): notify(enabled ? 3 : 2)
        case .changed(id, .camera, let enabled): notify(enabled ? 10 : 11)
        case .endRequested(id): stopped = true; notify(4)
        case .failed(id): stopped = true; notify(5)
        case .trackFailed(id, .camera): notify(6)
        case .trackFailed(id, .microphone): notify(9)
        case .reconnecting(id, let reconnecting):
            session.window?.status.stringValue = reconnecting ? config.reconnecting : ""
            notify(reconnecting ? 7 : 8)
        default: break
        }
    }

    func start(_ config: Config, token: String) async throws {
        guard !stopped else { throw MediaError.invalidAttempt }
        self.config = config
        try await session.connect(id, url: config.url, token: token, roomName: config.room,
                                  participant: config.participant)
    }

    func key(participant: String, index: UInt8, material: Data) throws {
        guard !stopped, let config, material.count == 32 else { throw MediaError.invalidKey }
        if participant != config.participant {
            guard remote == nil || remote == participant else { throw MediaError.invalidKey }
            remote = participant
        }
        try session.install(id, key: material, participant: participant, index: index)
    }

    func publish() async throws {
        guard !stopped, !publishing, remote != nil else { throw MediaError.unavailable }
        publishing = true
        try session.activate(id, index: 0)
        try await session.set(id, track: .microphone, enabled: true)
        if !stopped, config?.video == true {
            do { try await session.set(id, track: .camera, enabled: true) }
            catch { if !stopped { notify(6) } }
        }
    }

    func stop() {
        stopped = true
        session.stopNow(id)
    }

    func command(_ code: Int32, data: Data, secret: Data) async throws {
        guard !stopped else { return }
        let text = String(decoding: data, as: UTF8.self)
        switch code {
        case 1:
            try await start(JSONDecoder().decode(Config.self, from: data), token: String(decoding: secret, as: UTF8.self))
        case 2:
            session.window?.updateParticipants(id, names: [text])
            try await publish()
        case 3: session.window?.show(id)
        case 4, 5: try await session.set(id, track: .microphone, enabled: code == 5)
        default: throw MediaError.invalidAttempt
        }
    }
}

@_cdecl("federra_call_command")
public func federra_call_command(_ id: UInt64, _ code: Int32,
                                 _ bytes: UnsafeRawPointer, _ length: Int,
                                 _ key: UnsafeRawPointer, _ size: Int,
                                 _ notify: @escaping @convention(c) (UInt64, Int32) -> Void) {
    if code == 0 {
        let stop: @MainActor @Sendable () -> Void = {
            DesktopCall.last = max(DesktopCall.last, id)
            if DesktopCall.current?.id == id {
                DesktopCall.current?.stop()
                DesktopCall.current = nil
            }
        }
        if Thread.isMainThread { MainActor.assumeIsolated { stop() } }
        else { DispatchQueue.main.async(execute: stop) }
        return
    }
    let data = Data(bytes: bytes, count: length)
    let secret = Data(bytes: key, count: size)
    DispatchQueue.main.async {
        if code == 1 {
            guard id > DesktopCall.last else { return }
            DesktopCall.current?.stop()
            DesktopCall.last = id
            DesktopCall.current = DesktopCall(id: id) { notify(id, $0) }
        }
        guard let call = DesktopCall.current, call.id == id else { return }
        // The main queue installs both keys in order before publication can run.
        if (256...511).contains(code) {
            do { try call.key(participant: String(decoding: data, as: UTF8.self),
                              index: UInt8(code - 256), material: secret) }
            catch { call.stop(); notify(id, 5) }
            return
        }
        Task { @MainActor in
            guard call === DesktopCall.current else { return }
            do { try await call.command(code, data: data, secret: secret) }
            catch {
                guard call === DesktopCall.current else { return }
                call.stop()
                notify(id, code == 2 || code == 5 ? 9 : 5)
            }
        }
    }
}
