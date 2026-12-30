import AppKit

@MainActor
package final class CallWindow: NSObject, NSWindowDelegate {
    package struct Labels {
        let connecting, microphone, camera, share, end: String

        package init(connecting: String, microphone: String, camera: String, share: String, end: String) {
            self.connecting = connecting
            self.microphone = microphone
            self.camera = camera
            self.share = share
            self.end = end
        }
    }

    package enum Action: Equatable {
        case set(MediaTrack, Bool), end
    }

    package let window: NSWindow
    let microphone = NSButton(), camera = NSButton(), share = NSButton()
    let status = NSTextField(labelWithString: "")
    let duration = NSTextField(labelWithString: "")
    private let participants = NSTextField(labelWithString: "")
    private let attempt: UInt64
    private let send: (UInt64, Action) -> Void
    private var timer: Task<Void, Never>?
    private var closed = false
    private var active = false
    private var pending: MediaTrack?
    private var audioOn = false, videoOn = false

    package init(attempt: UInt64, title: String, labels: Labels, send: @escaping (UInt64, Action) -> Void) {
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
            if button !== share { button.action = #selector(pressed) }
            button.isEnabled = button === end
        }
        for (button, key) in [(microphone, "m"), (camera, "v")] {
            button.keyEquivalent = key.uppercased()
            button.keyEquivalentModifierMask = [.command, .shift]
        }
        status.textColor = .secondaryLabelColor
        let controls = NSStackView(views: [microphone, camera, share, end])
        controls.spacing = 12
        let stack = NSStackView(views: [name, participants, status, duration, controls])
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

    package func show(_ id: UInt64) {
        guard id == attempt, !closed else { return }
        if window.isMiniaturized { window.deminiaturize(nil) }
        window.makeKeyAndOrderFront(nil)
    }

    package func updateParticipants(_ id: UInt64, names: [String]) {
        guard id == attempt, !closed else { return }
        participants.stringValue = names.formatted()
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
        case .trackFailed(attempt, let track) where pending == track:
            pending = nil
        case .changed(attempt, let track, let enabled):
            let button = track == .microphone ? microphone : camera
            if track == .microphone { audioOn = enabled } else { videoOn = enabled }
            let icon = track == .microphone ? "mic" : "video"
            button.image = NSImage(systemSymbolName: icon + (enabled ? ".fill" : ".slash.fill"), accessibilityDescription: nil)
            button.setAccessibilityValue(enabled)
            if pending == track { pending = nil }
        case .ended(attempt), .failed(attempt):
            closed = true
            timer?.cancel()
            window.close()
            return
        default: return
        }
        microphone.isEnabled = active && pending == nil
        camera.isEnabled = active && pending == nil
    }

    @objc private func pressed(_ sender: NSButton) {
        guard !closed, sender.isEnabled else { return }
        if sender === microphone || sender === camera {
            let track: MediaTrack = sender === microphone ? .microphone : .camera
            pending = track
            microphone.isEnabled = false
            camera.isEnabled = false
            send(attempt, .set(track, track == .microphone ? !audioOn : !videoOn))
        } else {
            window.performClose(nil)
        }
    }

    package func windowWillClose(_ notification: Notification) {
        guard !closed else { return }
        closed = true
        timer?.cancel()
        send(attempt, .end)
    }
}
