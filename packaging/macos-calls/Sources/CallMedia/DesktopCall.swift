#if os(macOS)
import AppKit
#else
import Foundation
#endif

@MainActor
final class DesktopCall {
    struct Config: Decodable {
        let url, participant, room, title: String
        #if os(iOS)
        let callId, roomId: String
        let group: Bool
        #else
        let connecting, microphone, camera, share, end, reconnecting: String
        let focus: [String:String]?
        let group: Bool?
        let avatar: String?
        let devices, output, system, stopShare, shareFailed, cancel: String
        #endif
        let video: Bool
    }

    static var current: DesktopCall?
    static var last: UInt64 = 0
    let id: UInt64
    private let notify: (Int32) -> Void
    private var config: Config?
    private var remotes = Set<String>()
    private var members = Set<String>()
    private var senderIndex: UInt8?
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
            #if os(iOS)
            guard let owner = Calls.owner else { return }
            let panel = CallWindow(attempt: id, group: config.group)
            session.present(panel)
            owner.attach(panel)
            #else
            session.present(id, title: config.title, labels: .init(
                connecting: config.connecting, microphone: config.microphone,
                camera: config.camera, share: config.share, end: config.end,
                devices: config.devices, output: config.output, system: config.system,
                stopShare: config.stopShare, shareFailed: config.shareFailed, cancel: config.cancel))
            session.window?.configure(group: config.group ?? false, focus: config.focus ?? [:], portrait: config.avatar)
            session.window?.openChat = { [weak self] in
                guard let self, !self.stopped else { return }
                self.notify(15)
            }
            session.window?.remoteVideoChanged = { [weak self] enabled in
                guard let self, !self.stopped else { return }
                self.notify(enabled ? 16 : 17)
            }
            #endif
            session.window?.sharingChanged = { [weak self] running in
                guard let self, !self.stopped else { return }
                self.notify(running ? 13 : 14)
            }
        case .connected(id): notify(1)
        case .changed(id, .microphone, let enabled): notify(enabled ? 3 : 2)
        case .changed(id, .camera, let enabled): notify(enabled ? 10 : 11)
        case .endRequested(id): stopped = true; notify(4)
        case .failed(id): stopped = true; notify(5)
        case .trackFailed(id, .camera): notify(6)
        case .trackFailed(id, .microphone): notify(9)
        case .reconnecting(id, let reconnecting):
            #if os(macOS)
            session.window?.reconnecting(reconnecting ? config.reconnecting : nil)
            #endif
            notify(reconnecting ? 7 : 8)
        default: break
        }
    }

    func start(_ config: Config, token: String) async throws {
        guard !stopped else { throw MediaError.invalidAttempt }
        #if os(iOS)
        guard let owner = Calls.owner, owner.matches(config) else { throw MediaError.invalidAttempt }
        #endif
        self.config = config
        try await session.connect(id, url: config.url, token: token, roomName: config.room,
                                  participant: config.participant)
    }

    func roster(_ data: Data) throws {
        guard !stopped, let window = session.window else { throw MediaError.invalidAttempt }
        let names = try JSONDecoder().decode([String: String].self, from: data)
        members = Set(names.keys)
        window.updateParticipants(id, names: names)
        notify(12)
    }

    func key(participant: String, index: UInt8, material: Data) throws {
        guard !stopped, let config, material.count == 32 else { throw MediaError.invalidKey }
        guard participant == config.participant || members.contains(participant) else { throw MediaError.invalidKey }
        try session.install(id, key: material, participant: participant, index: index)
        if participant == config.participant {
            senderIndex = index
            if publishing { try session.activate(id, index: index) }
        } else {
            remotes.insert(participant)
        }
    }

    func remove(_ participant: String) throws {
        guard !stopped else { return }
        if members.remove(participant) != nil, let panel = session.window {
            var names = panel.stage.names
            names.removeValue(forKey: participant)
            panel.updateParticipants(id, names: names)
        }
        guard remotes.remove(participant) != nil else { return }
        try session.remove(id, participant: participant)
    }

    func publish() async throws {
        guard !stopped, !publishing, !remotes.isEmpty, let senderIndex else { throw MediaError.unavailable }
        publishing = true
        try session.activate(id, index: senderIndex)
        try await session.set(id, track: .microphone, enabled: true)
        if !stopped, config?.video == true {
            do { try await session.set(id, track: .camera, enabled: true) }
            catch {
                if !stopped {
                    session.window?.receive(.trackFailed(id, .camera))
                    notify(6)
                }
            }
        }
    }

    func stop() {
        stopped = true
        session.stopNow(id)
    }

    func command(_ code: Int32, data: Data, secret: Data) async throws {
        guard !stopped else { return }
        switch code {
        case 1:
            try await start(JSONDecoder().decode(Config.self, from: data), token: String(decoding: secret, as: UTF8.self))
        case 2: try await publish()
        case 8: session.stopShare(id)
        #if os(macOS)
        case 3: session.window?.show(id)
        case 9: session.window?.window.miniaturize(nil)
        #endif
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
        // Membership changes and key installs must stay in issue order.
        if code == 6 || code == 7 || (256...511).contains(code) {
            let participant = String(decoding: data, as: UTF8.self)
            do {
                if code == 7 { try call.roster(data) }
                else if code == 6 { try call.remove(participant) }
                else { try call.key(participant: participant, index: UInt8(code - 256), material: secret) }
            } catch { call.stop(); notify(id, 5) }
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
