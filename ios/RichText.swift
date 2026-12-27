import SwiftUI

extension Post {
    var protectedPreview: String {
        guard protection != .insecureSource, let warning = messageWarning(protection: protection) else { return body }
        return "⚠ \(warning) · \(body)"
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
            Image(systemName: "info.circle").frame(minWidth: 24, minHeight: 24)
        }
        .buttonStyle(.borderless)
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

struct RichText: View {
    let post: Post
    @AppStorage("chat.text") private var size = MessageSize.standard
    @Environment(\.openURL) private var openURL
    @Environment(\.scenePhase) private var phase
    @State private var destination: URL?
    @State private var revealed = false

    var body: some View {
        Text(content).font(size.font).textSelection(.enabled)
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
        guard !post.spans.isEmpty else { return AttributedString(post.body) }
        var result = AttributedString()
        for span in post.spans {
            let text = span.spoiler && !revealed ? String(span.text.map { $0 == "\n" ? $0 : "░" }) : span.text
            var part = AttributedString(text)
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
