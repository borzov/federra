import SwiftUI

extension Post {
    var protectedPreview: String {
        let preview = spans.contains(where: \.spoiler) ? spans.map { $0.spoiler ? "•••" : $0.text }.joined() : body
        guard protection != .insecureSource, let warning = messageWarning(protection: protection) else { return preview }
        return "⚠ \(warning) · \(preview)"
    }

    @ViewBuilder var timelineWarning: some View {
        if protection != .insecureSource { protectionNotice }
    }

    @ViewBuilder var keySourceBadge: some View {
        if protection == .insecureSource, let warning = messageWarning(protection: protection) {
            KeySourceInfo(title: warning)
        }
    }

    @ViewBuilder var protectionNotice: some View {
        if let warning = messageWarning(protection: protection) {
            Label(warning, systemImage: "exclamationmark.triangle")
                .font(.caption.bold()).foregroundStyle(.primary)
        }
    }
}

private struct KeySourceInfo: View {
    let title: String
    @State private var showingDetails = false

    var body: some View {
        Button { showingDetails = true } label: {
            Image(systemName: "info.circle").font(.caption2)
                .padding(10).contentShape(Rectangle()).padding(-10)
        }
        .buttonStyle(.plain)
        .foregroundStyle(.secondary)
        .accessibilityLabel(Text(verbatim: title))
        .alert(title, isPresented: $showingDetails) {
            Button("Готово", role: .cancel) {}
        } message: {
            Text("Об источнике ключа сообщения")
        }
    }
}

func canOpenMessageLink(_ url: URL) -> Bool {
    inspectLink(url: url.absoluteString).safe
}

private let linkDetector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue)

func roomLinks(in text: String) -> AttributedString {
    var result = AttributedString(text)
    guard text.contains("matrix.to/"), let linkDetector else { return result }
    for match in linkDetector.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
        guard let url = match.url, linkedRoom(link: url.absoluteString) != nil,
              let range = Range(match.range, in: text),
              let indices = Range(range, in: result) else { continue }
        result[indices].link = url
    }
    return result
}

struct RichText: View {
    let post: Post
    var selectable = true
    var reserveTime: Date?
    @AppStorage("chat.text") private var size = MessageSize.standard
    @Environment(\.openURL) private var openURL
    @Environment(\.scenePhase) private var phase
    @State private var destination: URL?
    @State private var revealed = false

    var body: some View {
        Group {
            if selectable { Text(content).textSelection(.enabled) }
            else if let reserveTime {
                // Reserve the last line for the live stamp, including local AM/PM and delivery icons.
                let gap = post.mine ? "\u{00a0}\u{2003}\u{2003}" : "\u{00a0}\u{2002}"
                let time = reserveTime.formatted(date: .omitted, time: .shortened).replacingOccurrences(of: " ", with: "\u{00a0}")
                (Text(content) + Text(verbatim: gap + time).font(.caption2.monospacedDigit()).foregroundColor(.clear))
                    .accessibilityLabel(Text(content))
            } else { Text(content) }
        }.font(size.font).tracking(-0.22)
            .environment(\.openURL, OpenURLAction { url in
                destination = url
                return .handled
            })
            .alert("Открыть ссылку?", isPresented: Binding(
                get: { destination != nil },
                set: { if !$0 { destination = nil } }
            ), presenting: destination) { url in
                Button("Отмена", role: .cancel) {}
                if canOpenMessageLink(url) {
                    Button("Открыть") { openURL(url) }
                }
            } message: { url in
                let check = inspectLink(url: url.absoluteString)
                if let warning = check.warning {
                    Text(verbatim: "\(warning)\n\n\(url.absoluteString)")
                } else {
                    Text(verbatim: url.absoluteString)
                }
            }
        if post.spans.contains(where: \.spoiler) {
            Button("Спойлер", systemImage: revealed ? "eye.slash" : "eye") { revealed.toggle() }
                .buttonStyle(.borderless).font(.caption)
                .accessibilityAddTraits(revealed ? .isSelected : [])
                .onChange(of: post.spans) { revealed = false }
                .onChange(of: phase) { if phase != .active { revealed = false } }
                .onDisappear { revealed = false }
        }
    }

    private var content: AttributedString {
        guard !post.spans.isEmpty else { return roomLinks(in: post.body) }
        var result = AttributedString()
        for span in post.spans {
            let text = span.spoiler && !revealed ? String(span.text.map { $0 == "\n" ? $0 : "░" }) : span.text
            var part = span.spoiler || span.code || span.link != nil ? AttributedString(text) : roomLinks(in: text)
            if span.quote { part.foregroundColor = Color.secondary }
            if !span.spoiler, !span.code, let url = span.link {
                part.link = URL(string: url)
            }
            var font = span.code ? size.font.monospaced() : size.font
            if span.bold { font = font.bold() }
            if span.italic { font = font.italic() }
            part.font = font
            if span.code { part.backgroundColor = Color.secondary.opacity(0.12) }
            if span.strike { part.strikethroughStyle = .single }
            if span.underline { part.underlineStyle = .single }
            result.append(part)
        }
        return result
    }
}
