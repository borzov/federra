import SwiftUI
import UniformTypeIdentifiers

struct OrganizationSelection: Identifiable {
    let action: Manage
    var id: Manage { action }
}

struct OrganizationView: View {
    let session: Session
    let start: Manage
    let openChat: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var pages = [Management]()
    @State private var pending: Choice?
    @State private var text = ""
    @State private var busy = false
    @State private var choosePhoto = false
    @State private var error: String?

    var body: some View {
        NavigationStack {
            List {
                if let choice = pending {
                    Section {
                        if let hint = choice.prompt {
                            TextField(hint, text: $text)
                                .textInputAutocapitalization(.never).autocorrectionDisabled()
                        }
                        if let confirmation = choice.confirmation { Text(verbatim: confirmation) }
                        Button("Подтвердить") { run(choice.action, text) }
                            .disabled(choice.prompt != nil && text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    } header: { Text(verbatim: choice.label) }
                } else if let page = pages.last {
                    ForEach(Array(page.rows.enumerated()), id: \.offset) { _, choice in
                        if case .block(let user, true) = choice.action {
                            ContactVerificationLink(session: session, user: user)
                        }
                        if choice.action == .info {
                            Text(verbatim: choice.label).foregroundStyle(.secondary).textSelection(.enabled)
                            if choice.label.hasPrefix("@") || choice.label.hasPrefix("!") {
                                MatrixLinkButton(id: choice.label)
                            }
                        } else {
                            Button {
                                error = nil
                                if choice.prompt != nil || choice.confirmation != nil {
                                    pending = choice
                                    text = ""
                                } else {
                                    run(choice.action)
                                }
                            } label: { Text(verbatim: choice.label) }
                        }
                    }
                }
                if let error {
                    Text(error).foregroundStyle(.red)
                    if pages.isEmpty { Button("Обновить") { run(start) } }
                }
            }
            .id(pages.count)
            .navigationTitle(pages.last?.title ?? String(localized: "Организация"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if pending != nil || pages.count > 1 {
                    ToolbarItem(placement: .topBarLeading) {
                        Button("Назад") {
                            if pending == nil { pages.removeLast() }
                            pending = nil
                            error = nil
                        }
                    }
                }
                ToolbarItem(placement: .topBarTrailing) { Button("Закрыть") { dismiss() } }
            }
            .disabled(busy)
            .overlay { if busy { ProgressView() } }
        }
        .fileImporter(isPresented: $choosePhoto, allowedContentTypes: [.jpeg, .png, .gif, .webP]) { result in
            if case .success(let url) = result { run(.avatar, file: url) }
        }
        .interactiveDismissDisabled(busy)
        .onAppear { if pages.isEmpty { run(start) } }
    }

    private func run(_ action: Manage, _ input: String = "", file: URL? = nil) {
        guard !busy else { return }
        if action == .avatar && file == nil {
            choosePhoto = true
            return
        }
        if case .open(let id) = action {
            openChat(id)
            return
        }
        if case .external(let link) = action, let url = URL(string: link) {
            pending = nil
            openURL(url)
            return
        }
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                let page = try await Task.detached { [session] in
                    let scoped = file?.startAccessingSecurityScopedResource() == true
                    defer { if scoped { file?.stopAccessingSecurityScopedResource() } }
                    return try session.manage(action: action, input: file?.path ?? input)
                }.value
                pending = nil
                if page.rows.isEmpty { pages.removeAll() }
                pages.append(page)
            } catch ChatError.Address {
                self.error = String(localized: "Проверьте имя, Matrix ID или ссылку HTTPS.")
            } catch {
                if let reason = error as? ChatError, reason == .Membership || reason == .MissingRoom {
                    pending = nil
                    pages.removeAll()
                }
                self.error = String(localized: "Проверьте соединение и права доступа к комнате.")
            }
        }
    }
}

struct SavedAccounts: View {
    let select: (String) -> Void
    @State private var accounts: [LocalAccount]?
    @State private var failed = false

    var body: some View {
        Section {
            if let accounts {
                ForEach(accounts, id: \.slot) { account in
                    Button { select(account.slot) } label: { Text(verbatim: account.label) }
                }
            } else if failed {
                Text("Не удалось прочитать связку ключей.").foregroundStyle(.red)
            } else {
                ProgressView()
            }
        } header: {
            if accounts?.isEmpty == false { Text("Сохранённые аккаунты") }
        }
        .task {
            do { accounts = try await Task.detached { try savedAccounts() }.value }
            catch { failed = true }
        }
    }
}

private struct ContactVerificationLink: View {
    let session: Session
    let user: String
    @State private var verified: Bool?

    var body: some View {
        NavigationLink {
            VerificationScreen(session: session, target: .contact(user))
        } label: {
            VStack(alignment: .leading) {
                Label("Проверить контакт", systemImage: "checkmark.shield")
                if let verified {
                    Text(verified ? String(localized: "Контакт проверен") : String(localized: "Контакт не проверен"))
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
        }
        .task(id: user) {
            let status = await Task.detached { [session, user] in session.userVerified(userId: user) }.value
            if !Task.isCancelled { verified = status }
        }
    }
}
