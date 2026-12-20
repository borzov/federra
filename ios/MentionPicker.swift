import SwiftUI

struct MentionPicker: View {
    let session: Session
    let room: String
    @Binding var text: String
    @State private var choices: [MentionOption] = []
    @State private var source = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if source == text {
                ForEach(choices, id: \.id) { member in
                    Button {
                        guard source == text else { return }
                        text = completeMention(text: text, sender: member.id)
                    } label: {
                        Text(verbatim: member.name + "  " + member.id).lineLimit(1)
                    }
                }
            }
        }
        .task(id: text) {
            choices = []
            let draft = text
            guard let query = mentionQuery(text: draft) else { return }
            do {
                try await Task.sleep(for: .milliseconds(150))
                let options = try await Task.detached { [session, room] in
                    try session.mentionOptions(id: room, query: query)
                }.value
                guard !Task.isCancelled, text == draft else { return }
                source = draft
                choices = options
            } catch { return }
        }
    }
}
