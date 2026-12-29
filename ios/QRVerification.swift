import AVFoundation
import SwiftUI
import VisionKit

struct VerificationCode: View {
    let width: Int
    let modules: Data

    var body: some View {
        Canvas { context, size in
            let unit = floor(min(size.width, size.height) / CGFloat(width + 8))
            let offset = floor((size.width - unit * CGFloat(width)) / 2)
            for (index, value) in modules.enumerated() where value != 0 {
                let x = offset + CGFloat(index % width) * unit
                let y = offset + CGFloat(index / width) * unit
                context.fill(Path(CGRect(x: x, y: y, width: unit, height: unit)), with: .color(.black))
            }
        }
        .aspectRatio(1, contentMode: .fit)
        .background(.white)
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .privacySensitive()
        .accessibilityLabel("QR-код проверки устройства")
    }
}

struct VerificationScanner: View {
    let check: DeviceCheck
    @State private var ready = false
    @State private var unavailable = false
    @State private var invalid = false

    var body: some View {
        Group {
            if unavailable {
                Text("Камера недоступна. Проверьте разрешение в настройках или отмените запрос и выберите проверку по эмодзи.")
            } else if ready {
                Text(invalid ? String(localized: "Этот код не подходит. Наведите камеру на код текущей проверки.") : String(localized: "Наведите камеру на QR-код на своём втором устройстве."))
                Camera { data in
                    let accepted = check.scan(data: data)
                    invalid = !accepted
                    return accepted
                } failed: { unavailable = true }
                .frame(height: 270).clipShape(RoundedRectangle(cornerRadius: 18))
                .overlay { Image(systemName: "viewfinder").font(.system(size: 180, weight: .ultraLight)).foregroundStyle(.white).accessibilityHidden(true).allowsHitTesting(false) }
            } else {
                ProgressView()
            }
        }
        .task {
            guard DataScannerViewController.isSupported,
                  await AVCaptureDevice.requestAccess(for: .video),
                  DataScannerViewController.isAvailable else {
                unavailable = true
                return
            }
            ready = true
        }
    }
}

private struct Camera: UIViewControllerRepresentable {
    let read: (Data) -> Bool
    let failed: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let scanner = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])])
        scanner.delegate = context.coordinator
        do { try scanner.startScanning() } catch { Task { @MainActor in failed() } }
        return scanner
    }

    func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {}

    static func dismantleUIViewController(_ scanner: DataScannerViewController, coordinator: Coordinator) {
        scanner.stopScanning()
        scanner.delegate = nil
    }

    @MainActor final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        let camera: Camera
        init(_ camera: Camera) { self.camera = camera }

        func dataScanner(_ scanner: DataScannerViewController, didAdd items: [RecognizedItem], allItems: [RecognizedItem]) {
            for case .barcode(let barcode) in items {
                if let data = barcode.observation.payloadData, camera.read(data) {
                    scanner.stopScanning()
                    return
                }
            }
        }

        func dataScanner(_ scanner: DataScannerViewController, becameUnavailableWithError error: DataScannerViewController.ScanningUnavailable) {
            camera.failed()
        }
    }
}
