import AppKit
import LiveKit
import ScreenCaptureKit

// One explicit choice, stream and publication. Never reuse a filter after stopping.
@MainActor
final class WindowShare: NSObject, SCStreamOutput, SCStreamDelegate {
    private let panel: CallWindow
    private let participant: LocalParticipant
    private let finished: (Bool) -> Void
    private var observing = false
    private var selected = false
    private var sheet: NSWindow?
    private var work: Task<Void, Never>?
    private var cleanup: Task<Void, Never>?
    private var stream: SCStream?
    var capturing: Bool { stream != nil }
    private var track: LocalVideoTrack?
    private var publication: LocalTrackPublication?
    private var lastFrame: CVPixelBuffer?
    private var suspension: Task<Void, Never>?
    private var repeatFrame: Task<Void, Never>?

    init(panel: CallWindow, participant: LocalParticipant, finished: @escaping (Bool) -> Void) {
        self.panel = panel
        self.participant = participant
        self.finished = finished
        super.init()
        panel.sharing(.choosing)
    }

    @available(macOS 14, *)
    static func pickerConfiguration(excluding window: Int) -> SCContentSharingPickerConfiguration {
        var config = SCContentSharingPickerConfiguration()
        config.allowedPickerModes = .singleWindow
        config.allowsChangingSelectedContent = false
        config.excludedWindowIDs = [window]
        return config
    }

    func choose() {
        guard cleanup == nil else { return }
        if #available(macOS 14, *) {
            let picker = SCContentSharingPicker.shared
            picker.defaultConfiguration = Self.pickerConfiguration(excluding: panel.window.windowNumber)
            picker.maximumStreamCount = 1
            observing = true
            picker.add(self)
            picker.isActive = true
            picker.present(using: .window)
        } else {
            work = Task {
                do {
                    let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
                    guard !Task.isCancelled else { return }
                    presentWindows(content.windows)
                } catch { stop(failed: true) }
            }
        }
    }

    func selectWindow(_ selected: SCWindow, in windows: [SCWindow]) {
        guard cleanup == nil else { return }
        guard let current = windows.first(where: {
            $0.isOnScreen && $0.windowID == selected.windowID &&
            $0.owningApplication?.processID == selected.owningApplication?.processID
        }) else { return stop(failed: true) }
        select(SCContentFilter(desktopIndependentWindow: current), size: current.frame.size, title: current.title)
    }

    private func presentWindows(_ windows: [SCWindow]) {
        let sources = windows.filter {
            $0.windowLayer == 0 && $0.owningApplication != nil && !$0.frame.isEmpty &&
            Int($0.windowID) != panel.window.windowNumber && $0.title?.isEmpty == false
        }
        guard !sources.isEmpty else { return stop(failed: true) }
        let alert = NSAlert()
        alert.messageText = panel.labels.share
        let menu = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 320, height: 28))
        menu.addItem(withTitle: panel.labels.share + "…")
        for (index, source) in sources.enumerated() {
            menu.addItem(withTitle: "\(index + 1). \(source.owningApplication?.applicationName ?? "") — \(source.title ?? "")")
        }
        alert.accessoryView = menu
        alert.addButton(withTitle: panel.labels.share)
        alert.addButton(withTitle: panel.labels.cancel)
        sheet = alert.window
        alert.beginSheetModal(for: panel.window) { [weak self] reply in
            guard let self, cleanup == nil else { return }
            sheet = nil
            let index = menu.indexOfSelectedItem - 1
            guard reply == .alertFirstButtonReturn, sources.indices.contains(index) else { return stop() }
            let selected = sources[index]
            work = Task {
                do {
                    let current = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
                    self.selectWindow(selected, in: current.windows)
                } catch { self.stop(failed: true) }
            }
        }
    }

    static func configuration(size: CGSize) -> SCStreamConfiguration {
        let config = SCStreamConfiguration()
        let scale = min(2, 1440 / max(size.width, size.height))
        config.width = max(2, Int(size.width * scale) / 2 * 2)
        config.height = max(2, Int(size.height * scale) / 2 * 2)
        config.scalesToFit = true
        config.queueDepth = 3
        config.minimumFrameInterval = CMTime(value: 1, timescale: 15)
        config.pixelFormat = kCVPixelFormatType_32BGRA
        config.capturesAudio = false
        config.showsCursor = false
        if #available(macOS 14, *) {
            config.ignoreShadowsSingleWindow = true
            config.preservesAspectRatio = true
        }
        if #available(macOS 14.2, *) { config.includeChildWindows = false }
        return config
    }

    func select(_ filter: SCContentFilter, size: CGSize, title: String? = nil) {
        guard cleanup == nil, !selected else { return }
        selected = true
        guard size.width > 0, size.height > 0, size.width.isFinite, size.height.isFinite else {
            return stop(failed: true)
        }
        if #available(macOS 14, *), filter.style != .window { return stop(failed: true) }
        if #available(macOS 15.2, *), filter.includedWindows.count != 1 { return stop(failed: true) }
        work = Task {
            do {
                try Task.checkCancellation()
                let video = await LocalVideoTrack.createBufferTrack(source: .screenShareVideo)
                try Task.checkCancellation()
                track = video
                let source = SCStream(filter: filter, configuration: Self.configuration(size: size), delegate: self)
                stream = source
                try source.addStreamOutput(self, type: .screen, sampleHandlerQueue: .main)
                try await source.startCapture()
                if Task.isCancelled {
                    try? await source.stopCapture()
                    return
                }
                // A static window may send just one frame, before WebRTC starts the track.
                repeatFrame = Task {
                    while !Task.isCancelled {
                        try? await Task.sleep(for: .milliseconds(500))
                        if let lastFrame { send(lastFrame) }
                    }
                }
                let published = try await participant.publish(videoTrack: video)
                publication = published
                try Task.checkCancellation()
                guard participant.localVideoTracks.contains(where: { $0 === published }) else {
                    return stop(failed: true)
                }
                panel.sharing(.active, title: title)
            } catch { stop(failed: true) }
        }
    }

    private func send(_ frame: CVPixelBuffer) {
        guard cleanup == nil else { return }
        #if DEBUG && CallLab
        if holdFrames { return }
        #endif
        (track?.capturer as? BufferCapturer)?.capture(frame)
    }

    nonisolated func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer,
                            of type: SCStreamOutputType) {
        guard type == .screen, sampleBuffer.isValid,
              let info = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false)
                as? [[SCStreamFrameInfo: Any]], let raw = info.first?[.status] as? Int,
              let status = SCFrameStatus(rawValue: raw) else { return }
        MainActor.assumeIsolated {
            guard self.stream === stream, cleanup == nil else { return }
            switch status {
            case .complete:
                suspension?.cancel()
                suspension = nil
                guard let frame = sampleBuffer.imageBuffer else { return }
                lastFrame = frame
                send(frame)
            case .suspended:
                // Closing a window can end with suspension alone. Brief suspensions also occur on startup.
                lastFrame = nil
                if suspension == nil {
                    suspension = Task {
                        do { try await Task.sleep(for: .milliseconds(700)) } catch { return }
                        stop()
                    }
                }
            case .blank, .stopped: stop()
            default: break
            }
        }
    }

    nonisolated func stream(_ stream: SCStream, didStopWithError error: Error) {
        Task { @MainActor in if self.stream === stream { stop(failed: true) } }
    }

    func unpublished(_ removed: LocalTrackPublication) {
        if removed === publication { stop(failed: true) }
    }

    func stop(failed: Bool = false) {
        guard cleanup == nil else { return }
        panel.sharing(.stopping)
        work?.cancel()
        suspension?.cancel()
        repeatFrame?.cancel()
        lastFrame = nil
        let source = stream
        stream = nil
        if #available(macOS 14, *), observing {
            let picker = SCContentSharingPicker.shared
            picker.remove(self)
            picker.isActive = false
            observing = false
        }
        if let source { try? source.removeStreamOutput(self, type: .screen) }
        cleanup = Task {
            // LiveKit skips muted tracks when republishing after a reconnect.
            try? await publication?.mute()
            if let source {
                try? await source.stopCapture()
                await work?.value
            }
            var fatal = false
            if let track, let current = participant.localVideoTracks.first(where: { $0.track === track }) {
                do { try await participant.unpublish(publication: current) }
                catch { fatal = true }
            }
            publication = nil
            track = nil
            panel.sharing(failed || fatal ? .failed : .idle)
            finished(fatal)
        }
        if let sheet { panel.window.endSheet(sheet); self.sheet = nil }
    }

    #if DEBUG && CallLab
    var holdFrames = false
    var waiting: Bool { holdFrames && lastFrame != nil }

    func simulateUnpublish() {
        guard let publication else { return }
        Task { try? await participant.unpublish(publication: publication) }
    }

    func simulateRevocation() {
        if let stream { self.stream(stream, didStopWithError: MediaError.permissionDenied) }
    }
    #endif

    func wait() async { await cleanup?.value }
}

@available(macOS 14, *)
extension WindowShare: SCContentSharingPickerObserver {
    nonisolated func contentSharingPicker(_ picker: SCContentSharingPicker, didCancelFor stream: SCStream?) {
        Task { @MainActor in if stream == nil && !selected { stop() } }
    }

    nonisolated func contentSharingPicker(_ picker: SCContentSharingPicker, didUpdateWith filter: SCContentFilter,
                                          for stream: SCStream?) {
        Task { @MainActor in
            guard observing, stream == nil, !selected else { return }
            var title: String?
            if #available(macOS 15.2, *), let window = filter.includedWindows.first {
                title = window.title ?? window.owningApplication?.applicationName
            }
            select(filter, size: filter.contentRect.size, title: title)
        }
    }

    nonisolated func contentSharingPickerStartDidFailWithError(_ error: Error) {
        Task { @MainActor in if !selected { stop(failed: true) } }
    }
}
