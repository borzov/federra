#if DEBUG
import AppKit
import LiveKit

// Only the two-process loopback fixture calls this before any media command.
@_cdecl("federra_lab_init")
public func federra_lab_init() -> Int32 {
    guard Thread.isMainThread else { return -1 }
    do { try AudioManager.shared.setManualRenderingMode(true) } catch { return -1 }
    guard AudioManager.shared.isManualRenderingMode else { return -1 }
    MainActor.assumeIsolated { _ = NSApplication.shared }
    return 0
}

@_cdecl("federra_lab_window")
public func federra_lab_window(_ command: Int32) -> Int32 {
    guard !Thread.isMainThread else { return -1 }
    return DispatchQueue.main.sync {
        guard AudioManager.shared.isManualRenderingMode else { return -1 }
        guard let window = DesktopCall.current?.session.window?.window else { return 0 }
        if command == 1 { window.miniaturize(nil) }
        if command == 2 { window.performClose(nil) }
        if window.isMiniaturized { return 2 }
        return window.isVisible ? 1 : 0
    }
}
#endif
