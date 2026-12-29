import CoreImage
import ReplayKit
import WebKit

// Keep capture inside Federra. Never forward ReplayKit microphone or application audio.
@MainActor
final class CallShare: NSObject, ObservableObject, WKScriptMessageHandlerWithReply {
    @Published var requested = false
    @Published private(set) var active = false
    private weak var web: WKWebView?
    private var frame: WKFrameInfo?
    private var reply: ((Any?, String?) -> Void)?
    private var generation = UUID()
    private var starting = false
    private let recorder = RPScreenRecorder.shared()
    private let context = CIContext()
    private var busy = false
    private var nextFrame: TimeInterval = 0

    // Expose only the display track requested by the trusted embedded call.
    private var widgetPort: Int?

    static func script(port: Int) -> String {
        """
    (() => {
      if (window === top || location.origin !== 'http://127.0.0.1:\(port)' ||
          !navigator.mediaDevices || !HTMLCanvasElement.prototype.captureStream) return;
      const native = window.webkit.messageHandlers.callShare;
      navigator.mediaDevices.getDisplayMedia = async () => {
        if (!navigator.userActivation?.isActive) throw new DOMException('Gesture required', 'NotAllowedError');
        const canvas = document.createElement('canvas');
        const context = canvas.getContext('2d');
        const stream = canvas.captureStream(8);
        const track = stream.getVideoTracks()[0];
        const stop = track.stop.bind(track);
        try { await native.postMessage('start'); }
        catch { stop(); throw new DOMException('Cancelled', 'NotAllowedError'); }
        const finish = () => {
          if (window.federraDisplay !== display) return;
          delete window.federraDisplay;
          window.removeEventListener('pagehide', track.stop);
          stop();
        };
        const display = async data => {
          if (!data) {
            finish();
            track.dispatchEvent(new Event('ended'));
            return;
          }
          const image = new Image();
          image.src = 'data:image/jpeg;base64,' + data;
          await image.decode();
          if (window.federraDisplay !== display) return;
          if (canvas.width !== image.width || canvas.height !== image.height) {
            canvas.width = image.width;
            canvas.height = image.height;
          }
          context.drawImage(image, 0, 0);
        };
        window.federraDisplay = display;
        track.stop = () => {
          if (window.federraDisplay !== display) return;
          finish();
          native.postMessage('stop').catch(() => {});
        };
        window.addEventListener('pagehide', track.stop, {once: true});
        return stream;
      };
    })();
    """
    }

    func install(_ user: WKUserContentController, port: Int) {
        widgetPort = port
        guard recorder.isAvailable else { return }
        user.addScriptMessageHandler(self, contentWorld: .page, name: "callShare")
        user.addUserScript(WKUserScript(source: Self.script(port: port), injectionTime: .atDocumentStart, forMainFrameOnly: false))
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage,
                               replyHandler: @escaping (Any?, String?) -> Void) {
        let origin = message.frameInfo.securityOrigin
        guard !message.frameInfo.isMainFrame, origin.protocol == "http",
              origin.host == "127.0.0.1", origin.port == widgetPort,
              let action = message.body as? String else { replyHandler(nil, "Denied"); return }
        if action == "stop", web === message.webView {
            stop()
            replyHandler(true, nil)
            return
        }
        guard action == "start", !active, !starting, reply == nil,
              UIApplication.shared.applicationState == .active else { replyHandler(nil, "Denied"); return }
        frame = message.frameInfo
        web = message.webView
        reply = replyHandler
        requested = true
    }

    func start() {
        guard UIApplication.shared.applicationState == .active, reply != nil, !starting, recorder.isAvailable, !recorder.isRecording else { stop(); return }
        let token = generation
        starting = true
        recorder.startCapture { [weak self] sample, type, error in
            if error != nil {
                Task { @MainActor in if self?.generation == token { self?.stop() } }
            } else if type == .video, let pixel = CMSampleBufferGetImageBuffer(sample) {
                Task { @MainActor in await self?.send(pixel, token: token) }
            }
        } completionHandler: { [weak self] error in
            Task { @MainActor in
                self?.starting = false
                guard let self, token == self.generation else {
                    if error == nil { RPScreenRecorder.shared().stopCapture { _ in } }
                    return
                }
                guard error == nil else { self.stop(); return }
                self.active = true
                self.reply?(true, nil)
                self.reply = nil
            }
        }
    }

    private func send(_ pixel: CVPixelBuffer, token: UUID) async {
        let now = ProcessInfo.processInfo.systemUptime
        guard token == generation, active, !busy, now >= nextFrame, let web, let frame,
              UIApplication.shared.applicationState == .active else { return }
        nextFrame = now + 0.125
        busy = true
        defer { busy = false }
        let image = CIImage(cvPixelBuffer: pixel)
        let scale = min(1, 960 / max(image.extent.width, image.extent.height))
        let scaled = image.transformed(by: .init(scaleX: scale, y: scale))
        guard let data = context.jpegRepresentation(of: scaled, colorSpace: CGColorSpaceCreateDeviceRGB()) else {
            stop()
            return
        }
        do {
            _ = try await web.callAsyncJavaScript("await window.federraDisplay(image)",
                arguments: ["image": data.base64EncodedString()], in: frame, contentWorld: .page)
        } catch { if token == generation { stop() } }
    }

    func stop() {
        generation = UUID()
        requested = false
        reply?(nil, "Stopped")
        reply = nil
        if active {
            active = false
            recorder.stopCapture { _ in }
            if let frame {
                web?.evaluateJavaScript("window.federraDisplay?.(null)", in: frame, in: .page, completionHandler: nil)
            }
        }
        web = nil
        frame = nil
    }
}
