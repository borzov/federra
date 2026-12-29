import AVFoundation
import LiveKit

// Count changes in the decoded pattern, never repeated frames or black video.
final class PatternDetector: NSObject, VideoRenderer, @unchecked Sendable {
    let isAdaptiveStreamEnabled = false
    let adaptiveStreamSize = CGSize(width: 320, height: 180)
    private let lock = NSLock()
    private var previous = 0
    private var changes: Int32 = 0
    var count: Int32 { lock.withLock { changes } }

    func render(frame: VideoFrame) {
        guard let buffer = frame.toI420(), buffer.width > 8, buffer.height > 8 else { return }
        let row = Int(buffer.height / 2) * Int(buffer.strideY)
        let delta = Int(buffer.dataY[row + Int(buffer.width / 4)]) - Int(buffer.dataY[row + Int(3 * buffer.width / 4)])
        guard abs(delta) > 120 else { return }
        lock.withLock {
            if previous * delta < 0 { changes += 1 }
            previous = delta
        }
    }
}

@MainActor
final class TestShare {
    private var source: Task<Void, Never>?
    private var track: LocalVideoTrack?

    func start(_ participant: LocalParticipant) async throws {
        let track = await LocalVideoTrack.createBufferTrack(
            options: BufferCaptureOptions(dimensions: Dimensions(width: 320, height: 180)))
        guard let capturer = track.capturer as? BufferCapturer, source == nil else { throw CancellationError() }
        try Task.checkCancellation()
        source = Task {
            var tick = 0
            while !Task.isCancelled {
                guard let buffer = Self.pattern(tick / 3 % 2 == 0) else { return }
                capturer.capture(buffer)
                tick += 1
                try? await Task.sleep(for: .milliseconds(80))
            }
        }
        do {
            _ = try await participant.publish(videoTrack: track)
            self.track = track
        } catch {
            cancel()
            throw error
        }
    }

    func cancel() {
        source?.cancel()
        source = nil
    }

    func stop(_ participant: LocalParticipant) async throws {
        cancel()
        // Full reconnect republishes the same track under a different SID.
        guard let track, let current = participant.localVideoTracks.first(where: { $0.track === track })
        else { throw CancellationError() }
        try await participant.unpublish(publication: current)
        self.track = nil
        guard !participant.localVideoTracks.contains(where: { $0.source == .screenShareVideo })
        else { throw CancellationError() }
    }

    private static func pattern(_ inverted: Bool) -> CVPixelBuffer? {
        var image: CVPixelBuffer?
        guard CVPixelBufferCreate(nil, 320, 180, kCVPixelFormatType_32BGRA, nil, &image) == kCVReturnSuccess,
              let image, CVPixelBufferLockBaseAddress(image, []) == kCVReturnSuccess else { return nil }
        defer { CVPixelBufferUnlockBaseAddress(image, []) }
        guard let base = CVPixelBufferGetBaseAddress(image) else { return nil }
        for y in 0..<180 {
            let row = base.advanced(by: y * CVPixelBufferGetBytesPerRow(image)).assumingMemoryBound(to: UInt32.self)
            for x in 0..<320 { row[x] = (x < 160) == inverted ? 0xffffffff : 0xff000000 }
        }
        return image
    }
}
