import SwiftUI

struct PollComposer: View {
    let session: Session
    let room: String
    @State private var presenting = false

    var body: some View {
        Button("Опрос", systemImage: "chart.bar") { presenting = true }
            .labelStyle(.iconOnly)
            .sheet(isPresented: $presenting) {
                PollForm(session: session, room: room)
            }
    }
}

private struct PollForm: View {
    let session: Session
    let room: String
    @Environment(\.dismiss) private var dismiss
    @State private var question = ""
    @State private var hideResults = false
    @State private var answers = ["", ""]
    @State private var busy = false
    @State private var failed = false

    private var valid: Bool {
        let options = answers.map { $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() }
        return !question.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty &&
            !options.contains("") && Set(options).count == options.count
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("Вопрос") {
                    TextField("Что хотите узнать?", text: $question, axis: .vertical)
                }
                Section("Варианты ответа") {
                    ForEach(answers.indices, id: \.self) { i in
                        TextField("Вариант \(i + 1)", text: $answers[i])
                    }.onDelete { offsets in
                        if answers.count - offsets.count >= 2 { answers.remove(atOffsets: offsets) }
                    }
                    if answers.count < 20 {
                        Button("Добавить вариант") { answers.append("") }
                    }
                }
                Toggle(String(localized: "Показать результаты только после завершения"), isOn: $hideResults)
                Text("Один вариант ответа. Голосование не анонимное.")
                if failed { Text("Не удалось создать опрос. Проверьте соединение и права в комнате.").foregroundStyle(.red) }
            }
            .disabled(busy)
            .navigationTitle("Новый опрос")
            .navigationBarTitleDisplayMode(.inline)
            .interactiveDismissDisabled(busy)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Отмена") { dismiss() }.disabled(busy)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Создать") { submit() }.disabled(!valid || busy)
                }
            }
        }
    }

    private func submit() {
        busy = true
        failed = false
        Task {
            defer { busy = false }
            do {
                try await Task.detached { [session, room, question, answers, hideResults] in
                    try session.createPoll(id: room, question: question, answers: answers, hideResults: hideResults)
                }.value
                dismiss()
            } catch { failed = true }
        }
    }
}

struct PollCard: View {
    let session: Session
    let room: String
    let event: String
    let poll: Poll
    let mine: Bool
    @State private var busy = false
    @State private var failed = false
    @State private var confirmEnd = false

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(poll.closed ? String(localized: "Опрос завершён") : poll.hidden ? String(localized: "Результаты после завершения") : String(localized: "Голоса видны участникам"))
                .font(.caption).foregroundStyle(.secondary)
            ForEach(poll.choices, id: \.id) { choice in
                Button {
                    submit(choice.id)
                } label: {
                    HStack {
                        Image(systemName: choice.selected ? "checkmark.circle.fill" : "circle")
                            .accessibilityHidden(true)
                        Text(verbatim: choice.text).multilineTextAlignment(.leading)
                        Spacer()
                        if !poll.hidden { Text(String(choice.votes)).monospacedDigit() }
                    }.padding(.vertical, 6)
                }.accessibilityAddTraits(choice.selected ? .isSelected : []).disabled(poll.closed)
            }
            if mine && !poll.closed {
                Button("Завершить опрос") { confirmEnd = true }
                    .confirmationDialog("Завершить опрос?", isPresented: $confirmEnd, titleVisibility: .visible) {
                        Button("Завершить", role: .destructive) { submit(nil) }
                    }
            }
            if failed { Text("Не удалось изменить опрос.").font(.caption).foregroundStyle(.red) }
        }.disabled(busy)
    }

    private func submit(_ choice: String?) {
        busy = true
        failed = false
        Task {
            defer { busy = false }
            do {
                try await Task.detached { [session, room, event] in
                    if let choice {
                        try session.votePoll(id: room, event: event, choice: choice)
                    } else {
                        try session.endPoll(id: room, event: event)
                    }
                }.value
            } catch { failed = true }
        }
    }
}
