import SwiftUI

struct AccountDeletion: View {
    let session: Session
    @Binding var busy: Bool
    let completed: (ChatError?) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var challenge: DeletionChallenge?
    @State private var understood = false
    @State private var password = ""
    @State private var failure: String?

    var body: some View {
        Form {
            SecurityMark(symbol: "trash")
            Text(verbatim: session.deviceLabel()).font(.headline).textSelection(.enabled)
            Text("Аккаунт Matrix будет отключён навсегда, все сеансы завершатся, а локальные ключи этой сессии будут удалены. Мы попросим сервер стереть ваши данные. У других людей могут остаться копии сообщений и файлов.")
            Toggle("Понимаю последствия", isOn: $understood)
            if challenge != nil {
                SecureField("Пароль Matrix", text: $password).textContentType(.password)
            }
            if let failure { Text(failure).foregroundStyle(.red) }
            Button("Отмена", role: .cancel) { dismiss() }
            Section {
                Button("Удалить навсегда", role: .destructive, action: deleteAccount)
                    .disabled(!understood || (challenge != nil && password.isEmpty))
            }
        }
        .navigationTitle("Удалить аккаунт").groupedScreen()
        .disabled(busy)
        .overlay { if busy { ProgressView() } }
        .navigationBarBackButtonHidden(busy)
        .interactiveDismissDisabled(busy)
        .onDisappear { password = ""; challenge = nil }
    }

    private func deleteAccount() {
        guard understood, !busy else { return }
        busy = true
        failure = nil
        let secret = password
        password = ""
        Task {
            defer { busy = false }
            do {
                challenge = try await Task.detached { [session, challenge] in
                    if let challenge {
                        try challenge.confirm(password: secret)
                        return nil as DeletionChallenge?
                    }
                    return try session.deleteAccount()
                }.value
                if challenge == nil { completed(nil) }
            } catch ChatError.DeactivationCleanup {
                completed(.DeactivationCleanup)
            } catch let error as ChatError {
                failure = errorMessage(error: error)
            } catch {
                failure = errorMessage(error: .Deactivation)
            }
        }
    }
}
