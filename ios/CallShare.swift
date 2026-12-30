import LiveKit
import ReplayKit
import os

// ReplayKit is process-wide. Hold ownership until even a delayed permission reply has drained.
@MainActor
final class WindowShare {
    private static weak var owner: WindowShare?
    private weak var panel: CallWindow?
    private let participant: LocalParticipant
    private let completion: (Bool) -> Void
    private let recorder = RPScreenRecorder.shared()
    private let forwarding = OSAllocatedUnfairLock(initialState: false)
    private var publication: LocalTrackPublication?
    private var work: Task<Void, Never>?
    private var stopping = false
    private var recording = false

    init(panel: CallWindow, participant: LocalParticipant, completion: @escaping (Bool) -> Void) {
        self.panel = panel
        self.participant = participant
        self.completion = completion
    }

    func choose() {
        guard Self.owner == nil, recorder.isAvailable, !recorder.isRecording, panel?.canShare == true else {
            panel?.shareState = .failed
            completion(false)
            return
        }
        Self.owner = self
        panel?.shareState = .starting
        work = Task { [self] in
            let track = await LocalVideoTrack.createBufferTrack(source: .screenShareVideo)
            guard !stopping, let capturer = track.capturer as? BufferCapturer else { return stop(failed: true) }
            do {
                recorder.isMicrophoneEnabled = false
                recorder.isCameraEnabled = false
                try await recorder.startCapture { [weak self, forwarding] sample, type, error in
                    if error != nil {
                        Task { @MainActor in self?.stop(failed: true) }
                    } else if type == .video {
                        forwarding.withLock { if $0 { capturer.capture(sample) } }
                    }
                }
                recording = true
                guard !stopping, panel?.canShare == true else { return stop() }
                forwarding.withLock { $0 = true }
                publication = try await participant.publish(videoTrack: track)
                guard !stopping else { return }
                panel?.shareState = .active
            } catch { stop(failed: true) }
        }
    }

    func unpublished(_ item: LocalTrackPublication) {
        if publication === item { stop(failed: true) }
    }

    func stop(failed: Bool = false) {
        guard !stopping else { return }
        stopping = true
        forwarding.withLock { $0 = false }
        panel?.shareState = .stopping
        let pending = work
        pending?.cancel()
        work = Task {
            await pending?.value
            var fatal = false
            if recording {
                let error: Error? = await withCheckedContinuation { reply in
                    recorder.stopCapture { reply.resume(returning: $0) }
                }
                fatal = error != nil && recorder.isRecording
            }
            if let publication {
                do { try await participant.unpublish(publication: publication) }
                catch { fatal = true }
            }
            Self.owner = nil
            panel?.shareState = failed || fatal ? .failed : .idle
            completion(fatal)
        }
    }

    func wait() async { await work?.value }
}
