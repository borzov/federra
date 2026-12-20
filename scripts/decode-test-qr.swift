// Local Synapse fixture only. Keep the verification payload in memory.
import Foundation
import Vision

let modules = FileHandle.standardInput.readDataToEndOfFile()
let width = Int(Double(modules.count).squareRoot())
guard width > 0, width * width == modules.count else { exit(1) }
let scale = 296 / (width + 8)
let side = (width + 8) * scale
var pixels = Data(repeating: 255, count: side * side)
for (i, dark) in modules.enumerated() where dark == 1 {
    let x = (i % width + 4) * scale
    let y = (i / width + 4) * scale
    for row in y..<(y + scale) {
        for col in x..<(x + scale) { pixels[row * side + col] = 0 }
    }
}
guard let provider = CGDataProvider(data: pixels as CFData),
      let image = CGImage(width: side, height: side, bitsPerComponent: 8, bitsPerPixel: 8,
                          bytesPerRow: side, space: CGColorSpaceCreateDeviceGray(),
                          bitmapInfo: [], provider: provider, decode: nil,
                          shouldInterpolate: false, intent: .defaultIntent) else { exit(2) }
let request = VNDetectBarcodesRequest()
request.symbologies = [.qr]
try VNImageRequestHandler(cgImage: image).perform([request])
guard let data = request.results?.first?.payloadData else { exit(3) }
FileHandle.standardOutput.write(data)
