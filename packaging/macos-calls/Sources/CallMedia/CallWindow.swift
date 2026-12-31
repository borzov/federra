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
    let stage = CallStage()
    var remoteViews: [VideoView] { stage.tiles.values.map(\.video).filter { $0.track != nil } }
    var preview: VideoView { stage.local.video }
    var presentation: VideoView { stage.screen }
    let labels: Labels
    enum ShareState { case idle, choosing, active, stopping, failed }
    private(set) var shareState = ShareState.idle
    let devices: Devices
    let microphone = CallButton(), camera = CallButton(), share = CallButton(), end = CallButton()
    let info = CallButton(), chat = CallButton()
    let duration = NSTextField(labelWithString: "")
    let status = NSTextField(labelWithString: "")
    let noticeAction = NSButton()
    var openChat: (() -> Void)?
    var sharingChanged: ((Bool) -> Void)?
    var remoteVideoChanged: ((Bool) -> Void)?
    private var remoteVideo = false
    private let strip = NSView(), divider = NSView(), notice = NSView(), shade = NSView()
    private let name = NSTextField(labelWithString: "")
    private let prefix = NSTextField(labelWithString: "")
    private let lock = NSImageView()
    private let background = CAGradientLayer()
    private let avatar = NSView(), initials = NSTextField(labelWithString: "")
    private var presenter: String?
    private var source: String?
    private var recovery: String?
    private var focus: [String:String] { stage.labels }
    private static let compact = NSSize(width: 482, height: 414)
    private var preferred = CallWindow.compact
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
        window = NSWindow(contentRect: NSRect(origin: .zero, size: Self.compact),
                          styleMask: [.titled, .closable, .miniaturizable, .fullSizeContentView, .resizable],
                          backing: .buffered, defer: false)
        super.init()
        window.isReleasedWhenClosed = false
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.appearance = NSAppearance(named: .darkAqua)
        window.title = title
        window.minSize = Self.compact
        window.isMovableByWindowBackground = true
        window.center()
        let root = window.contentView!
        root.wantsLayer = true
        background.colors = [NSColor(srgbRed: 0.24, green: 0.32, blue: 0.43, alpha: 1).cgColor,
                             NSColor(srgbRed: 0.15, green: 0.16, blue: 0.21, alpha: 1).cgColor]
        background.frame = root.bounds
        background.autoresizingMask = [.layerWidthSizable, .layerHeightSizable]
        root.layer?.addSublayer(background)
        stage.surface(NSColor(srgbRed: 0.09, green: 0.11, blue: 0.14, alpha: 1), radius: 0)
        let fade = CAGradientLayer()
        fade.colors = [NSColor.clear.cgColor, NSColor.black.withAlphaComponent(0.74).cgColor]
        shade.layer = fade
        shade.wantsLayer = true
        for view in [stage, shade, avatar, name, prefix, lock, duration, info, chat, strip, notice] {
            root.addSubview(view)
        }
        name.stringValue = title
        name.toolTip = title
        for field in [name, prefix, duration, initials, status] {
            field.textColor = .white
            field.alignment = .center
            field.lineBreakMode = .byTruncatingTail
            field.maximumNumberOfLines = 1
        }
        duration.stringValue = labels.connecting
        lock.image = NSImage(systemSymbolName: "lock", accessibilityDescription: nil)
        lock.contentTintColor = .white
        prefix.font = .systemFont(ofSize: 13)
        avatar.surface(.white.withAlphaComponent(0.19), radius: 57.5, border: 5)
        avatar.addSubview(initials)
        initials.stringValue = String(title.split(separator: " ").prefix(2).compactMap(\.first)).uppercased()
        initials.font = .systemFont(ofSize: 39, weight: .medium)
        initials.frame = NSRect(x: 6, y: 32, width: 103, height: 50)
        let opaque = NSWorkspace.shared.accessibilityDisplayShouldReduceTransparency
        strip.surface(NSColor(srgbRed: 0.067, green: 0.09, blue: 0.14, alpha: opaque ? 1 : 0.9),
                      radius: 38.5, border: 1)
        divider.surface(.white.withAlphaComponent(0.22), radius: 0)
        for view in [microphone, camera, share, devices.button, end, divider] { strip.addSubview(view) }
        for button in [microphone, camera, share, end, info, chat, noticeAction] {
            button.target = self
            button.action = #selector(pressed)
        }
        for (button, key) in [(microphone, "M"), (camera, "V")] {
            button.keyEquivalent = key
            button.keyEquivalentModifierMask = [.command, .shift]
        }
        notice.addSubview(status)
        notice.addSubview(noticeAction)
        noticeAction.bezelStyle = .rounded
        noticeAction.controlSize = .small
        window.delegate = self
        configure(group: false, focus: [:], portrait: nil)
    }

    deinit { timer?.cancel() }

    func configure(group: Bool, focus: [String:String], portrait: String?) {
        stage.group = group
        stage.labels = focus
        if !group, let portrait, let data = Data(base64Encoded: portrait), let image = NSImage(data: data) {
            let photo = NSImageView(image: image)
            let scale = 105 / min(image.size.width, image.size.height)
            let size = NSSize(width: image.size.width * scale, height: image.size.height * scale)
            photo.imageScaling = .scaleAxesIndependently
            photo.frame = NSRect(x: (115 - size.width)/2, y: (115 - size.height)/2, width: size.width, height: size.height)
            avatar.addSubview(photo)
            initials.isHidden = true
            if let ci = CIImage(data: data) {
                let blurred = ci.clampedToExtent().applyingGaussianBlur(sigma: ci.extent.width * 0.11)
                background.contents = CIContext().createCGImage(blurred, from: ci.extent)
                background.contentsGravity = .resizeAspectFill
                background.opacity = 0.49
            }
        }
        chat.configure("message", "", .round, label: focus["chat"] ?? "Chat")
        end.configure("phone.down.fill", focus["end"] ?? labels.end, .hangup, label: labels.end)
        presentation.setAccessibilityLabel(labels.share)
        updateControls()
        refresh()
    }

    package func updateParticipants(_ id: UInt64, names: [String:String]) {
        guard id == attempt, !closed else { return }
        stage.roster(names)
        refresh()
    }

    func video(cameras: [String:VideoTrack], local: LocalVideoTrack?, shared: VideoTrack? = nil, presenter: String? = nil) {
        guard !closed else { return }
        self.presenter = presenter
        stage.tracks(cameras, local, shared)
        devices.updateCamera(local?.capturer as? CameraCapturer)
        refresh()
    }

    private func refresh() {
        let hasRemoteVideo = stage.showing || !remoteViews.isEmpty
        if hasRemoteVideo != remoteVideo {
            remoteVideo = hasRemoteVideo
            remoteVideoChanged?(remoteVideo)
        }
        let group = stage.group || stage.names.count > 1
        info.configure(group ? "person.2" : "info.circle", "", .round,
                       label: group ? focus["people"] ?? "Participants" : focus["info"] ?? "Info")
        let next = stage.video ? NSSize(width: 694, height: stage.multi ? 566 : 522) : Self.compact
        if preferred != next {
            let old = preferred
            preferred = next
            if window.frame.size == old, !window.styleMask.contains(.fullScreen), !window.inLiveResize {
                let rect = NSRect(x: window.frame.midX - next.width/2, y: window.frame.midY - next.height/2,
                                  width: next.width, height: next.height)
                window.setFrame(window.constrainFrameRect(rect, to: window.screen), display: true)
            }
        }
        layout()
    }

    package func windowDidResize(_ notification: Notification) { layout() }

    private func layout() {
        guard let root = window.contentView, !closed else { return }
        let w = root.bounds.width, h = root.bounds.height
        let video = stage.video, grid = video && stage.multi
        background.isHidden = video
        window.backgroundColor = grid ? NSColor(srgbRed: 0.09, green: 0.11, blue: 0.14, alpha: 1) : .black
        let gap: CGFloat = grid && (source != nil || recovery != nil || shareState == .failed) ? 44 : 0
        stage.frame = grid ? NSRect(x: 10, y: 109, width: w - 20, height: h - 174 - gap) : root.bounds
        stage.arrange()
        shade.isHidden = grid || !video
        shade.frame = NSRect(x: 0, y: h - 100, width: w, height: 100)
        let mid = h / 2
        avatar.isHidden = video
        avatar.frame = NSRect(x: w/2 - 57.5, y: mid + 16, width: 115, height: 115)
        let top = h - (grid ? 33 : 38)
        chat.frame = NSRect(x: w - 54, y: top - 17, width: 34, height: 34)
        info.frame = chat.frame.offsetBy(dx: -38, dy: 0)
        name.font = .systemFont(ofSize: video ? 18 : 23, weight: .semibold)
        let inset: CGFloat = video ? 98 : 16
        name.frame = NSRect(x: inset, y: video ? top - 2 : mid - 29, width: w - inset*2, height: video ? 23 : 30)
        let y = video ? top - 20 : mid - 60
        duration.font = .monospacedDigitSystemFont(ofSize: video ? 13 : 15, weight: .regular)
        let count = stage.group || stage.names.count > 1
        lock.isHidden = video && (count || stage.showing)
        let sharing = presenter.flatMap { stage.names[$0] }
        prefix.stringValue = stage.showing ? (sharing.map { $0 + " " + (focus["showing"] ?? "is presenting") }
            ?? labels.share) + "  ·" : count ? "\(stage.names.count + 1) " + (focus["count"] ?? "in call") + "  ·" : ""
        let width = min(200, max(54, duration.intrinsicContentSize.width + 10))
        let text = prefix.stringValue.isEmpty ? 0 : min(w - 216 - width, prefix.intrinsicContentSize.width + 6)
        let x = (w - text - width - (lock.isHidden ? 0 : 17)) / 2
        lock.frame = NSRect(x: x, y: y + 2, width: 13, height: 17)
        prefix.frame = NSRect(x: x + (lock.isHidden ? 0 : 17), y: y, width: text, height: 18)
        duration.frame = NSRect(x: prefix.frame.maxX, y: y, width: width, height: 19)
        let bar: CGFloat = min(w - 48, 468)
        strip.frame = NSRect(x: (w-bar)/2, y: video && grid ? 12 : 18, width: bar, height: 77)
        let step = (bar - 120)/4
        for (i, button) in [microphone, camera, share, devices.button].enumerated() {
            button.frame = NSRect(x: 10 + CGFloat(i)*step, y: 8, width: step, height: 61)
        }
        divider.frame = NSRect(x: bar - 104, y: 20, width: 1, height: 37)
        end.frame = NSRect(x: bar - 97, y: 8, width: 87, height: 61)
        layoutNotice()
    }

    func reconnecting(_ text: String?) {
        recovery = text
        layout()
    }

    private func layoutNotice() {
        let running = source != nil
        let retry = shareState == .failed && recovery == nil
        status.stringValue = recovery ?? (source.map { $0.isEmpty ? focus["share"] ?? labels.share : (focus["sharing"] ?? "Sharing") + " " + $0 }
            ?? (retry ? labels.shareFailed : ""))
        notice.isHidden = status.stringValue.isEmpty
        status.toolTip = nil
        guard !notice.isHidden else { return }
        status.toolTip = status.stringValue
        noticeAction.title = retry ? focus["retry"] ?? "Retry" : focus["finish"] ?? labels.stopShare
        noticeAction.isHidden = !retry && !running
        noticeAction.isEnabled = share.isEnabled
        let action = noticeAction.isHidden ? 0 : noticeAction.intrinsicContentSize.width + 12
        let w = window.contentView!.bounds.width
        let width = min(w - 24, status.intrinsicContentSize.width + 30 + action)
        notice.surface(running ? .systemBlue : NSColor(white: 0.15, alpha: 0.96), radius: 18, border: 1)
        let y = stage.video ? stage.frame.maxY + (stage.multi ? 4 : -106) : strip.frame.maxY + 6
        notice.frame = NSRect(x: (w-width)/2, y: y, width: width, height: 36)
        status.frame = NSRect(x: 12, y: 9, width: width - action - 24, height: 18)
        noticeAction.frame = NSRect(x: width - action - 6, y: 6, width: action, height: 24)
    }

    private func showRoster() {
        let menu = NSMenu()
        for id in stage.ids {
            let who = stage.names[id] ?? focus["me"] ?? "You"
            var detail = id
            if let split = id.lastIndex(of: ":") {
                detail = id[..<split] + " · " + id[id.index(after: split)...]
            }
            if !detail.isEmpty { detail = "   " + detail }
            let item = NSMenuItem(title: who + detail, action: nil, keyEquivalent: "")
            item.image = NSImage(systemSymbolName: "person.crop.circle", accessibilityDescription: nil)
            if stage.multi && !stage.showing && stage.video {
                item.target = self
                item.action = #selector(selectPerson)
                item.representedObject = id
                let pinned = stage.pinned == id
                item.title += "   " + (pinned ? focus["unpin"] ?? "Unpin" : focus["pin"] ?? "Pin")
                item.image = NSImage(systemSymbolName: pinned ? "pin.fill" : "pin", accessibilityDescription: nil)
            }
            menu.addItem(item)
        }
        menu.popUp(positioning: nil, at: .zero, in: info)
    }

    @objc private func selectPerson(_ sender: NSMenuItem) {
        if let id = sender.representedObject as? String { stage.pin(id) }
    }

    private func clearMedia() {
        stage.tracks([:], nil, nil)
        stage.roster([:])
        source = nil
        status.stringValue = ""
        status.toolTip = nil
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
    package func receive(_ event: MediaEvent) {
        guard !closed else { return }
        switch event {
        case .activated(attempt, _) where timer == nil:
            active = true
            let start = ContinuousClock.now
            duration.stringValue = "00:00"
            layout()
            timer = Task { [weak self] in
                while !Task.isCancelled {
                    do { try await Task.sleep(for: .seconds(1)) } catch { return }
                    let elapsed = start.duration(to: .now).components.seconds
                    self?.duration.stringValue = String(format: "%02lld:%02lld", elapsed / 60, elapsed % 60)
                    if elapsed == 6000 { self?.layout() }
                }
            }
        case .trackFailed(attempt, let track):
            pending.remove(track)
        case .changed(attempt, let track, let enabled):
            let button = track == .microphone ? microphone : camera
            if track == .microphone { audioOn = enabled } else { videoOn = enabled }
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

    func sharing(_ state: ShareState, title: String? = nil) {
        guard !closed else { return }
        let wasSharing = source != nil
        shareState = state
        if state == .active { source = title ?? "" }
        if state == .idle || state == .failed { source = nil }
        updateControls()
        layout()
        if wasSharing != (source != nil) { sharingChanged?(source != nil) }
    }

    private func updateControls() {
        let running = source != nil
        let caption = running ? focus["stop"] ?? labels.stopShare :
            shareState == .choosing ? labels.cancel : focus["share"] ?? labels.share
        share.configure(running ? "stop.fill" : "rectangle.on.rectangle", caption, running ? .stop : .plain,
                        label: running ? labels.stopShare : shareState == .choosing ? labels.cancel : labels.share)
        share.setAccessibilityValue(running)
        microphone.configure(audioOn ? "mic" : "mic.slash", audioOn ? labels.microphone : focus["muted"] ?? labels.microphone,
                             audioOn ? .plain : .off, label: labels.microphone)
        camera.configure(videoOn ? "video" : "video.slash", labels.camera, videoOn ? .plain : .off)
        if stage.muted == audioOn {
            stage.muted = !audioOn
            stage.arrange()
        }
        share.isEnabled = active && shareState != .stopping
        microphone.isEnabled = active && !pending.contains(.microphone)
        camera.isEnabled = active && pending.isEmpty
        layoutNotice()
    }

    @objc private func pressed(_ sender: NSButton) {
        guard !closed, sender.isEnabled else { return }
        if sender === chat {
            openChat?()
        } else if sender === info {
            showRoster()
        } else if sender === share || sender === noticeAction {
            guard share.isEnabled else { return }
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
