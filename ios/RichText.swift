import SwiftUI

struct RichText: View {
    let post: Post

    var body: some View {
        Text(content).textSelection(.enabled)
    }

    private var content: AttributedString {
        guard !post.spans.isEmpty else { return AttributedString(post.body) }
        var result = AttributedString()
        for span in post.spans {
            var part = AttributedString(span.text)
            var font = span.code ? Font.body.monospaced() : Font.body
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
