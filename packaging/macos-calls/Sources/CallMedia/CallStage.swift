import AppKit
import LiveKit

@MainActor
final class CallTile: NSView {
    let video = VideoView()
    private let placeholder = NSTextField(labelWithString: "")
    private let pill = NSView()
    private let badge = NSTextField(labelWithString: "")
    private let pin = CallButton()
    let moveButton = NSButton()
    private var tracking: NSTrackingArea?
    private var pinned = false
    private var canPin = false
    private var over = false
    var move: (() -> Void)?
    var select: (() -> Void)?

    init() {
        super.init(frame: .zero)
        surface(NSColor(white: 0.18, alpha: 1), radius: 12)
        video.isHidden = true
        placeholder.alignment = .center
        placeholder.textColor = .white
        badge.textColor = .white
        badge.alignment = .center
        badge.lineBreakMode = .byTruncatingTail
        pin.target = self
        pin.action = #selector(toggle)
        moveButton.title = ""
        moveButton.isBordered = false
        moveButton.target = self
        moveButton.action = #selector(relocate)
        pill.addSubview(badge)
        for view in [video, placeholder, pill, pin, moveButton] { addSubview(view) }
    }

    required init?(coder: NSCoder) { fatalError() }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(rect: .zero, options: [.activeInActiveApp, .inVisibleRect, .mouseEnteredAndExited], owner: self)
        addTrackingArea(area)
        tracking = area
    }

    override func mouseEntered(with event: NSEvent) { over = true; updatePin() }
    override func mouseExited(with event: NSEvent) { over = false; updatePin() }
    @objc private func relocate() { move?() }
    @objc private func toggle() { select?() }

    private func updatePin() {
        pin.isHidden = !canPin || !(over || pinned || NSWorkspace.shared.isVoiceOverEnabled)
    }

    func place(_ rect: NSRect, name: String, labels: [String:String], grid: Bool = false,
               fit: Bool = false, speaking: Bool = false, pinned: Bool = false,
               muted: Bool = false, pinEnabled: Bool = false) {
        isHidden = false
        frame = rect
        let small = rect.width < 200
        let pip = move != nil
        layer?.cornerRadius = pip ? 14 : grid ? 12 : 0
        layer?.borderWidth = pip ? 1.5 : speaking ? 3 : 0
        let green = NSColor(srgbRed: 0.32, green: 0.87, blue: 0.67, alpha: 1)
        layer?.borderColor = (pip ? NSColor.white.withAlphaComponent(0.7) : green).cgColor
        video.frame = bounds
        video.layoutMode = fit ? .fit : .fill
        video.isHidden = video.track == nil
        video.setAccessibilityLabel(name)
        placeholder.isHidden = !video.isHidden
        if video.isHidden {
            placeholder.stringValue = String(name.split(separator: " ").prefix(2).compactMap(\.first)).uppercased()
            placeholder.font = .systemFont(ofSize: min(46, rect.height * 0.3), weight: .medium)
            placeholder.sizeToFit()
            placeholder.frame.origin = NSPoint(x: bounds.midX - placeholder.frame.width/2,
                                                y: bounds.midY - placeholder.frame.height/2)
        }
        pill.isHidden = !grid && !pip
        if !pill.isHidden {
            let text = NSMutableAttributedString()
            if speaking || muted {
                let symbol = speaking ? "waveform" : "mic.slash.fill"
                let icon = NSTextAttachment()
                icon.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
                    .withSymbolConfiguration(.init(paletteColors: [speaking ? green : .white]))
                text.append(NSAttributedString(attachment: icon))
                text.append(NSAttributedString(string: " "))
            }
            text.append(NSAttributedString(string: name))
            badge.attributedStringValue = text
            badge.alignment = .center
            badge.lineBreakMode = .byTruncatingTail
            badge.font = .systemFont(ofSize: small ? 12 : 13, weight: .semibold)
            let h: CGFloat = small ? 23 : 30, inset: CGFloat = small ? 7 : 13
            pill.surface(NSColor(srgbRed: 0.08, green: 0.12, blue: 0.19, alpha: 0.88), radius: h/2, border: 1)
            let width = min(max(0, bounds.width - inset*2), badge.intrinsicContentSize.width + 18)
            pill.frame = NSRect(x: inset, y: inset, width: width, height: h)
            let textHeight = badge.intrinsicContentSize.height
            badge.frame = NSRect(x: 3, y: (h - textHeight)/2, width: max(1, width - 6), height: textHeight)
            pill.isHidden = h + inset > rect.height
        }
        self.pinned = pinned
        canPin = pinEnabled
        if canPin {
            let action = pinned ? labels["unpin"] ?? "Unpin" : labels["pin"] ?? "Pin"
            pin.configure(pinned ? "pin.slash.fill" : "pin", "", .round, label: action + " · " + name)
            pin.frame = NSRect(x: rect.width - 42, y: rect.height - 42, width: 34, height: 34)
        }
        updatePin()
        moveButton.isHidden = !pip
        if pip {
            moveButton.frame = bounds
            moveButton.toolTip = labels["move"] ?? "Move self view"
            moveButton.setAccessibilityLabel(moveButton.toolTip)
        }
    }
}

final class CallStage: NSView {
    override var isFlipped: Bool { true }
    let local = CallTile()
    let screen = VideoView()
    private let backdrop = VideoView()
    private let blur = NSVisualEffectView()
    let expand = CallButton()
    private(set) var tiles = [String: CallTile]()
    private(set) var names = [String: String]()
    var group = false
    var muted = true
    var labels = [String: String]()
    private(set) var pinned: String?
    private(set) var expanded = false
    private(set) var left = false
    private(set) var speaker: String?
    private var featured: String?
    private var candidate: String?
    private var pendingSpeaker: Task<Void, Never>?
    var showing: Bool { screen.track != nil }
    var multi: Bool { group || names.count > 1 || showing }
    var video: Bool { showing || local.video.track != nil || tiles.values.contains { $0.video.track != nil } }
    var ids: [String] { names.keys.sorted() + [""] }

    init() {
        super.init(frame: .zero)
        backdrop.layoutMode = .fill
        blur.blendingMode = .withinWindow
        blur.material = .underWindowBackground
        blur.state = .active
        screen.layoutMode = .fit
        screen.surface(NSColor(white: 0.05, alpha: 1), radius: 11)
        expand.target = self
        expand.action = #selector(enlarge)
        for view in [screen, local, expand] { addSubview(view) }
        local.select = { [weak self] in self?.pin("") }
    }

    required init?(coder: NSCoder) { fatalError() }

    func roster(_ next: [String:String]) {
        names = next
        for id in tiles.keys where next[id] == nil {
            let removed = tiles.removeValue(forKey: id)
            removed?.video.track = nil
            removed?.removeFromSuperview()
        }
        for id in next.keys where tiles[id] == nil {
            let tile = CallTile()
            tile.select = { [weak self] in self?.pin(id) }
            tiles[id] = tile
            addSubview(tile, positioned: .below, relativeTo: local)
        }
        if let pinned, !ids.contains(pinned) || !multi { self.pinned = nil }
        if let candidate, !ids.contains(candidate) { speaking(nil) }
        if let speaker, !ids.contains(speaker) { self.speaker = nil }
        if let featured, !ids.contains(featured) { self.featured = nil }
    }

    func tracks(_ cameras: [String:VideoTrack], _ own: LocalVideoTrack?, _ shared: VideoTrack?) {
        if cameras.isEmpty && own == nil { backdrop.track = nil }
        if local.video.track !== own { local.video.track = own }
        for (id, tile) in tiles where tile.video.track !== cameras[id] { tile.video.track = cameras[id] }
        if screen.track !== shared {
            expanded = false
            screen.track = shared
        }
    }

    func speaking(_ id: String?) {
        guard candidate != id else { return }
        candidate = id
        pendingSpeaker?.cancel()
        pendingSpeaker = Task { [weak self] in
            do { try await Task.sleep(for: .milliseconds(380)) } catch { return }
            guard let self, speaker != id else { return }
            if let id, !ids.contains(id) { return }
            speaker = id
            if let id { featured = id }
            arrange()
        }
    }

    func pin(_ id: String) {
        guard multi, !showing, ids.contains(id) else { return }
        pinned = pinned == id ? nil : id
        arrange()
    }

    @objc func enlarge() {
        guard showing else { return }
        expanded.toggle()
        arrange()
    }

    func movePreview() {
        left.toggle()
        let x = left ? 16 : bounds.width - 164
        NSAnimationContext.runAnimationGroup { context in
            context.duration = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 0 : 0.21
            local.animator().setFrameOrigin(NSPoint(x: x, y: local.frame.minY))
        }
    }

    func arrange() {
        isHidden = !video
        screen.isHidden = !showing
        expand.isHidden = !showing
        local.move = nil
        local.isHidden = true
        for tile in tiles.values { tile.isHidden = true }
        let wide = video && multi && ids.count == 3 && pinned == nil && !showing
        if !wide {
            backdrop.track = nil
            backdrop.removeFromSuperview()
            blur.removeFromSuperview()
        }
        guard video else { return }
        func place(_ id: String, _ rect: NSRect, fit: Bool = false) {
            let tile = id.isEmpty ? local : tiles[id]
            if wide && fit, let tile {
                if backdrop.superview !== tile {
                    tile.addSubview(backdrop, positioned: .below, relativeTo: tile.video)
                    tile.addSubview(blur, positioned: .below, relativeTo: tile.video)
                }
                let track = NSWorkspace.shared.accessibilityDisplayShouldReduceTransparency ? nil : tile.video.track
                if backdrop.track !== track { backdrop.track = track }
                backdrop.frame = NSRect(origin: .zero, size: rect.size)
                blur.frame = backdrop.frame
                blur.isHidden = track == nil
            }
            tile?.place(rect, name: names[id] ?? labels["me"] ?? "You", labels: labels,
                        grid: multi, fit: fit, speaking: multi && !showing && speaker == id,
                        pinned: pinned == id, muted: id.isEmpty && muted, pinEnabled: multi && !showing)
        }
        if !multi {
            let remote = tiles.first { $0.value.video.track != nil }?.key
            if let remote { place(remote, bounds) }
            if local.video.track != nil {
                if remote == nil { place("", bounds) }
                else {
                    local.move = { [weak self] in self?.movePreview() }
                    place("", NSRect(x: left ? 16 : bounds.width - 164, y: bounds.height - 211, width: 148, height: 98))
                }
            }
            return
        }
        var order = ids
        var area = bounds
        if showing || pinned != nil {
            if !showing { order.removeAll { $0 == pinned } }
            let rail: CGFloat = expanded || order.isEmpty ? 0 : 164
            let main = NSRect(x: 0, y: 0, width: bounds.width - rail, height: bounds.height)
            if showing {
                screen.frame = main
                expand.frame = NSRect(x: main.maxX - 42, y: main.maxY - 42, width: 34, height: 34)
                expand.configure(expanded ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right",
                                 "", .round, label: expanded ? labels["collapse"] : labels["expand"])
            } else if let pinned { place(pinned, main, fit: true) }
            if rail == 0 { return }
            area.origin.x = main.maxX + 6
            area.size.width = rail - 6
        } else if order.count == 3 {
            let first = order.remove(at: order.firstIndex(of: featured ?? order[0]) ?? 0)
            let height = floor((bounds.height - 6) * 5 / 9)
            place(first, NSRect(x: 0, y: 0, width: bounds.width, height: height), fit: true)
            area.origin.y = height + 6
            area.size.height -= height + 6
        }
        let cols = showing || pinned != nil ? 1 : Int(ceil(sqrt(Double(order.count))))
        let rows = (order.count + cols - 1) / cols
        let w = (area.width + 6) / CGFloat(cols), h = (area.height + 6) / CGFloat(rows)
        for (i, id) in order.enumerated() {
            place(id, NSRect(x: area.minX + CGFloat(i % cols) * w, y: area.minY + CGFloat(i / cols) * h,
                             width: max(1, w - 6), height: max(1, h - 6)).integral)
        }
    }
}
