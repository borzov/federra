import AVFoundation
import LiveKit

// Count changes in the decoded pattern, never repeated frames or black video.
package final class PatternDetector: NSObject, VideoRenderer, @unchecked Sendable {
    package let isAdaptiveStreamEnabled = false
    package let adaptiveStreamSize = CGSize(width: 320, height: 180)
    private let lock = NSLock()
    private var previous = 0
    private var decoys: Int32 = 0
    package var decoyFrames: Int32 { lock.withLock { decoys } }
    private var changes: Int32 = 0
    private let horizontal: Bool
    private var decoded: Int32 = 0
    package init(horizontal: Bool = false) { self.horizontal = horizontal }
    package var frames: Int32 { lock.withLock { decoded } }
    package var count: Int32 { lock.withLock { changes } }

    package func render(frame: VideoFrame) {
        guard let buffer = frame.toI420(), buffer.width > 8, buffer.height > 8 else { return }
        let w = Int(buffer.width), h = Int(buffer.height), stride = Int(buffer.strideY)
        // The overlapping decoy is solid red. The shared source is entirely grayscale.
        for y in Swift.stride(from: 0, to: h / 2, by: 4) {
            let row = buffer.dataV.advanced(by: y * Int(buffer.strideV))
            if Swift.stride(from: 0, to: w / 2, by: 4).contains(where: { row[$0] > 185 }) {
                lock.withLock { decoys += 1 }
                break
            }
        }
        let a = horizontal ? h / 4 * stride + w / 2 : h / 2 * stride + w / 4
        let b = horizontal ? 3 * h / 4 * stride + w / 2 : h / 2 * stride + 3 * w / 4
        let delta = Int(buffer.dataY[a]) - Int(buffer.dataY[b])
        guard abs(delta) > 120 else { return }
        lock.withLock {
            decoded += 1
            if previous * delta < 0 { changes += 1 }
            previous = delta
        }
    }
}

@MainActor
package final class TestVideo {
    private let camera: Bool
    private let horizontal: Bool
    package init(camera: Bool = false, horizontal: Bool = false) {
        self.camera = camera
        self.horizontal = horizontal
    }
    package var holdFrames = false
    package var waiting: Bool { holdFrames && source != nil && track == nil }
    private var source: Task<Void, Never>?
    private var track: LocalVideoTrack?

    package func start(_ participant: LocalParticipant) async throws {
        let track = await LocalVideoTrack.createBufferTrack(
            name: camera ? Track.cameraName : Track.screenShareVideoName,
            source: camera ? .camera : .screenShareVideo,
            options: BufferCaptureOptions(dimensions: Dimensions(width: 320, height: 180)))
        guard let capturer = track.capturer as? BufferCapturer, source == nil else { throw CancellationError() }
        try Task.checkCancellation()
        source = Task { [weak self, horizontal] in
            while self?.holdFrames == true && !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(20))
            }
            var tick = 0
            while !Task.isCancelled {
                guard let buffer = Self.pattern(tick / 3 % 2 == 0, horizontal) else { return }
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

    package func cancel() {
        source?.cancel()
        source = nil
    }

    package func stop(_ participant: LocalParticipant) async throws {
        cancel()
        // Full reconnect republishes the same track under a different SID.
        guard let track, let current = participant.localVideoTracks.first(where: { $0.track === track })
        else { throw CancellationError() }
        try await participant.unpublish(publication: current)
        self.track = nil
        guard !participant.localVideoTracks.contains(where: { $0.source == (camera ? .camera : .screenShareVideo) })
        else { throw CancellationError() }
    }

    private static func pattern(_ inverted: Bool, _ horizontal: Bool) -> CVPixelBuffer? {
        var image: CVPixelBuffer?
        guard CVPixelBufferCreate(nil, 320, 180, kCVPixelFormatType_32BGRA, nil, &image) == kCVReturnSuccess,
              let image, CVPixelBufferLockBaseAddress(image, []) == kCVReturnSuccess else { return nil }
        defer { CVPixelBufferUnlockBaseAddress(image, []) }
        guard let base = CVPixelBufferGetBaseAddress(image) else { return nil }
        for y in 0..<180 {
            let row = base.advanced(by: y * CVPixelBufferGetBytesPerRow(image)).assumingMemoryBound(to: UInt32.self)
            for x in 0..<320 { row[x] = (horizontal ? y < 90 : x < 160) == inverted ? 0xffffffff : 0xff000000 }
        }
        return image
    }
}
