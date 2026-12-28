import SwiftUI

struct AccountPicker: View {
    let session: Session
    let choose: (String?) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var profiles: [AccountSummary] = []
    @State private var error: String?

    var body: some View {
        NavigationStack {
            List {
                if let error {
                    Text(verbatim: error).foregroundStyle(.secondary)
                } else if profiles.isEmpty {
                    ProgressView()
                }
                ForEach(profiles, id: \.slot) { profile in
                    let active = profile.slot == session.accountSlot()
                    Button {
                        dismiss()
                        if !active { choose(profile.slot) }
                    } label: {
                        HStack(spacing: 12) {
                            Text(verbatim: profile.name.prefix(1).uppercased())
                                .font(.headline).foregroundStyle(.white)
                                .frame(width: 40, height: 40).background(.blue.gradient, in: Circle())
                            VStack(alignment: .leading) {
                                Text(verbatim: profile.name).font(.headline)
                                Text(verbatim: profile.user).font(.subheadline).foregroundStyle(.secondary)
                                if profiles.contains(where: { $0.user == profile.user && $0.slot != profile.slot }) {
                                    Text(verbatim: profile.device).font(.caption).foregroundStyle(.secondary)
                                }
                            }
                            Spacer()
                            if profile.muted {
                                Image(systemName: "bell.slash").foregroundStyle(.secondary)
                                    .accessibilityLabel("Уведомления отключены")
                            }
                            if let unread = profile.unread, unread > 0 {
                                Text(verbatim: String(unread)).font(.caption.bold()).foregroundStyle(.white)
                                    .padding(.horizontal, 7).padding(.vertical, 3).background(.blue, in: Capsule())
                            }
                            if active { Image(systemName: "checkmark").foregroundStyle(Color.accentColor) }
                        }.contentShape(Rectangle())
                    }.buttonStyle(.plain).accessibilityAddTraits(active ? .isSelected : [])
                }
                Button {
                    dismiss()
                    choose(nil)
                } label: { Label("Добавить аккаунт", systemImage: "plus.circle") }
            }
            .navigationTitle("Сохранённые аккаунты").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Отмена") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
        .task {
            do {
                profiles = try await Task.detached { try session.accountProfiles() }.value
            } catch { self.error = errorMessage(error: error as? ChatError ?? .Storage) }
        }
    }
}
