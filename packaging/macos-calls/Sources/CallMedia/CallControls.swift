import AppKit

extension NSView {
    func surface(_ color: NSColor, radius: CGFloat, border: CGFloat = 0) {
        wantsLayer = true
        layer?.backgroundColor = color.cgColor
        layer?.cornerRadius = radius
        layer?.masksToBounds = true
        layer?.borderWidth = border
        layer?.borderColor = NSColor.white.withAlphaComponent(0.22).cgColor
    }
}

final class CallButton: NSButton {
    enum Style { case plain, off, stop, hangup, round }
    private var style = Style.plain
    private var hovered = false
    private var hover: NSTrackingArea?

    func configure(_ symbol: String, _ caption: String, _ style: Style = .plain, label: String? = nil) {
        self.style = style
        isBordered = false
        title = caption
        toolTip = label ?? caption
        setAccessibilityLabel(toolTip)
        image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: style == .round ? 16 : 19, weight: .regular)
                .applying(.init(paletteColors: [style == .off ? .black : .white])))
        needsDisplay = true
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let hover { removeTrackingArea(hover) }
        let area = NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect],
                                  owner: self)
        addTrackingArea(area)
        hover = area
    }

    override func mouseEntered(with event: NSEvent) { hovered = true; needsDisplay = true }
    override func mouseExited(with event: NSEvent) { hovered = false; needsDisplay = true }

    override func draw(_ dirtyRect: NSRect) {
        let alpha: CGFloat = isEnabled ? 1 : 0.5
        if style == .round {
            NSColor(white: 0.14, alpha: 0.66).setFill()
            NSBezierPath(ovalIn: bounds).fill()
            NSColor.white.withAlphaComponent(0.18).setStroke()
            NSBezierPath(ovalIn: bounds.insetBy(dx: 0.5, dy: 0.5)).stroke()
        }
        if isEnabled && (hovered || isHighlighted) {
            NSColor.white.withAlphaComponent(isHighlighted ? 0.24 : 0.11).setFill()
            let r: CGFloat = style == .round ? bounds.midX : 16
            NSBezierPath(roundedRect: bounds, xRadius: r, yRadius: r).fill()
        }
        let center = NSPoint(x: bounds.midX, y: style == .round ? bounds.midY : isFlipped ? 20 : bounds.height - 20)
        if style == .off || style == .hangup || style == .stop {
            let color: NSColor = style == .off ? .white : style == .stop ? .systemBlue :
                NSColor(srgbRed: 0.96, green: 0.21, blue: 0.28, alpha: 1)
            color.withAlphaComponent(alpha).setFill()
            let w: CGFloat = style == .hangup ? 58 : 42
            NSBezierPath(roundedRect: NSRect(x: center.x - w/2, y: center.y - 15, width: w, height: 30),
                         xRadius: 15, yRadius: 15).fill()
        }
        if let icon = image {
            icon.draw(in: NSRect(x: center.x - icon.size.width/2, y: center.y - icon.size.height/2,
                                 width: icon.size.width, height: icon.size.height), from: .zero,
                      operation: .sourceOver, fraction: alpha, respectFlipped: true, hints: nil)
        }
        guard style != .round else { return }
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = .center
        paragraph.lineBreakMode = .byTruncatingTail
        let text = title as NSString
        let size: CGFloat = text.size(withAttributes: [.font: NSFont.systemFont(ofSize: 12, weight: .medium)]).width
        text.draw(in: NSRect(x: 0, y: isFlipped ? bounds.height - 18 : 2, width: bounds.width, height: 16),
                  withAttributes: [.font: NSFont.systemFont(ofSize: size > bounds.width ? 10 : 12, weight: .medium),
                                   .foregroundColor: NSColor.white.withAlphaComponent(alpha), .paragraphStyle: paragraph])
    }
}
