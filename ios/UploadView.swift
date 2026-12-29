import SwiftUI
import UniformTypeIdentifiers

@Observable final class UploadItem: Identifiable {
    let id = UUID()
    let file: PreparedFile
    var caption = Draft()
    var thumbnail: UIImage?

    init(file: PreparedFile) { self.file = file }
}

@Observable final class UploadBatch: Identifiable {
    var items = [UploadItem]()

    static func prepare<T>(_ sources: [T], load: (T) async throws -> PreparedFile) async throws -> UploadBatch {
        let count = UInt64(sources.count)
        try checkAttachmentBatch(count: count)
        let batch = UploadBatch()
        for source in sources {
            try Task.checkCancellation()
            let file = try await load(source)
            batch.items.append(UploadItem(file: file))
        }
        return batch
    }

    func exceeds(limit: UInt64?) -> Bool {
        guard let limit else { return false }
        return items.contains { $0.file.size() > limit }
    }

    // Decode one full-size photo at a time, even when every row is visible.
    @MainActor func loadThumbnails() async {
        for item in items {
            guard !Task.isCancelled else { return }
            let ext = (item.file.filename() as NSString).pathExtension
            guard UTType(filenameExtension: ext)?.conforms(to: .image) == true else { continue }
            if let data = await Task.detached(operation: { [file = item.file] in try? file.preview() }).value {
                item.thumbnail = UIImage(data: data)
            }
        }
    }

    @MainActor func enqueue(_ submit: (UploadItem) async throws -> Void) async throws {
        while let next = items.first {
            try await submit(next)
            items.removeFirst()
        }
    }
}

struct UploadView: View {
    let batch: UploadBatch
    let session: Session
    let room: Chat
    let reload: () async -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var limit: UInt64?
    @State private var checking = true
    @State private var sending = false
    @State private var failed = false

    var body: some View {
        NavigationStack {
            List {
                Section {
                    HStack {
                        ChatAvatar(room: room, session: session, online: true, revision: nil, size: 42)
                        VStack(alignment: .leading) {
                            Text(verbatim: room.title).font(.headline)
                            Text(verbatim: room.id).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    if let limit {
                        Text(String(localized: "Сервер · ") + Int64(limit).formatted(.byteCount(style: .file)))
                            .foregroundStyle(batch.exceeds(limit: limit) ? Color.red : .secondary)
                    }
                    if failed {
                        Text("Не удалось отправить вложение. Проверьте формат и подключение.").foregroundStyle(.red)
                    }
                } header: { Text("Получатель") }
                Section {
                    ForEach(batch.items) { item in
                        UploadRow(item: item, limit: limit, large: batch.items.count == 1) {
                            batch.items.removeAll { $0.id == item.id }
                            if batch.items.isEmpty { dismiss() }
                        }
                    }
                    .onMove { batch.items.move(fromOffsets: $0, toOffset: $1) }
                } header: {
                    Text(String(localized: "Вложения") + " · \(batch.items.count)")
                }
            }
            .environment(\.editMode, .constant(batch.items.count > 1 ? .active : .inactive))
            .disabled(sending)
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle("Вложения")
            .groupedScreen()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Отмена") { dismiss() }.disabled(sending) }
            }
            .safeAreaInset(edge: .bottom) {
                if sending || checking { ProgressView().padding() }
                else {
                    Button(failed ? String(localized: "Повторить") : String(localized: "Отправить"), action: send)
                        .buttonStyle(PrimaryActionStyle()).padding(.horizontal)
                        .disabled(batch.items.isEmpty || batch.exceeds(limit: limit))
                }
            }
            .interactiveDismissDisabled(sending)
            .task { await batch.loadThumbnails() }
            .task {
                limit = await Task.detached { [session] in session.uploadLimit() }.value
                checking = false
            }
        }
    }

    private func send() {
        guard !sending, !checking, !batch.exceeds(limit: limit) else { return }
        sending = true
        Task {
            do {
                try await batch.enqueue { item in
                    let document = item.caption.document
                    _ = try await Task.detached { [session, room, file = item.file] in
                        try session.enqueuePrepared(id: room.id, file: file, caption: document.text(), html: document.html())
                    }.value
                }
                dismiss()
            } catch { failed = true }
            sending = false
            await reload()
        }
    }
}

private struct UploadRow: View {
    @Bindable var item: UploadItem
    let limit: UInt64?
    let large: Bool
    let remove: () -> Void
    @State private var focused = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if large, let thumbnail = item.thumbnail {
                Image(uiImage: thumbnail).resizable().scaledToFit().frame(maxWidth: .infinity, maxHeight: 280)
                    .clipShape(RoundedRectangle(cornerRadius: 14))
            }
            HStack {
                if !large || item.thumbnail == nil {
                Group {
                    if let thumbnail = item.thumbnail { Image(uiImage: thumbnail).resizable().scaledToFill() }
                    else { Image(systemName: "doc").font(.title2).foregroundStyle(.secondary) }
                }.frame(width: 48, height: 48).clipShape(RoundedRectangle(cornerRadius: 8))
                }
                VStack(alignment: .leading) {
                    Text(verbatim: item.file.filename()).lineLimit(2).truncationMode(.middle)
                    Text(Int64(item.file.size()).formatted(.byteCount(style: .file))).font(.caption)
                        .foregroundStyle(item.file.size() > (limit ?? .max) ? Color.red : .secondary)
                }
                Spacer()
                Button("Убрать", systemImage: "minus.circle", action: remove)
                    .labelStyle(.iconOnly).buttonStyle(.borderless).tint(.red).frame(width: 44, height: 44)
            }
            ComposerField(draft: $item.caption, focused: $focused, placeholder: String(localized: "Подпись"))
        }
    }
}
