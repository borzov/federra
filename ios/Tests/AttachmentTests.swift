import AVFoundation
import SwiftUI
import UniformTypeIdentifiers
import XCTest
@testable import Federra

final class AttachmentTests: XCTestCase {
    func testGalleryGroupsByLocalDay() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 3600)!
        XCTAssertEqual(galleryDay(23 * 3600_000, calendar: calendar), galleryDay(25 * 3600_000, calendar: calendar))
        XCTAssertNotEqual(galleryDay(22 * 3600_000, calendar: calendar), galleryDay(23 * 3600_000, calendar: calendar))
    }

    func testFilePasswordRequiresByteExactConfirmationOnlyForExport() {
        var secret = KeyFilePassword(password: "  clé 🔐  ")
        XCTAssertTrue(secret.valid(export: false))
        XCTAssertFalse(secret.valid(export: true))
        secret.confirmation = "  cle\u{301} 🔐  "
        XCTAssertTrue(secret.mismatch)
        XCTAssertFalse(secret.valid(export: true))
        secret.confirmation = "  clé 🔐  "
        XCTAssertTrue(secret.valid(export: true))
        secret = KeyFilePassword(password: "  ", confirmation: "  ")
        XCTAssertFalse(secret.valid(export: true))
        XCTAssertFalse(secret.valid(export: false))
    }

    @MainActor
    func testKeyPickerCleanupPreservesSavedCopy() throws {
        let file = KeyFilePicker.file
        let saved = file.deletingLastPathComponent().appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: saved) }
        let data = Data("fixture".utf8)
        try data.write(to: file, options: .withoutOverwriting)
        try FileManager.default.copyItem(at: file, to: saved)
        KeyFilePicker.cleanUp()
        KeyFilePicker.cleanUp()
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
        XCTAssertEqual(try Data(contentsOf: saved), data)
    }

    func testPartialFailureLeavesOnlyUnqueuedFilesWithTheirCaptions() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let urls = try ["А.txt", "Б.txt", "В.txt"].map { name in
            let url = directory.appendingPathComponent(name)
            try Data(name.utf8).write(to: url)
            return url
        }
        let batch = try await UploadBatch.prepare(urls) { try PreparedFile(path: $0.path) }
        for url in urls { try FileManager.default.removeItem(at: url) }
        XCTAssertFalse(batch.exceeds(limit: nil))
        XCTAssertFalse(batch.exceeds(limit: 6))
        XCTAssertTrue(batch.exceeds(limit: 5))
        batch.items[0].caption.text = "Первый"
        batch.items[2].caption.text = "Третий"
        batch.items.move(fromOffsets: [2], toOffset: 0)
        batch.items.removeLast()
        var queued = [String]()
        do {
            try await batch.enqueue { item in
                if !queued.isEmpty { throw ChatError.Attachment }
                queued.append(item.file.filename() + item.caption.text)
            }
            XCTFail("Expected the second enqueue to fail")
        } catch ChatError.Attachment {}
        XCTAssertEqual(batch.items.map { $0.file.filename() }, ["А.txt"])
        try await batch.enqueue { queued.append($0.file.filename() + $0.caption.text) }
        XCTAssertEqual(queued, ["В.txtТретий", "А.txtПервый"])
        XCTAssertTrue(batch.items.isEmpty)
    }

    func testCountLimitIsCheckedBeforeLoading() async throws {
        do {
            _ = try await UploadBatch.prepare(Array(0...10)) { _ in
                XCTFail("Should not open any files")
                throw ChatError.Attachment
            }
            XCTFail("Expected a selection limit")
        } catch ChatError.AttachmentBatch {}
    }

    @MainActor func testPastedImageUsesFileRepresentationAndPreservesItsBytes() async throws {
        let image = UIGraphicsImageRenderer(size: CGSize(width: 24, height: 16)).pngData { context in
            UIColor.systemBlue.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 24, height: 16))
        }
        let provider = NSItemProvider()
        provider.suggestedName = "Река.png"
        provider.registerDataRepresentation(for: .png, visibility: .all) { completion in
            completion(image, nil)
            return nil
        }
        let pasted = try await MediaMenu.pastedFile(provider)
        XCTAssertEqual(pasted.filename(), "Река.png")
        XCTAssertEqual(pasted.size(), UInt64(image.count))
        let batch = try await UploadBatch.prepare([pasted, pasted]) { $0 }
        await batch.loadThumbnails()
        XCTAssertEqual(batch.items.compactMap(\.thumbnail).count, 2)
    }

    @MainActor func testVoiceReviewReadsFinalizedAudioAndRemovesTemporaryFiles() async throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".m4a")
        let format = try XCTUnwrap(AVAudioFormat(standardFormatWithSampleRate: 24000, channels: 1))
        let buffer = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 24000))
        buffer.frameLength = 24000
        buffer.floatChannelData![0].initialize(repeating: 0, count: 24000)
        do {
            let file = try AVAudioFile(forWriting: url, settings: VoiceRecording.settings)
            try file.write(from: buffer)
        }
        let voice = try VoiceClip(taking: url)
        XCTAssertFalse(FileManager.default.fileExists(atPath: url.path))
        XCTAssertEqual(Double(voice.duration), 1000, accuracy: 100)
        XCTAssertTrue(voice.data.count > 0)
        try Data("unfinished".utf8).write(to: url)
        XCTAssertThrowsError(try VoiceClip(taking: url))
        XCTAssertFalse(FileManager.default.fileExists(atPath: url.path))
    }
}
