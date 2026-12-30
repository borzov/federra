import SwiftUI

struct AccountPicker: View {
    let session: Session
    let photos: [String: ProfilePhoto]
    enum Action { case add, open(String), notices(String), logout(String) }
    let choose: (Action) -> Void
    @State private var manage = false
    @State private var editing: AccountSummary?
    @State private var name = ""
    @State private var saving = false
    @State private var confirm = false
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
                if let profile = editing {
                    Section {
                        Text(verbatim: profile.user)
                        Text(verbatim: profile.device).font(.caption).foregroundStyle(.secondary)
                        TextField("Название на этом устройстве", text: $name)
                        Button("Сохранить") {
                            let value = name
                            update { try $0.renameAccount(slot: profile.slot, name: value) }
                        }
                    } header: { Text("Название на этом устройстве") }
                    if !profile.expired {
                        Button("Перейти к уведомлениям аккаунта") { choose(.notices(profile.slot)) }
                        Button("Выйти", role: .destructive) { confirm = true }
                            .confirmationDialog("Доступ к локальным ключам будет потерян. Проверьте резервную копию.", isPresented: $confirm, titleVisibility: .visible) {
                                Button("Выйти", role: .destructive) { choose(.logout(profile.slot)) }
                            } message: { Text(verbatim: sessionLabel(profile)) }
                    } else { Button("Войти снова") { choose(.add) } }
                } else {
                    ForEach(profiles.indices, id: \.self) { i in
                        HStack {
                            row(profiles[i])
                            if manage {
                                Button("Выше", systemImage: "chevron.up") { move(i, i-1) }
                                    .disabled(i == 0)
                                Button("Ниже", systemImage: "chevron.down") { move(i, i+1) }
                                    .disabled(i+1 == profiles.count)
                            }
                        }.buttonStyle(.borderless).labelStyle(.iconOnly)
                    }
                    Button { choose(.add) } label: { Label("Добавить аккаунт", systemImage: "plus.circle") }
                    Button(manage ? String(localized: "Готово") : String(localized: "Управление аккаунтами")) {
                        manage.toggle()
                    }
                }
            }
            .disabled(saving)
            .navigationTitle(manage ? String(localized: "Управление аккаунтами") : String(localized: "Аккаунты")).groupedScreen()
            .toolbar { ToolbarItem(placement: .cancellationAction) {
                Button("Отмена") { if editing != nil { editing = nil } else { dismiss() } }.disabled(saving)
            } }
        }
        .interactiveDismissDisabled(saving)
        .presentationDragIndicator(.visible)
        .presentationDetents(manage || editing != nil ? [.large] : [.height(CGFloat(min(profiles.count, 4)) * 68 + 225), .large])
        .task { update { _ in } }
    }

    private func sessionLabel(_ p: AccountSummary) -> String { "\(p.user) · \(p.device)" }

    private func row(_ profile: AccountSummary) -> some View {
        let active = profile.slot == session.accountSlot()
        let saved = photos[profile.slot]
        let local = String(profile.user.dropFirst().prefix { $0 != ":" })
        let display = profile.name == local ? (saved?.name ?? profile.name) : profile.name
        return Button {
            if manage {
                name = profile.name
                editing = profile
            } else if active { dismiss() }
            else { choose(profile.expired ? .add : .open(profile.slot)) }
        } label: {
            HStack(spacing: 12) {
                Portrait(name: display, photo: saved?.image, size: 46)
                VStack(alignment: .leading) {
                    Text(verbatim: display).font(.headline).foregroundStyle(.primary)
                    Text(verbatim: profile.user).font(.subheadline).foregroundStyle(.secondary)
                    if profiles.contains(where: { $0.user == profile.user && $0.slot != profile.slot }) {
                        Text(verbatim: profile.device).font(.caption).foregroundStyle(.secondary)
                    }
                }
                Spacer()
                if profile.expired { Text("Войти снова").font(.caption) }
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

    private func move(_ from: Int, _ to: Int) {
        let first = profiles[from].slot, second = profiles[to].slot
        update { try $0.reorderAccounts(first: first, second: second) }
    }

    private func update(_ change: @escaping @Sendable (Session) throws -> Void) {
        guard !saving else { return }
        saving = true
        error = nil
        let client = session
        Task {
            defer { saving = false }
            do {
                profiles = try await Task.detached {
                    try change(client)
                    return try client.accountProfiles()
                }.value
                editing = nil
            } catch { self.error = errorMessage(error: error as? ChatError ?? .Storage) }
        }
    }
}

// SwiftUI tabItem does not forward long presses. Keep the regular Settings tap.
struct AccountTabHold: UIViewControllerRepresentable {
    let open: () -> Void

    final class Observer: UIViewController, UIGestureRecognizerDelegate {
        var open: (() -> Void)?
        private lazy var hold = UILongPressGestureRecognizer(target: self, action: #selector(held))

        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            hold.delegate = self
            tabBarController?.tabBar.addGestureRecognizer(hold)
        }

        override func viewWillDisappear(_ animated: Bool) {
            hold.view?.removeGestureRecognizer(hold)
            super.viewWillDisappear(animated)
        }

        func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            guard let bar = gestureRecognizer.view as? UITabBar, bar.items?.count == 2,
                  traitCollection.userInterfaceIdiom == .phone else { return false }
            let right = touch.location(in: bar).x >= bar.bounds.midX
            return right == (bar.effectiveUserInterfaceLayoutDirection == .leftToRight)
        }

        @objc private func held() {
            if hold.state == .began { open?() }
        }
    }

    func makeUIViewController(context: Context) -> Observer { Observer() }
    func updateUIViewController(_ observer: Observer, context: Context) { observer.open = open }
}
