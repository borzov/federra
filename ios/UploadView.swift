import SwiftUI
import UniformTypeIdentifiers

struct UploadItem: Identifiable {
    let id = UUID()
    let file: PreparedFile
    var caption = Draft()
}

@Observable final class UploadBatch: Identifiable {
    var items = [UploadItem]()

    static func prepare<T>(_ sources: [T], load: (T) async throws -> PreparedFile) async throws -> UploadBatch {
        let count = UInt64(sources.count)
        try checkAttachmentBatch(count: count, total: 0)
        let batch = UploadBatch()
        var total: UInt64 = 0
        for source in sources {
            try Task.checkCancellation()
            let file = try await load(source)
            total += file.size()
            try checkAttachmentBatch(count: count, total: total)
            batch.items.append(UploadItem(file: file))
        }
        return batch
    }

    func exceeds(limit: UInt64?) -> Bool {
        guard let limit else { return false }
        return items.contains { $0.file.size() > limit }
    }

    @MainActor func enqueue(_ submit: (UploadItem) async throws -> Void) async throws {
        while let next = items.first {
            try await submit(next)
            items.removeFirst()
        }
    }
}
