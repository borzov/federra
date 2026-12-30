import AppKit
import LiveKit
import ScreenCaptureKit
import XCTest
import TestSignals
@testable import CallMedia

@MainActor
final class WindowShareTests: XCTestCase {
    func testShareNeedsActivationAndHasIndependentStop() async {
        _ = NSApplication.shared
        var actions = [CallWindow.Action]()
        let panel = CallWindow(attempt: 10, title: "Lab", labels: .test) { _, action in actions.append(action) }
        XCTAssertFalse(panel.share.isEnabled)
        panel.receive(.activated(10, 1))
        panel.share.performClick(nil)
        XCTAssertEqual(actions, [.share])
        panel.sharing(.active)
        XCTAssertEqual(panel.share.accessibilityLabel(), "Stop sharing")
        XCTAssertTrue(panel.camera.isEnabled)
        panel.share.performClick(nil)
        XCTAssertEqual(actions, [.share, .share])
        panel.sharing(.stopping)
        XCTAssertFalse(panel.share.isEnabled)
        panel.sharing(.idle)
        XCTAssertEqual(panel.share.accessibilityLabel(), "Share window")
        panel.receive(.ended(10))
        panel.share.performClick(nil)
        XCTAssertEqual(actions.count, 2)
    }

    func testPickerAndCaptureExcludeDisplaysAndAudio() async {
        if #available(macOS 14, *) {
            let config = WindowShare.pickerConfiguration(excluding: 37)
            XCTAssertEqual(config.allowedPickerModes, .singleWindow)
            XCTAssertFalse(config.allowsChangingSelectedContent)
            XCTAssertEqual(config.excludedWindowIDs, [37])
        }
        let config = WindowShare.configuration(size: CGSize(width: 2000, height: 1000))
        XCTAssertFalse(config.capturesAudio)
        XCTAssertEqual(config.width, config.height * 2)
        if #available(macOS 14.2, *) { XCTAssertFalse(config.includeChildWindows) }
    }

    func testRedDecoyDetectedEvenWithNoRecognizablePattern() throws {
        var image: CVPixelBuffer?
        XCTAssertEqual(CVPixelBufferCreate(nil, 32, 32, kCVPixelFormatType_32BGRA, nil, &image), kCVReturnSuccess)
        let pixel = try XCTUnwrap(image)
        CVPixelBufferLockBaseAddress(pixel, [])
        let row = CVPixelBufferGetBytesPerRow(pixel)
        for y in 0..<32 {
            let start = CVPixelBufferGetBaseAddress(pixel)!.advanced(by: y * row).assumingMemoryBound(to: UInt32.self)
            for x in 0..<32 { start[x] = x < 8 && y < 8 ? 0xffff0000 : 0xffffffff }
        }
        CVPixelBufferUnlockBaseAddress(pixel, [])
        let detector = PatternDetector()
        detector.render(frame: VideoFrame(dimensions: Dimensions(width: 32, height: 32), rotation: ._0,
                                          timeStampNs: 0, buffer: CVPixelVideoBuffer(pixelBuffer: pixel)))
        XCTAssertEqual(detector.decoyFrames, 1)
        XCTAssertEqual(detector.frames, 0)
    }

    func testDisappearedWindowAndLateSelectionAreRejected() async throws {
        guard #available(macOS 14.4, *) else { throw XCTSkip("Needs process-only window enumeration") }
        _ = NSApplication.shared
        let panel = CallWindow(attempt: 5, title: "Lab", labels: .test) { _, _ in XCTFail() }
        panel.show(5)
        defer { panel.receive(.ended(5)) }
        let source = NSWindow(contentRect: NSRect(x: 25, y: 105, width: 320, height: 180),
                              styleMask: .titled, backing: .buffered, defer: false)
        source.isReleasedWhenClosed = false
        source.title = "Test"
        source.orderFrontRegardless()
        let windows = try await SCShareableContent.currentProcess.windows
        let selected = try XCTUnwrap(windows.first { Int($0.windowID) == source.windowNumber })
        XCTAssertTrue(WindowShare.available(selected, in: windows))
        source.close()
        XCTAssertFalse(WindowShare.available(selected, in: []))
        let room = Room()
        let share = WindowShare(panel: panel, participant: room.localParticipant) { _ in }
        share.stop()
        await share.wait()
        share.select(SCContentFilter(desktopIndependentWindow: selected), size: selected.frame.size)
        XCTAssertFalse(share.capturing)
        XCTAssertEqual(panel.shareState, .idle)
    }

    func testCancelAndDenialLeaveAudioAlone() async {
        _ = NSApplication.shared
        let panel = CallWindow(attempt: 2, title: "Lab", labels: .test) { _, _ in XCTFail() }
        panel.receive(.activated(2, 0))
        panel.receive(.changed(2, .microphone, true))
        let room = Room()
        for failed in [false, true] {
            var completions = 0
            let share = WindowShare(panel: panel, participant: room.localParticipant) { _ in completions += 1 }
            if #available(macOS 14, *) {
                if failed {
                    share.contentSharingPickerStartDidFailWithError(MediaError.permissionDenied)
                } else {
                    share.contentSharingPicker(.shared, didCancelFor: nil)
                }
                await Task.yield()
            } else {
                share.stop(failed: failed)
            }
            await share.wait()
            share.stop()
            XCTAssertEqual(completions, 1)
            XCTAssertEqual(panel.shareState, failed ? .failed : .idle)
            XCTAssertTrue(panel.microphone.isEnabled)
            XCTAssertTrue(room.localParticipant.localVideoTracks.isEmpty)
        }
        panel.receive(.ended(2))
    }
}
