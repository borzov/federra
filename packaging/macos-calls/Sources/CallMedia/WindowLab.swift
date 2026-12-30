#if DEBUG && CallLab
import AppKit
import LiveKit
import TestSignals

@MainActor
final class WindowLab {
    static var enabled = false
    static weak var current: WindowLab?
    static func create() -> WindowLab? {
        guard enabled else { return nil }
        let lab = WindowLab()
        current = lab
        return lab
    }

    private static let peer = CommandLine.arguments.last == "peer"
    let camera = TestVideo(camera: true, horizontal: peer)
    let pattern = PatternDetector(horizontal: !peer)
    let heard = Detector(frequency: peer ? 1100 : 700)
    private var tone: Task<Void, Never>?
    private var audio: RemoteAudioTrack?
    private var video: RemoteVideoTrack?

    func receive(_ microphone: RemoteAudioTrack?, _ camera: RemoteVideoTrack?) {
        if audio !== microphone {
            audio?.remove(audioRenderer: heard)
            audio = microphone
            audio?.add(audioRenderer: heard)
        }
        if video !== camera {
            video?.remove(videoRenderer: pattern)
            video = camera
            video?.add(videoRenderer: pattern)
        }
    }

    func set(_ participant: LocalParticipant, _ track: MediaTrack, _ enabled: Bool) async throws {
        guard AudioManager.shared.isManualRenderingMode else { throw MediaError.unavailable }
        switch track {
        case .camera:
            if enabled { try await camera.start(participant) }
            else { try await camera.stop(participant) }
        case .microphone:
            try await participant.setMicrophone(enabled: enabled, captureOptions: .noProcessing)
            if enabled && tone == nil {
                tone = startTone(Self.peer ? 700 : 1100) { preconditionFailure("manual rendering stopped") }
            }
        }
    }

    func stop() {
        tone?.cancel()
        camera.cancel()
        receive(nil, nil)
    }
}

// Only the two-process loopback fixture calls this before any media command.
@_cdecl("federra_lab_init")
public func federra_lab_init() -> Int32 {
    guard Thread.isMainThread else { return -1 }
    do { try AudioManager.shared.setManualRenderingMode(true) } catch { return -1 }
    guard AudioManager.shared.isManualRenderingMode else { return -1 }
    MainActor.assumeIsolated { _ = NSApplication.shared; WindowLab.enabled = true }
    return 0
}

@_cdecl("federra_lab_window")
public func federra_lab_window(_ command: Int32) -> Int32 {
    guard !Thread.isMainThread else { return -1 }
    return DispatchQueue.main.sync {
        guard AudioManager.shared.isManualRenderingMode else { return -1 }
        guard let panel = DesktopCall.current?.session.window, let lab = WindowLab.current else {
            return command == 0 ? 0 : -1
        }
        let window = panel.window
        switch command {
        case 8: return lab.camera.waiting ? 1 : 0
        case 9:
            guard lab.camera.waiting else { return -1 }
            lab.camera.holdFrames = false
            return 0
        case 3, 10:
            guard panel.camera.isEnabled else { return -1 }
            lab.camera.holdFrames = command == 10
            panel.camera.performClick(nil)
            return 0
        case 4: return lab.pattern.frames
        case 5: return lab.pattern.count
        case 6: return lab.heard.count
        case 7:
            if panel.peer.track == nil { return 0 }
            if panel.peer.isRendering && panel.preview.track == nil { return 3 }
            return panel.peer.isRendering && panel.preview.isRendering ? 1 : 2
        default: break
        }
        if command == 1 { window.miniaturize(nil) }
        if command == 2 { window.performClose(nil) }
        if window.isMiniaturized { return 2 }
        return window.isVisible ? 1 : 0
    }
}
#endif
