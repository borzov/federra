import AVFoundation
import LiveKit

// One detector per attempt. WebRTC delivers PCM on its renderer queue.
package final class Detector: NSObject, AudioRenderer, @unchecked Sendable {
    private let frequency: Double
    package init(frequency: Double) { self.frequency = frequency }
    private let lock = NSLock()
    private var blocks: Int32 = 0
    package var count: Int32 { lock.withLock { blocks } }

    package func render(pcmBuffer buffer: AVAudioPCMBuffer) {
        let n = Int(buffer.frameLength)
        let rate = buffer.format.sampleRate
        guard rate >= 8000, Double(n) >= rate * 0.008 else { return }
        let stride = buffer.stride
        let floats = buffer.floatChannelData?[0]
        let shorts = buffer.int16ChannelData?[0]
        guard floats != nil || shorts != nil else { return }
        // Goertzel power relative to total energy rejects silence and the local tone.
        let coefficient = 2 * cos(2 * .pi * frequency / rate)
        var a = 0.0, b = 0.0, energy = 0.0
        for i in 0..<n {
            let offset = i * stride
            let x = floats.map { Double($0[offset]) } ?? Double(shorts![offset]) / 32768
            energy += x * x
            (a, b) = (x + coefficient * a - b, a)
        }
        let power = a * a + b * b - coefficient * a * b
        guard energy > 0.000001 * Double(n), 2 * power > 0.65 * Double(n) * energy else { return }
        lock.withLock { if blocks < Int32.max { blocks += 1 } }
    }
}

@MainActor
package func startTone(_ frequency: Double, lostMode: @escaping @MainActor () -> Void) -> Task<Void, Never>? {
    guard let format = AVAudioFormat(standardFormatWithSampleRate: 48000, channels: 1),
          let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 480),
          let samples = buffer.floatChannelData?[0] else { return nil }
    buffer.frameLength = 480
    // An integral number of periods per block, so the loop has no phase discontinuity.
    for i in 0..<480 { samples[i] = Float(0.25 * sin(2 * .pi * frequency * Double(i) / 48000)) }
    return Task {
        let clock = ContinuousClock()
        var next = clock.now
        while !Task.isCancelled {
            guard AudioManager.shared.isManualRenderingMode else {
                lostMode()
                return
            }
            AudioManager.shared.mixer.capture(appAudio: buffer)
            next = max(next + .milliseconds(10), clock.now)
            do { try await clock.sleep(until: next) } catch { return }
        }
    }
}
