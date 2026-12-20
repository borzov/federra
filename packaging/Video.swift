import AppKit
import AVKit

// The media panel owns the input pipe, including when Federra exits.
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 800, height: 500),
                      styleMask: [.titled, .closable, .resizable, .miniaturizable],
                      backing: .buffered, defer: false)
window.title = "Federra"
window.isReleasedWhenClosed = false
window.center()
let view = AVPlayerView()
view.controlsStyle = .floating
view.showsFullScreenToggleButton = true
let player = AVPlayer(url: URL(fileURLWithPath: CommandLine.arguments[1]))
view.player = player
window.contentView = view
let close = NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification,
                                                   object: window, queue: .main) { _ in
    NSApp.terminate(nil)
}
FileHandle.standardInput.readabilityHandler = { pipe in
    if pipe.availableData.isEmpty {
        pipe.readabilityHandler = nil
        DispatchQueue.main.async { NSApp.terminate(nil) }
    }
}
window.makeKeyAndOrderFront(nil)
app.activate(ignoringOtherApps: true)
player.play()
app.run()
