#if DEBUG && CallLab
import AppKit
import ScreenCaptureKit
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
        openRooms += 1
        return lab
    }

    private static let users = ["native", "peer", "third"]
    private static let frequencies = [1100.0, 700.0, 1500.0]
    private static let peer = CommandLine.arguments.last == "peer"
    let camera = TestVideo(camera: true, horizontal: peer)
    let pattern = PatternDetector(horizontal: !peer)
    let heard = Detector(frequency: peer ? 1100 : 700)
    var reconnect: (() -> Void)?
    var recovering = false
    var restored = false
    var hangup = false
    static var endedWhileRecovering = false
    static var openRooms: Int32 = 0

    var memberCount = 0
    var senderIndex: Int32 = -1
    var generation: Int32 = 0
    private var meters = [Int: (Detector, PatternDetector, RemoteAudioTrack, RemoteVideoTrack)]()

    func measure(_ participants: [RemoteParticipant]) {
        var active = Set<Int>()
        for remote in participants {
            guard let id = remote.identity?.stringValue,
                  let i = Self.users.firstIndex(where: { id.hasPrefix("@"+$0+":localhost:8448:") }),
                  let audio = remote.audioTracks.first(where: { $0.source == .microphone })?.track as? RemoteAudioTrack,
                  let video = remote.videoTracks.first(where: { $0.source == .camera && !$0.isMuted })?.track as? RemoteVideoTrack
            else { continue }
            active.insert(i)
            if let previous = meters[i], previous.2 === audio && previous.3 === video { continue }
            detach(i)
            let tone = Detector(frequency: Self.frequencies[i])
            let pattern = PatternDetector(horizontal: i == 1)
            audio.add(audioRenderer: tone)
            video.add(videoRenderer: pattern)
            generation += 1
            meters[i] = (tone, pattern, audio, video)
        }
        for i in meters.keys where !active.contains(i) { detach(i) }
    }

    private func detach(_ i: Int) {
        guard let (tone, pattern, audio, video) = meters.removeValue(forKey: i) else { return }
        audio.remove(audioRenderer: tone)
        video.remove(videoRenderer: pattern)
    }

    func count(_ metric: Int) -> Int32 {
        guard let (tone, pattern, _, _) = meters[metric / 3] else { return -1 }
        switch metric % 3 {
        case 0: return pattern.frames
        case 1: return pattern.count
        default: return tone.count
        }
    }

    private var tone: Task<Void, Never>?
    private var audio: RemoteAudioTrack?
    private var video: RemoteVideoTrack?

    static var activeShares: Int32 = 0
    let shared = PatternDetector(horizontal: peer)
    private var presentation: RemoteVideoTrack?
    private var source: NSWindow?
    fileprivate weak var selection: WindowShare?
    private var decoy: NSWindow?
    private var animate: Task<Void, Never>?

    func choose(_ share: WindowShare) {
        guard #available(macOS 14.4, *) else { return share.stop(failed: true) }
        selection = share
        Self.activeShares += 1
        let frame = NSRect(x: Self.peer ? 380 : 20, y: 80, width: 320, height: 180)
        let window = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
        let overlap = NSWindow(contentRect: frame.offsetBy(dx: 110, dy: 20), styleMask: .borderless,
                               backing: .buffered, defer: false)
        source = window
        decoy = overlap
        window.isReleasedWhenClosed = false
        overlap.isReleasedWhenClosed = false
        overlap.backgroundColor = .red
        let half = NSBox(frame: NSRect(x: 0, y: 0, width: Self.peer ? 160 : 320, height: Self.peer ? 180 : 90))
        half.boxType = .custom
        half.borderWidth = 0
        half.isTransparent = false
        window.contentView?.addSubview(half)
        window.orderFrontRegardless()
        overlap.orderFrontRegardless()
        animate = Task {
            var invert = false
            while !Task.isCancelled {
                window.backgroundColor = invert ? .black : .white
                half.fillColor = invert ? .white : .black
                half.needsDisplay = true
                invert.toggle()
                try? await Task.sleep(for: .milliseconds(200))
            }
        }
        Task {
            do {
                try await Task.sleep(for: .milliseconds(200))
                let content = try await SCShareableContent.currentProcess
                guard source === window, window.isVisible, overlap.isVisible,
                      let selected = content.windows.first(where: {
                          Int($0.windowID) == window.windowNumber && $0.owningApplication?.processID == getpid()
                      }) else { return share.stop(failed: true) }
                share.select(SCContentFilter(desktopIndependentWindow: selected), size: selected.frame.size)
            } catch { share.stop(failed: true) }
        }
    }

    func closeSource() {
        animate?.cancel()
        animate = nil
        source?.close()
    }

    func shareEnded() {
        guard source != nil else { return }
        closeSource()
        decoy?.close()
        decoy = nil
        source = nil
        Self.activeShares -= 1
    }

    func receive(_ microphone: RemoteAudioTrack?, _ camera: RemoteVideoTrack?, _ screen: RemoteVideoTrack?) {
        if presentation !== screen {
            presentation?.remove(videoRenderer: shared)
            presentation = screen
            screen?.add(videoRenderer: shared)
        }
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
        case .microphone:
            try await participant.setMicrophone(enabled: enabled, captureOptions: .noProcessing)
            if enabled && tone == nil {
                guard let i = Self.users.firstIndex(of: CommandLine.arguments.last ?? "") else { throw MediaError.unavailable }
                tone = startTone(Self.frequencies[i]) { preconditionFailure("manual rendering stopped") }
            }
        }
    }

    func stop() {
        measure([])
        tone?.cancel()
        camera.cancel()
        receive(nil, nil, nil)
    }
}

// Only the loopback fixture calls this before any media command.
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
        if command == 18 { return WindowLab.activeShares + WindowLab.openRooms }
        if command == 29 { return WindowLab.endedWhileRecovering ? 1 : 0 }
        guard let panel = DesktopCall.current?.session.window, let lab = WindowLab.current else {
            return command == 0 ? 0 : -1
        }
        let window = panel.window
        switch command {
        case 24:
            let views = ([panel.peer] + panel.additional).filter { $0.track != nil }
            guard views.count == lab.memberCount, views.allSatisfy({ $0.isRendering && !$0.isHiddenOrHasHiddenAncestor }) else { return -1 }
            return Int32(views.count)
        case 25: return lab.senderIndex
        case 26, 27:
            guard let reconnect = lab.reconnect else { return -1 }
            WindowLab.endedWhileRecovering = false
            lab.hangup = command == 27
            reconnect()
            return 0
        case 28: return lab.restored ? 1 : 0
        case 39: return lab.generation
        case 30...38: return lab.count(Int(command - 30))
        case 20:
            panel.share.performClick(nil)
            guard let selection = lab.selection else { return -1 }
            selection.holdFrames = true
            return 0
        case 21: return lab.selection?.waiting == true ? 1 : 0
        case 22:
            guard let selection = lab.selection, selection.waiting else { return -1 }
            selection.holdFrames = false
            return 0
        case 23: lab.selection?.simulateUnpublish(); return 0
        case 19:
            guard let selection = lab.selection, selection.capturing else { return -1 }
            selection.simulateRevocation()
            return 0
        case 11:
            guard panel.share.isEnabled else { return -1 }
            panel.share.performClick(nil)
            return 0
        case 12:
            switch panel.shareState {
            case .idle: return 0
            case .active: return 1
            case .failed: return -2
            default: return 2
            }
        case 13: return lab.shared.frames
        case 14: return lab.shared.count
        case 15: return lab.shared.decoyFrames
        case 16: return panel.presentation.track == nil ? 0 : panel.presentation.isRendering ? 1 : 2
        case 17: lab.closeSource(); return 0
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
