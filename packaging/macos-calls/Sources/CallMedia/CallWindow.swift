import AppKit
import AVFoundation
import LiveKit

@MainActor
package final class CallWindow: NSObject, NSWindowDelegate {
    package struct Labels {
        let connecting, microphone, camera, share, end, devices, output, system: String
        let stopShare, shareFailed, cancel: String

        package init(connecting: String, microphone: String, camera: String, share: String, end: String,
                     devices: String = "Devices", output: String = "Speaker", system: String = "System default",
                     stopShare: String = "Stop sharing", shareFailed: String = "Cannot share", cancel: String = "Cancel") {
            self.stopShare = stopShare
            self.shareFailed = shareFailed
            self.cancel = cancel
            self.devices = devices
            self.output = output
            self.system = system
            self.connecting = connecting
            self.microphone = microphone
            self.camera = camera
            self.share = share
            self.end = end
        }
    }

    package enum Action: Equatable {
        case set(MediaTrack, Bool), share, end
    }

    package let window: NSWindow
    private let stage = NSView(frame: NSRect(x: 0, y: 0, width: 608, height: 342))
    let peer = VideoView(), preview = VideoView(), presentation = VideoView()
    private(set) var additional = [VideoView]()
    let labels: Labels
    enum ShareState { case idle, choosing, active, stopping, failed }
    private(set) var shareState = ShareState.idle
    let devices: Devices
    let microphone = NSButton(), camera = NSButton(), share = NSButton()
    let status = NSTextField(labelWithString: "")
    let duration = NSTextField(labelWithString: "")
    let participants = NSTextField(labelWithString: "")
    private let attempt: UInt64
    private let send: (UInt64, Action) -> Void
    private var timer: Task<Void, Never>?
    private var closed = false
    private var active = false
    private var pending = Set<MediaTrack>()
    private var audioOn = false
    private(set) var videoOn = false

    package init(attempt: UInt64, title: String, labels: Labels,
                 selectCamera: @escaping (AVCaptureDevice) -> Void = { _ in },
                 send: @escaping (UInt64, Action) -> Void) {
        devices = Devices(labels, selectCamera: selectCamera)
        self.labels = labels
        self.attempt = attempt
        self.send = send
        window = NSWindow(contentRect: NSMakeRect(0, 0, 448, 290), styleMask: [.titled, .closable, .miniaturizable],
                          backing: .buffered, defer: false)
        super.init()
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.title = title
        window.center()
        let name = NSTextField(labelWithString: title)
        name.font = .systemFont(ofSize: 24, weight: .semibold)
        for field in [name, participants] {
            field.alignment = .center
            field.lineBreakMode = .byTruncatingTail
            field.widthAnchor.constraint(equalToConstant: 392).isActive = true
        }
        participants.textColor = .secondaryLabelColor
        duration.font = .monospacedDigitSystemFont(ofSize: 15, weight: .medium)
        duration.stringValue = labels.connecting
        let end = NSButton()
        end.bezelColor = .systemRed
        for (button, label, symbol) in [(microphone, labels.microphone, "mic.slash.fill"),
                                        (camera, labels.camera, "video.slash.fill"),
                                        (share, labels.share, "rectangle.on.rectangle"),
                                        (end, labels.end, "phone.down.fill")] {
            button.title = ""
            button.bezelStyle = .rounded
            button.controlSize = .large
            button.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            button.toolTip = label
            button.setAccessibilityLabel(label)
            button.widthAnchor.constraint(equalToConstant: 64).isActive = true
            button.target = self
            button.action = #selector(pressed)
            button.isEnabled = button === end
        }
        for (button, key) in [(microphone, "m"), (camera, "v")] {
            button.keyEquivalent = key.uppercased()
            button.keyEquivalentModifierMask = [.command, .shift]
        }
        status.textColor = .secondaryLabelColor
        stage.wantsLayer = true
        stage.layer?.backgroundColor = NSColor.black.cgColor
        stage.layer?.cornerRadius = 12
        stage.layer?.masksToBounds = true
        stage.widthAnchor.constraint(equalToConstant: 608).isActive = true
        stage.heightAnchor.constraint(equalToConstant: 342).isActive = true
        stage.isHidden = true
        for view in [presentation, peer, preview] {
            view.layoutMode = .fit
            view.isHidden = true
            stage.addSubview(view)
        }
        preview.setAccessibilityLabel(labels.camera)
        peer.setAccessibilityLabel(title)
        presentation.setAccessibilityLabel(labels.share)
        let controls = NSStackView(views: [microphone, camera, share, devices.button, end])
        controls.spacing = 12
        let stack = NSStackView(views: [name, participants, stage, status, duration, controls])
        stack.orientation = .vertical
        stack.alignment = .centerX
        stack.spacing = 10
        stack.setCustomSpacing(36, after: duration)
        stack.translatesAutoresizingMaskIntoConstraints = false
        let content = window.contentView!
        content.addSubview(stack)
        stack.centerXAnchor.constraint(equalTo: content.centerXAnchor).isActive = true
        stack.centerYAnchor.constraint(equalTo: content.centerYAnchor).isActive = true
    }

    deinit { timer?.cancel() }

    func video(remote: VideoTrack?, local: LocalVideoTrack?, shared: VideoTrack? = nil, others: [VideoTrack] = []) {
        guard !closed else { return }
        let visible = remote != nil || local != nil || shared != nil
        if stage.isHidden == visible {
            stage.isHidden = !visible
            let size = visible ? NSSize(width: 640, height: 600) : NSSize(width: 448, height: 290)
            var frame = window.frameRect(forContentRect: NSRect(origin: .zero, size: size))
            frame.origin = NSPoint(x: window.frame.midX - frame.width / 2, y: window.frame.midY - frame.height / 2)
            window.setFrame(window.constrainFrameRect(frame, to: window.screen), display: true)
        }
        let sidebar = shared != nil && (remote != nil || local != nil)
        presentation.frame = sidebar ? NSRect(x: 0, y: 0, width: 464, height: 342) : stage.bounds
        peer.frame = sidebar ? NSRect(x: 472, y: 175, width: 136, height: 160) : stage.bounds
        if sidebar {
            preview.frame = NSRect(x: 472, y: 7, width: 136, height: 160)
        } else {
            preview.frame = remote == nil ? stage.bounds : NSRect(x: 448, y: 12, width: 148, height: 84)
        }
        while additional.count > others.count {
            let view = additional.removeLast()
            view.track = nil
            view.removeFromSuperview()
        }
        while additional.count < others.count {
            let view = VideoView()
            view.layoutMode = .fit
            view.setAccessibilityLabel(labels.camera)
            stage.addSubview(view)
            additional.append(view)
        }
        for (view, track) in zip(additional, others) where view.track !== track { view.track = track }
        if !others.isEmpty {
            let tiles = [peer] + additional + (local == nil ? [] : [preview])
            let columns = sidebar ? 1 : Int(ceil(sqrt(Double(tiles.count))))
            let rows = (tiles.count + columns - 1) / columns
            let width = sidebar ? 136 : stage.bounds.width / CGFloat(columns)
            let height = stage.bounds.height / CGFloat(rows)
            for (i, tile) in tiles.enumerated() {
                let x = sidebar ? 472 : CGFloat(i % columns) * width
                let y = CGFloat(rows - 1 - i / columns) * height
                tile.frame = NSRect(x: x, y: y, width: width, height: height).insetBy(dx: 2, dy: 2)
            }
        }
        if presentation.track !== shared { presentation.track = shared }
        presentation.isHidden = shared == nil
        if peer.track !== remote { peer.track = remote }
        if preview.track !== local { preview.track = local }
        peer.isHidden = remote == nil
        preview.isHidden = local == nil
        devices.updateCamera(local?.capturer as? CameraCapturer)
    }

    private func clearMedia() {
        for view in additional { view.track = nil }
        presentation.track = nil
        peer.track = nil
        preview.track = nil
        devices.stop()
        timer?.cancel()
        closed = true
        share.isEnabled = false
    }

    package func show(_ id: UInt64) {
        guard id == attempt, !closed else { return }
        if window.isMiniaturized { window.deminiaturize(nil) }
        window.makeKeyAndOrderFront(nil)
    }

    package func updateParticipants(_ id: UInt64, names: [String]) {
        guard id == attempt, !closed else { return }
        participants.stringValue = names.formatted()
        participants.toolTip = names.joined(separator: "\n")
    }

    package func receive(_ event: MediaEvent) {
        guard !closed else { return }
        switch event {
        case .activated(attempt, _) where timer == nil:
            active = true
            let start = ContinuousClock.now
            duration.stringValue = "00:00"
            timer = Task { [weak self] in
                while !Task.isCancelled {
                    do { try await Task.sleep(for: .seconds(1)) } catch { return }
                    let elapsed = start.duration(to: .now).components.seconds
                    self?.duration.stringValue = String(format: "%02lld:%02lld", elapsed / 60, elapsed % 60)
                }
            }
        case .trackFailed(attempt, let track):
            pending.remove(track)
        case .changed(attempt, let track, let enabled):
            let button = track == .microphone ? microphone : camera
            if track == .microphone { audioOn = enabled } else { videoOn = enabled }
            let icon = track == .microphone ? "mic" : "video"
            button.image = NSImage(systemSymbolName: icon + (enabled ? ".fill" : ".slash.fill"), accessibilityDescription: nil)
            button.setAccessibilityValue(enabled)
            pending.remove(track)
        case .ended(attempt), .failed(attempt):
            clearMedia()
            window.close()
            return
        default: return
        }
        updateControls()
    }

    func busy(_ track: MediaTrack, _ value: Bool) {
        if value { pending.insert(track) } else { pending.remove(track) }
        updateControls()
    }

    func sharing(_ state: ShareState) {
        guard !closed else { return }
        shareState = state
        let running = state == .active
        let label = running ? labels.stopShare : state == .choosing ? labels.cancel : labels.share
        share.toolTip = label
        share.setAccessibilityLabel(label)
        share.setAccessibilityValue(running)
        share.bezelColor = running ? .systemBlue : nil
        share.image = NSImage(systemSymbolName: running ? "stop.fill" : "rectangle.on.rectangle",
                              accessibilityDescription: nil)
        if state == .failed { status.stringValue = labels.shareFailed }
        else if status.stringValue == labels.shareFailed { status.stringValue = "" }
        updateControls()
    }

    private func updateControls() {
        share.isEnabled = active && shareState != .stopping
        microphone.isEnabled = active && !pending.contains(.microphone)
        camera.isEnabled = active && pending.isEmpty
    }

    @objc private func pressed(_ sender: NSButton) {
        guard !closed, sender.isEnabled else { return }
        if sender === share {
            send(attempt, .share)
        } else if sender === microphone || sender === camera {
            let track: MediaTrack = sender === microphone ? .microphone : .camera
            busy(track, true)
            send(attempt, .set(track, track == .microphone ? !audioOn : !videoOn))
        } else {
            window.performClose(nil)
        }
    }

    package func windowWillClose(_ notification: Notification) {
        guard !closed else { return }
        clearMedia()
        send(attempt, .end)
    }
}
