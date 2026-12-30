import SwiftUI

struct MentionPicker: View {
    let session: Session
    let room: String
    let online: Bool
    let source: String
    @Binding var text: String
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var results: [MentionOption]?
    @State private var status: [String: ContactActivity] = [:]
    @State private var failed = false

    static func inserting(_ id: String, into text: String) -> String {
        if mentionQuery(text: text) != nil { return completeMention(text: text, sender: id) }
        return appendMention(text: text, sender: id)
    }

    var body: some View {
        VStack(spacing: 10) {
            ProfileBar(title: "Упомянуть") { Color.clear }
            DirectorySearch(query: $query).padding(.horizontal, 16)
            ScrollView {
                if failed { Text("Список недоступен").foregroundStyle(.secondary) }
                else if let results {
                    if results.isEmpty { ContentUnavailableView("Ничего не найдено", systemImage: "person") }
                    LazyVStack(spacing: 0) {
                        ForEach(results, id: \.id) { member in
                            if member.id != results.first?.id { Divider().padding(.leading, 48) }
                            Button {
                                guard source == text else { dismiss(); return }
                                text = Self.inserting(member.id, into: source)
                                dismiss()
                            } label: {
                                PersonRow(session: session, room: room, id: member.id, name: member.name,
                                          activity: status[member.id])
                            }.buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 14).background(ChatStyle.paper, in: RoundedRectangle(cornerRadius: 19))
                    if results.count == 100 {
                        Text("Показаны первые 100 участников. Уточните поиск.").font(.footnote).foregroundStyle(.secondary)
                    }
                } else { ProgressView() }
            }.scrollDismissesKeyboard(.interactively).padding(.horizontal, 16)
        }
        .background(ChatStyle.surface).onAppear { query = mentionQuery(text: source) ?? "" }
        .onChange(of: text) { if text != source { dismiss() } }
        .task(id: query) {
            results = nil
            failed = false
            let input = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            let term = input.hasPrefix("@") ? String(input.dropFirst().prefix { $0 != ":" }) : input
            do {
                if !term.isEmpty { try await Task.sleep(for: .milliseconds(150)) }
                let matches = try await Task.detached { [session, room] in
                    try session.mentionOptions(id: room, query: term)
                }.value
                guard !Task.isCancelled else { return }
                results = matches
                status = [:]
                if online {
                    let activity = await Task.detached { [session] in
                        session.syncFeed().contactActivity(users: matches.map(\.id))
                    }.value
                    if !Task.isCancelled { status = activity }
                }
            } catch { if !Task.isCancelled { failed = true } }
        }
    }
}
