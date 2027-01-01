import AuthenticationServices
import UniformTypeIdentifiers
import Security
import SwiftUI

struct Raven: View {
    static let artwork = Bundle.main.path(forResource: "Raven", ofType: "png").flatMap(UIImage.init(contentsOfFile:))
    let size: CGFloat
    var body: some View {
        Image(uiImage: Self.artwork ?? UIImage()).resizable().scaledToFit().frame(width: size, height: size)
            .clipShape(RoundedRectangle(cornerRadius: size * 0.26, style: .continuous))
            .shadow(color: .black.opacity(0.09), radius: 10, y: 6).accessibilityHidden(true)
    }
}

struct OpeningChats: View {
    let reduceMotion: Bool
    @State private var appeared = false
    @State private var waiting = false

    var body: some View {
        VStack(spacing: 22) {
            Raven(size: 76)
                .opacity(reduceMotion || appeared ? 1 : 0.65)
            if !reduceMotion { ProgressView() }
            Text("Открываем чаты…").font(.subheadline).foregroundStyle(.secondary)
                .multilineTextAlignment(.center).padding(.horizontal, 24)
                .opacity(reduceMotion || waiting ? 1 : 0)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color(uiColor: .systemGroupedBackground).ignoresSafeArea())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Открываем чаты…")
        .task {
            guard !reduceMotion else { return }
            withAnimation(.easeOut(duration: 0.18)) { appeared = true }
            do { try await Task.sleep(for: .milliseconds(700)) } catch { return }
            waiting = true
        }
    }
}

enum SessionIssue: Equatable {
    case retry, signIn, revoked

    init(_ error: ChatError) {
        switch error {
        case .Reauthenticate: self = .signIn
        case .Revoked: self = .revoked
        default: self = .retry
        }
    }
}

private struct EntryButton: ButtonStyle {
    var secondary = false
    @Environment(\.isEnabled) private var enabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.font(.headline).padding(.horizontal).padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: 55)
            .foregroundStyle(secondary ? .black : .white)
            .background(secondary ? Color.white.opacity(0.45) : .black, in: Capsule())
            .opacity(!enabled ? 0.45 : configuration.isPressed ? 0.7 : 1)
    }
}

// Older credentials keep their accessibility when only the password is updated.
// Migrate attributes in place before Rust opens the index or any parked device.
func protectSessionItems(service: String = "org.element-native.matrix") throws {
    let scope: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: service]
    let protection = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly as String
    var query = scope
    query[kSecMatchLimit] = kSecMatchLimitAll
    query[kSecReturnAttributes] = true
    var result: CFTypeRef?
    let status = SecItemCopyMatching(query as CFDictionary, &result)
    if status == errSecItemNotFound { return }
    guard status == errSecSuccess, let items = result as? [[CFString: Any]] else { throw ChatError.Storage }
    for item in items {
        guard let account = item[kSecAttrAccount] as? String,
              account == "active-device" || account == "device-index-v1" || UUID(uuidString: account) != nil,
              item[kSecAttrAccessible] as? String != protection else { continue }
        var target = scope
        target[kSecAttrAccount] = account
        let update = [kSecAttrAccessible: protection]
        guard SecItemUpdate(target as CFDictionary, update as CFDictionary) == errSecSuccess else {
            throw ChatError.Storage
        }
        target[kSecReturnAttributes] = true
        var check: CFTypeRef?
        guard SecItemCopyMatching(target as CFDictionary, &check) == errSecSuccess,
              let verified = check as? [CFString: Any],
              verified[kSecAttrAccessible] as? String == protection else { throw ChatError.Storage }
    }
}

@main
struct Messenger: App {
    init() {
        KeyFilePicker.cleanUp()
        initializeLanguage(language: Bundle.main.preferredLocalizations.first ?? "en")
    }
    @AppStorage("chat.theme") private var theme = ChatTheme.system
    @StateObject private var playback = VoicePlayback()
    @UIApplicationDelegateAdaptor(Notifications.self) private var notifications
    var body: some Scene {
        WindowGroup { ProtectedInbox(notifications: notifications).environmentObject(playback).preferredColorScheme(theme.scheme) }
    }
}

struct Draft: Equatable {
    var document: Document
    private var replyRevision = 0
    var reply: String? {
        didSet { if oldValue != reply { replyRevision += 1 } }
    }

    init(text: String = "", reply: String? = nil, html: String? = nil) {
        document = Document(text: text, html: html)
        self.reply = reply
    }

    init(editing post: Post) {
        document = post.spans.isEmpty ? Document(text: post.body, html: nil) : Document.editing(spans: post.spans)
    }

    var text: String {
        get { document.text() }
        set { document = document.updated(text: newValue, caret: UInt64(newValue.utf16.count)) }
    }

    func beginSend(_ busy: inout Bool) -> Bool {
        guard canSubmit(body: text, busy: busy) else { return false }
        busy = true
        return true
    }

    // Every edit produces a new immutable document, even when the user retypes the same text.
    static func == (lhs: Draft, rhs: Draft) -> Bool {
        lhs.document === rhs.document && lhs.reply == rhs.reply && lhs.replyRevision == rhs.replyRevision
    }
}

@MainActor @Observable final class DraftWrites {
    private(set) var failed = false
    var frozen = false
    var pendingSends = 0
    private var waiting = false
    private var dirty = false

    // Keep at most one flush in flight while the user continues typing.
    func observe(_ session: Session) {
        dirty = true
        guard !waiting else { return }
        waiting = true
        Task {
            defer { waiting = false }
            while dirty {
                dirty = false
                do {
                    try await session.waitForDrafts()
                    failed = session.draftWriteFailed()
                } catch { failed = true }
            }
        }
    }
}

struct DraftWarning: View {
    let session: Session
    @Environment(DraftWrites.self) private var writes

    var body: some View {
        if writes.failed {
            HStack {
                Text("Не удалось сохранить черновик.").foregroundStyle(.red)
                Button("Повторить") {
                    do { try session.retryDrafts() }
                    catch { return }
                    writes.observe(session)
                }
            }
        }
    }
}

// Navigation and keyboard snapshots can outlive a profile. Keep the store owner out of them.
@Observable final class ActiveAccount {
    var client: Session? {
        didSet { generation += 1 }
    }
    private(set) var generation = 0
    var transition: Task<Void, Never>?

    func matches(_ session: Session?, generation: Int) -> Bool {
        client === session && self.generation == generation
    }
}

private struct AccountContent<Content: View>: View {
    let account: ActiveAccount
    @ViewBuilder let content: (Session) -> Content

    var body: some View {
        if let client = account.client { content(client) }
    }
}

struct CallHandoff {
    let owner: String
    let call: String
    let route: NoticeRoute?
    let slot: String?
    let notices: Bool

    func matches(owner: String, current: CallInfo?) -> Bool {
        self.owner == owner && current?.id == call && current?.phase.finished == false
    }
}

struct Inbox: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @EnvironmentObject private var lock: AppLock
    @Environment(\.scenePhase) private var phase
    @ObservedObject var notifications: Notifications
    @Environment(\.webAuthenticationSession) private var browser
    @State private var drafts: [String: Draft] = [:]
    @State private var emptyDraft = Draft()
    @State private var writes = DraftWrites()
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var filter = ChatListFilter()
    @State private var profiles: [String: ProfilePhoto] = [:]
    @State private var locations: [String: AccountLocation] = [:]
    @State private var checked = false
    @State private var issue: SessionIssue?
    @State private var confirmForget = false
    @State private var showStart = false
    // Completion handlers outlive the environment snapshot that started the request.
    @State private var sceneActive = false
    @State private var showSearch = false
    @State private var invitation: Chat?
    @State private var selected: Chat?
    @State private var spacePath: [SpaceRoute] = []
    @State private var spaceReturn: OrganizationSelection?
    @State private var showAccount = false
    @State private var showProfiles = false
    @State private var accountsAfterProfile = false
    @State private var handoff: CallHandoff?
    @State private var startingOrRecording = false
    @State private var profileNotices = false
    @State private var returnSlot: String?
    @State private var privacy = ChatPrivacy(tag: nil)
    @State private var organization: OrganizationSelection?
    @State private var confirmLogout = false
    @State private var switchNotice: NoticeRoute?
    @State private var retryNotice: NoticeRoute?

    @State private var pendingDevice: String?
    @State private var pendingContacts = [ContactRequest]()
    @State private var incoming: ContactRequest?
    @State private var connection: Connection?
    @State private var revision = 0
    @State private var activeAccount = ActiveAccount()
    private var session: Session? {
        get { activeAccount.client }
        nonmutating set { activeAccount.client = newValue }
    }
    @State private var account = ""
    @State private var showRecovery = false
    @State private var server = ""
    @State private var target: LoginTarget?
    @State private var password = ""
    @State private var started = false
    @State private var registering = false
    @State private var termsAccepted = false
    @State private var registrationToken = ""
    @State private var rooms: [Chat] = []
    @State private var busy = false
    @State private var failure: String?

    private var inboxContent: some View {
        VStack(spacing: 0) {
            if session != nil, connection != .expired {
                if let first = pendingContacts.first {
                    if pendingContacts.count == 1 {
                        contactButton(first)
                    } else {
                        Menu("Проверить контакт", systemImage: "checkmark.shield") {
                            ForEach(pendingContacts) { contactButton($0) }
                        }.frame(minHeight: 44)
                    }
                }
                TabView(selection: $showAccount) {
                    NavigationStack(path: $spacePath) { AccountContent(account: activeAccount, content: chats) }
                        .safeAreaInset(edge: .bottom) { statusMessages }
                        .background(AccountTabHold { if !busy && !lock.locked { showProfiles = true } })
                        .tabItem { Label("Чаты", systemImage: "bubble.left.and.bubble.right") }.tag(false)
                    NavigationStack {
                        AccountContent(account: activeAccount) { session in
                            Form {
                                Section {
                                    Button {
                                        organization = OrganizationSelection(action: .profile)
                                    } label: {
                                        let profile = profiles[session.accountSlot()]
                                        HStack(spacing: 14) {
                                            Portrait(name: profile?.name ?? session.deviceLabel(), photo: profile?.image, size: 60)
                                            VStack(alignment: .leading, spacing: 4) {
                                                Text(profile?.name ?? String(localized: "Мой профиль")).font(.headline)
                                                Text(verbatim: session.deviceLabel()).font(.footnote).foregroundStyle(.secondary)
                                            }
                                            Spacer()
                                            Image(systemName: "chevron.right").foregroundStyle(.tertiary)
                                        }.foregroundStyle(.primary)
                                    }
                                }
                                Section {
                                    Button { showProfiles = true } label: {
                                        SettingsLabel(title: "Аккаунты", icon: "person.2", color: .blue)
                                    }.buttonStyle(.plain)
                                    NavigationLink {
                                        Form {
                                            NoticeControls(notifications: notifications)
                                            NavigationLink {
                                                Form { KeywordSettings(session: session) }.navigationTitle("Ключевые слова").groupedScreen()
                                            } label: { SettingsLabel(title: "Ключевые слова", icon: "number", color: .orange) }
                                        }.navigationTitle("Уведомления").groupedScreen()
                                    } label: { SettingsLabel(title: "Уведомления", icon: "bell", color: .red) }
                                    NavigationLink { PrivacySettings(session: session, privacy: privacy) } label: {
                                        SettingsLabel(title: "Конфиденциальность", icon: "lock", color: .teal)
                                    }
                                    NavigationLink { AppearanceSettings() } label: { SettingsLabel(title: "Оформление", icon: "paintbrush", color: .purple) }
                                    NavigationLink { StorageSettings(session: session) } label: {
                                        SettingsLabel(title: "Данные и хранилище", icon: "internaldrive", color: .orange)
                                    }
                                }.disabled(busy)
                                Section {
                                    NavigationLink { DevicesView(session: session) } label: { SettingsLabel(title: "Устройства", icon: "desktopcomputer", color: .purple) }
                                    KeySettings(session: session)
                                }.disabled(busy)
                                Section {
                                    LabeledContent("Версия", value: Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "—")
                                    Link("Язык и разрешения", destination: URL(string: UIApplication.openSettingsURLString)!)
                                    Link("Политика конфиденциальности", destination: URL(string: "https://borzov.github.io/FederraApp/privacy.html")!)
                                    Link("Условия использования", destination: URL(string: "https://borzov.github.io/FederraApp/terms.html")!)
                                }
                                logoutButton(session)
                                NavigationLink("Удалить аккаунт") {
                                    AccountDeletion(session: session, busy: $busy) { error in
                                        guard self.session === session else { return }
                                        clearAccount()
                                        if let error {
                                            checked = false
                                            issue = SessionIssue(error)
                                            failure = errorMessage(error: error)
                                        }
                                    }
                                }.disabled(busy)
                            }.groupedScreen()
                        }
                        .navigationTitle("Настройки").navigationBarTitleDisplayMode(.inline)
                    }
                    .safeAreaInset(edge: .bottom) { statusMessages }
                    .background(AccountTabHold { if !busy && !lock.locked { showProfiles = true } })
                    .tabItem { Label("Настройки", systemImage: "gearshape") }.tag(true)
                }
                .sheet(isPresented: $showProfiles) {
                    if let session {
                        AccountPicker(session: session, photos: profiles) { [weak session] action in
                            guard let session, self.session === session else { return }
                            showProfiles = false
                            switch action {
                            case .add: switchProfile()
                            case .open(let slot): switchProfile(slot: slot)
                            case .notices(let slot):
                                if slot == session.accountSlot() { profileNotices = true }
                                else { switchProfile(slot: slot, notices: true) }
                            case .logout(let slot): signOut(session, slot: slot)
                            }
                        }
                    }
                }
                .sheet(isPresented: $profileNotices) {
                    NavigationStack {
                        Form { NoticeControls(notifications: notifications) }
                            .navigationTitle("Уведомления")
                            .toolbar { Button("Готово") { profileNotices = false } }
                    }
                }
                .sheet(item: $incoming) { request in
                    if let session {
                        NavigationStack { VerificationScreen(session: session, target: .incoming(request)) }
                    }
                }
                .fullScreenCover(item: $organization, onDismiss: {
                    if accountsAfterProfile {
                        accountsAfterProfile = false
                        if !lock.locked { showProfiles = true }
                    }
                }) { item in
                    if let session {
                        if case .room(let id) = item.action,
                           let room = rooms.first(where: { $0.id == id && !$0.invited && !$0.space }) {
                            ChatProfile(session: session, room: room, rooms: rooms, online: connection == .online,
                                        people: item.people, openChat: openManagedChat, showSpaces: showSpaces)
                        } else {
                            OrganizationView(session: session, start: item.action, openChat: openManagedChat, showSpaces: showSpaces, accounts: {
                                accountsAfterProfile = true
                                organization = nil
                            }, history: item.history, initial: item.initial, spaceActive: sceneActive && !lock.locked, openSpaceChat: { id, history in
                                let chat = rooms.first { $0.id == id && !$0.invited && !$0.space }
                                let result = SpaceChatOpen.resolve(id: id, from: session, current: self.session,
                                                                   visible: organization?.id == item.id && connection != .expired,
                                                                   active: sceneActive, locked: lock.locked, ready: chat != nil)
                                guard result == .ready, let chat else { return result }
                                let path = history.returningFromChat(id)
                                if !path.isEmpty { spaceReturn = OrganizationSelection(action: item.action, history: path) }
                                organization = nil
                                selected = chat
                                return .ready
                            })
                        }
                    }
                }
                .sheet(isPresented: $showSearch) {
                    if let session {
                        HistorySearchView(account: activeAccount, session: session,
                                          rooms: rooms.filter { !$0.space && !$0.invited },
                                          filters: SearchFilters(text: filter.search)) { chat in
                            showSearch = false
                            selected = chat
                        }
                    }
                }
                .sheet(isPresented: $showStart) {
                    if let session {
                        StartChat(session: session, invitation: invitation, rooms: rooms, online: connection == .online,
                                  revision: revision, preview: { action in
                            guard showStart, ChatPicker.canNavigate(from: session, current: self.session,
                                                                   active: sceneActive, locked: lock.locked) else { return }
                            showStart = false
                            spacePath = [.home, .preview(action)]
                        }) { target, event, chats in
                            guard self.session === session else { return }
                            rooms = chats
                            guard showStart else { return }
                            showStart = false
                            guard ChatPicker.canNavigate(from: session, current: self.session,
                                                         active: sceneActive, locked: lock.locked) else { return }
                            filter.reset()
                            guard let target else { return }
                            if invitation?.space == true, invitation?.id == target {
                                spacePath = [.home, .card(target)]
                                return
                            }
                            guard let room = chats.first(where: { $0.id == target && !$0.invited }) else {
                                failure = String(localized: "Дождитесь синхронизации чата.")
                                return
                            }
                            if room.space {
                                spacePath = [.home, .card(room.id)]
                            } else {
                                notifications.target = event.map { NoticeRoute(room: room.id, tag: nil, event: $0) }
                                selected = room
                            }
                        }
                    }
                }
            } else {
                login.safeAreaInset(edge: .bottom) {
                    if checked && connection != .expired { statusMessages }
                }
            }
        }
    }

    private var inboxWithAlerts: some View {
        inboxContent
        .environment(writes)
        .disabled(writes.frozen)
        .modifier(CallOverlay(session: session, rooms: rooms, openChat: { room in
            showAccount = false
            selected = room
        }, system: notifications.systemCalls, startingOrRecording: $startingOrRecording))
        .id(session.map(ObjectIdentifier.init))
        .onChange(of: selected?.id) { old, current in
            guard old != nil, let location = spaceReturn else { return }
            spaceReturn = nil
            if current == nil && organization == nil && !lock.locked && phase == .active && connection != .expired {
                organization = location
            }
        }
        .onChange(of: lock.locked) { _, locked in
            if locked { activeAccount.transition?.cancel(); showProfiles = false; handoff = nil }
            followNotice()
        }
        .onChange(of: phase, initial: true) { _, phase in
            sceneActive = phase == .active
            if phase != .active { activeAccount.transition?.cancel(); notifications.preview = nil }
            followNotice()
        }
        .onChange(of: busy) { _, _ in followNotice() }
        .onChange(of: showProfiles || profileNotices) { _, visible in
            if !visible { followNotice() }
        }
        .onChange(of: notifications.route) { _, _ in followNotice() }
        .alert("Завершить звонок и сменить аккаунт?", isPresented: Binding(
            get: { handoff != nil }, set: { if !$0 { handoff = nil } }
        ), presenting: handoff) { request in
            Button("Завершить звонок", role: .destructive) {
                guard let session, phase == .active, !lock.locked, !busy, !startingOrRecording,
                      request.route == notifications.route,
                      request.matches(owner: session.accountSlot(), current: session.callInfo()) else { return }
                session.endCall(id: request.call)
                switchProfile(request.route, slot: request.slot, notices: request.notices)
            }
            Button("Отмена", role: .cancel) {
                if notifications.route == request.route { notifications.route = nil }
            }
        }
        .alert("Переключить аккаунт для этого уведомления?", isPresented: Binding(
            get: { switchNotice != nil }, set: { if !$0 { switchNotice = nil } }
        ), presenting: switchNotice) { route in
            Button("Продолжить") { switchProfile(route) }
            Button("Отмена", role: .cancel) {
                if notifications.route == route { notifications.route = nil }
            }
        } message: { route in Text(verbatim: notifications.profiles[route.tag ?? ""] ?? "") }
        .alert("Не удалось открыть уведомление. Проверьте подключение и доступ к чату.", isPresented: Binding(
            get: { retryNotice != nil }, set: { if !$0 { retryNotice = nil } }
        ), presenting: retryNotice) { route in
            Button("Повторить") { notifications.route = route }
            Button("Отмена", role: .cancel) {}
        }
    }

    var body: some View {
        inboxWithAlerts
        .sheet(isPresented: $showRecovery) {
            if let session {
                NavigationStack {
                    BackupView(session: session, restoring: true, prompting: true)
                        .id(ObjectIdentifier(session))
                }
            }
        }
        .task(id: connection == .online && organization == nil && phase == .active && !lock.locked ? session.map(ObjectIdentifier.init) : nil) {
            guard let session, connection == .online, organization == nil, phase == .active, !lock.locked else { return }
            let photo = await loadPortrait { try session.myProfile(request: $0) }
            if !Task.isCancelled, self.session === session, let photo { profiles[session.accountSlot()] = photo }
        }
        .task { if !checked { await restore() } }
        .task(id: session.map(ObjectIdentifier.init)) { await observeSession() }
        .overlay(alignment: .top) {
            if busy && checked { ProgressView() }
            else if !busy, phase == .active, !lock.locked, let notice = notifications.preview, let tag = notifications.settings?.tag {
                Button {
                    notifications.receive(NoticeRoute(room: notice.room, tag: tag, event: notice.event))
                } label: {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(verbatim: notice.title).font(.headline).lineLimit(1)
                        Text(verbatim: notice.body).lineLimit(2)
                    }
                    .padding().frame(maxWidth: .infinity, alignment: .leading)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
                }
                .buttonStyle(.plain).padding(.horizontal)
                .task(id: notice.event) {
                    try? await Task.sleep(for: .seconds(5))
                    if !Task.isCancelled { notifications.preview = nil }
                }
            }
        }
    }

    private func observeSession() async {
        guard let session else { return }
        privacy = ChatPrivacy(tag: session.deviceLabel())
        await notifications.attach(session)
        guard !Task.isCancelled, self.session === session else { return }
        followNotice()
        let feed = session.syncFeed()
        var checkedRecovery = false
        while let state = await feed.next() {
            guard !Task.isCancelled, self.session === session else { break }
            if state == .online && !checkedRecovery {
                checkedRecovery = true
                Task {
                    let needed = try? await Task.detached { try session.needsRecovery() }.value
                    if self.session === session && connection != .expired && needed == true {
                        showRecovery = true
                    }
                }
            }
            connection = state
            pendingDevice = state == .online ? feed.pendingDevice() : nil
            pendingContacts = state == .online ? session.pendingContacts() : []
            if state == .expired {
                incoming = nil
                showRecovery = false
                notifications.reset()
                spaceReturn = nil
                spacePath.removeAll()
                selected = nil
                invitation = nil
                showAccount = false
                showStart = false
                showSearch = false
                organization = nil
                confirmLogout = false
                failure = nil
            }
            if state != .expired {
                let spaceRoom: String? = if case .chat(let room, _) = spacePath.last { room.id } else { nil }
                notifications.present(feed, protected: lock.locked || phase != .active, activeRoom: showAccount || showStart ? nil : selected?.id ?? spaceRoom)
                await refresh(session)
            }
        }
    }

    private func contactButton(_ request: ContactRequest) -> some View {
        Button {
            incoming = request
        } label: {
            Label("Запрос проверки от \(request.userId)", systemImage: "checkmark.shield")
                .font(.callout).padding(.horizontal).frame(minHeight: 44)
        }
    }

    private var statusMessages: some View {
        VStack {
            if let session { DraftWarning(session: session) }
            if !writes.frozen, let pendingDevice, session?.syncFeed().pendingDevice() == pendingDevice {
                Text("Запрос проверки от устройства \(pendingDevice). Откройте «Настройки → Устройства».")
            }
            if connection == .offline {
                Text("Нет связи. Показываем сохранённые сообщения. Повторяем подключение…")
            }
            if let failure { Text(failure).foregroundStyle(.red).padding() }
        }.font(.callout).padding(.horizontal)
    }

    private var welcome: some View {
        GeometryReader { bounds in
            ScrollView {
                VStack(spacing: 12) {
                    Raven(size: 144)
                        .background {
                            ForEach([200, 258], id: \.self) { size in
                                RoundedRectangle(cornerRadius: 78, style: .continuous)
                                    .stroke(.white.opacity(0.4), lineWidth: 1.5)
                                    .frame(width: CGFloat(size), height: CGFloat(size))
                                    .rotationEffect(.degrees(size == 200 ? 22 : -17))
                            }
                        }
                        .padding(.top, 96).padding(.bottom, 52)
                    Text(verbatim: "Federra").font(.system(size: 52, weight: .heavy)).tracking(-2)
                        .accessibilityAddTraits(.isHeader)
                    Text("Ваши люди, ваши разговоры. На любом сервере Matrix.")
                        .font(.title3).multilineTextAlignment(.center).frame(maxWidth: 300)
                    Spacer(minLength: 36)
                    Button("Войти") { registering = false; started = true }
                        .buttonStyle(EntryButton())
                    Button("Создать аккаунт…") { registering = true; started = true }
                        .buttonStyle(EntryButton(secondary: true))
                    Label("Сквозное шифрование", systemImage: "lock")
                        .font(.footnote).padding(.vertical, 12)
                }
                .foregroundStyle(.black)
                .frame(maxWidth: 460, minHeight: bounds.size.height)
                .padding(.horizontal, 26).frame(maxWidth: .infinity)
            }
        }
        .background(LinearGradient(colors: [
            Color(red: 1, green: 0.89, blue: 0.34), Color(red: 1, green: 0.8, blue: 0.03),
            Color(red: 1, green: 0.86, blue: 0.19)
        ], startPoint: .topLeading, endPoint: .bottomTrailing).ignoresSafeArea())
    }

    private func sessionNotice(_ issue: SessionIssue) -> some View {
        GeometryReader { bounds in
            ScrollView {
                VStack(spacing: 16) {
                    Image(systemName: issue == .retry ? "arrow.clockwise.circle" : "lock.shield")
                        .font(.system(size: 42, weight: .medium)).foregroundStyle(.tint)
                        .frame(width: 88, height: 88).background(.tint.opacity(0.1), in: Circle())
                        .accessibilityHidden(true)
                    Text(issue == .revoked ? String(localized: "Сессия завершена") :
                            String(localized: "Вход в Matrix"))
                        .font(.title2.bold()).accessibilityAddTraits(.isHeader)
                    Text(failure ?? String(localized: "На выбранном устройстве потребуется повторный вход."))
                        .foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    Button(issue == .retry ? String(localized: "Повторить") : String(localized: "Войти снова")) {
                        if let session {
                            busy = true
                            Task {
                                defer { busy = false }
                                do {
                                    let soft = try await Task.detached { try session.requiresReauthentication() }.value
                                    clearAccount()
                                    checked = false
                                    self.issue = soft ? .signIn : .revoked
                                } catch { failure = errorMessage(error: .Storage) }
                            }
                        } else if issue == .retry {
                            Task { await restore() }
                        } else {
                            beginSignIn(park: issue == .revoked)
                        }
                    }
                    .buttonStyle(.borderedProminent).controlSize(.large).padding(.top, 8)
                    if session == nil && issue != .signIn {
                        Button("Забыть локальную сессию…", role: .destructive) { confirmForget = true }
                            .frame(minHeight: 44)
                            .confirmationDialog("Локальные ключи станут недоступны. Это действие не завершает активную сессию на сервере.", isPresented: $confirmForget, titleVisibility: .visible) {
                                Button("Забыть на этом устройстве", role: .destructive) { Task { await restore(forget: true) } }
                            }
                    }
                }
                .multilineTextAlignment(.center).frame(maxWidth: 400)
                .padding(28).frame(maxWidth: .infinity, minHeight: bounds.size.height)
            }
        }
        .background(Color(uiColor: .systemGroupedBackground).ignoresSafeArea())
        .disabled(busy)
    }

    private func beginSignIn(park: Bool) {
        guard !busy else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                if park { try await Task.detached { try parkRevokedAccount() }.value }
                issue = park ? nil : .signIn
                failure = nil
                target = nil
                password = ""
                registering = false
                checked = true
                started = true
            } catch { failure = errorMessage(error: .Storage) }
        }
    }

    private var login: some View {
        NavigationStack {
            if session != nil && connection == .expired {
                sessionNotice(.signIn)
            } else if !checked {
                if !busy, let issue { sessionNotice(issue) } else { OpeningChats(reduceMotion: reduceMotion) }
            } else if !started && returnSlot == nil && target == nil {
                welcome.disabled(busy)
            } else {
                Form {
                    VStack(spacing: 12) {
                        Raven(size: 86).padding(.bottom, 6)
                        Text(registering ? String(localized: "Создание аккаунта") : String(localized: "Вход в Federra"))
                            .font(.title.bold()).tracking(-0.7).accessibilityAddTraits(.isHeader)
                        if let target { Text(verbatim: target.account()).font(.subheadline).foregroundStyle(.secondary) }
                        else {
                            Text(registering ? String(localized: "Придумайте имя и выберите сервер Matrix.") :
                                    String(localized: "Используйте свой адрес в сети Matrix."))
                                .font(.subheadline).foregroundStyle(.secondary)
                        }
                    }.multilineTextAlignment(.center).frame(maxWidth: .infinity).listRowBackground(Color.clear)
                    if let target {
                        Section {
                            Label {
                                VStack(alignment: .leading, spacing: 3) {
                                    Text("Сервер Matrix").font(.callout.weight(.medium))
                                    Text(verbatim: target.server()).font(.footnote).foregroundStyle(.secondary).textSelection(.enabled)
                                }
                            } icon: { RowIcon(symbol: "globe", color: .blue) }
                        }
                        Section {
                            Toggle("Я принимаю Условия использования (нулевая терпимость к неприемлемому контенту) и Политику конфиденциальности", isOn: $termsAccepted)
                            Link("Условия использования", destination: URL(string: "https://borzov.github.io/FederraApp/terms.html")!)
                            Link("Политика конфиденциальности", destination: URL(string: "https://borzov.github.io/FederraApp/privacy.html")!)
                        }
                        if registering {
                            Section("Проверьте адрес сервера и задайте новый пароль") {
                                SecureField("Новый пароль", text: $password).textContentType(.newPassword)
                                SecureField("Код приглашения, если нужен", text: $registrationToken)
                                Button("Создать аккаунт и войти") { signIn(sso: false) }
                                    .primaryRow(branded: true).disabled(password.isEmpty || !termsAccepted)
                            }
                            Button("Назад ко входу") {
                                password = ""
                                registrationToken = ""
                                failure = nil
                                registering = false
                            }
                        } else {
                            if target.ssoAvailable() {
                                Button("Войти через браузер") { signIn(sso: true) }.disabled(!termsAccepted)
                            }
                            if target.passwordAvailable() {
                                Section {
                                    SecureField("Пароль", text: $password).textContentType(.password)
                                    Button("Войти") { signIn(sso: false) }
                                        .primaryRow(branded: true).disabled(password.isEmpty || !termsAccepted)
                                } header: {
                                    Text("Перед вводом пароля проверьте адрес сервера.")
                                }
                            } else if !target.ssoAvailable() {
                                Text("Сервер не предлагает поддерживаемых способов входа.")
                            }
                            if issue != .signIn && target.passwordAvailable() {
                                Button("Создать аккаунт…") {
                                    password = ""
                                    failure = nil
                                    registering = true
                                }
                            }
                            Button("Изменить сервер") {
                                password = ""
                                self.target = nil
                                termsAccepted = false
                                failure = nil
                            }
                        }
                    } else {
                        if issue != .signIn {
                            SavedAccounts { slot in Task { await restore(slot: slot) } }
                        }
                        Section {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(verbatim: "Matrix ID").font(.footnote).foregroundStyle(.secondary)
                                TextField("@user:example.org", text: $account)
                                    .textInputAutocapitalization(.never).autocorrectionDisabled().textContentType(.username)
                            }.padding(.vertical, 5)
                        }
                        Section {
                            NavigationLink {
                                Form {
                                    Section {
                                        TextField("Сервер Matrix (необязательно)", text: $server)
                                            .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                                    } footer: {
                                        Text("Введите Matrix ID, например @имя:сервер. Если адрес сервера не указан, Federra найдёт его автоматически. Сессия сохранится на этом устройстве.")
                                    }
                                }.navigationTitle("Сервер Matrix").groupedScreen()

                            } label: {
                                Label {
                                    VStack(alignment: .leading) {
                                        Text("Сервер Matrix")
                                        let domain = server.isEmpty ? account.split(separator: ":", maxSplits: 1).dropFirst().first.map(String.init) : server
                                        Text(verbatim: domain ?? String(localized: "Изменить сервер")).font(.footnote).foregroundStyle(.secondary)
                                    }
                                } icon: { RowIcon(symbol: "globe", color: .blue) }
                            }
                        }
                        Section {
                            Button("Продолжить", action: checkServer)
                                .primaryRow(branded: true).disabled(account.isEmpty)
                        }
                        if issue != .signIn {
                            Button(registering ? String(localized: "Назад ко входу") : String(localized: "Создать аккаунт…")) {
                                registering.toggle()
                                failure = nil
                            }.frame(maxWidth: .infinity)
                        }
                    }
                }
                .groupedScreen().listSectionSpacing(12).contentMargins(.top, 10, for: .scrollContent)
                .disabled(busy)
                .toolbar {
                    if target != nil || returnSlot == nil {
                        ToolbarItem(placement: .topBarLeading) {
                            Button("Назад", systemImage: "chevron.left") {
                                if target == nil {
                                    if issue == .signIn { checked = false }
                                    started = false; registering = false; server = ""; account = ""
                                }
                                password = ""
                                registrationToken = ""
                                termsAccepted = false
                                target = nil
                                failure = nil
                            }.disabled(busy)
                        }
                    } else if let returnSlot {
                        ToolbarItem(placement: .cancellationAction) {
                            Button("Отмена") { Task { await restore(slot: returnSlot) } }.disabled(busy)
                        }
                    }
                }
                .navigationBarTitleDisplayMode(.inline)
                .navigationTitle(Text(verbatim: ""))
            }
        }
    }

    private func openManagedChat(_ id: String) {
        organization = nil
        if let chat = rooms.first(where: { $0.id == id && !$0.invited && !$0.space }) {
            selected = chat
        } else { failure = String(localized: "Дождитесь синхронизации чата.") }
    }

    private func conversation(_ session: Session, _ room: Chat, generation: Int, active: Binding<Chat?>, created: Bool = false) -> some View {
        Conversation(notifications: notifications, privacy: privacy,
                     foreground: !showAccount && !showRecovery && !showStart && !showSearch && incoming == nil, activeRoom: active,
                     session: session, room: room, rooms: rooms, online: connection == .online, revision: revision, organization: $organization, draft: Binding(
            get: { activeAccount.matches(session, generation: generation) ? drafts[room.id] ?? emptyDraft : emptyDraft },
            set: { value in
                guard activeAccount.matches(session, generation: generation), !writes.frozen else { return }
                drafts[room.id] = value
                do {
                    try session.saveDraftRich(id: room.id, text: value.text, reply: value.reply, html: value.document.draftHtml())
                    writes.observe(session)
                } catch { failure = String(localized: "Не удалось сохранить черновик.") }
            }
        ), newlyCreated: created)
        .id(room.id)
        .toolbar(.hidden, for: .tabBar)
    }

    private func chats(_ session: Session) -> some View {
        let visible = filter.visibleRooms(rooms)
        let generation = activeAccount.generation
        return VStack(spacing: 0) {
            HStack {
                DirectorySearch(query: $filter.search, placeholder: "Поиск чатов")
                Button("Поиск везде", systemImage: "text.magnifyingglass") { showSearch = true }
                    .labelStyle(.iconOnly).font(.title2).frame(width: 44, height: 44)
            }.padding(.leading).padding(.trailing, 8)
            HStack(spacing: 0) {
                ChatTabs(selected: $filter.tab, folders: ChatListFilter.folders(in: rooms))
                Button { spacePath = [.home] } label: {
                    Label("Пространства", systemImage: "square.grid.2x2")
                        .font(.subheadline.weight(.medium)).fixedSize().frame(minHeight: 44)
                }
                Button("Папки, архив и пространства", systemImage: "folder") {
                    organization = OrganizationSelection(action: .home)
                }.labelStyle(.iconOnly).frame(width: 44, height: 44).padding(.trailing, 8)
            }
            Divider()
            List(visible, id: \.id) { room in
                Button {
                    if room.invited && room.space {
                        spacePath = [.home, .invites, .preview(.previewSpace(address: room.id, via: []))]
                    } else if room.invited {
                        invitation = room
                        showStart = true
                    } else {
                        selected = room
                    }
                } label: {
                    chatRow(room, session)
                }
                .buttonStyle(.plain)
                .listRowInsets(EdgeInsets(top: 10, leading: 14, bottom: 10, trailing: 14))
                .alignmentGuide(.listRowSeparatorLeading) { _ in 66 }
                .swipeActions(edge: .leading, allowsFullSwipe: false) {
                    if !room.invited {
                        readButton(room, session)
                        favouriteButton(room, session).tint(.orange)
                    }
                }
                .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                    if !room.invited {
                        archiveButton(room, session).tint(.indigo)
                        muteButton(room, session).tint(.gray)
                    }
                }
                .contextMenu {
                    if !room.invited {
                        roomSettings(room, session)
                    }
                }
            }
            .listStyle(.plain)
            .overlay {
                if visible.isEmpty && (!filter.search.isEmpty || filter.tab != .standard(0)) {
                    ContentUnavailableView("Чаты не найдены", systemImage: "bubble.left.and.bubble.right")
                }
            }
            .navigationBarTitleDisplayMode(.inline)
            .navigationTitle("Чаты")
            // SwiftUI can keep the destination closure after a pop and hold the device lock.
            .navigationDestination(item: $selected) { [weak session] room in
                if let session {
                    conversation(session, room, generation: generation, active: $selected)
                }
            }
            .navigationDestination(for: SpaceRoute.self) { [weak session] route in
                if let session {
                    Group {
                        if case .chat(let room, let created) = route {
                            conversation(session, room, generation: generation, active: .constant(spacePath.last == route ? room : nil), created: created)
                        } else {
                            SpacesScreen(session: session, route: route, path: $spacePath, rooms: rooms,
                                         profile: profiles[session.accountSlot()], active: sceneActive && !lock.locked && organization == nil && selected == nil && !showAccount
                                            && !showProfiles && activeAccount.matches(session, generation: generation),
                                         account: { showProfiles = true }, manage: { organization = $0 })
                        }
                    }.id(route)
                }
            }
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button { showProfiles = true } label: {
                        let profile = profiles[session.accountSlot()]
                        HStack(spacing: 4) {
                            Portrait(name: profile?.name ?? session.deviceLabel(), photo: profile?.image, size: 34)
                            Image(systemName: "chevron.down").font(.caption2.bold())
                        }.accessibilityValue(profile?.name ?? session.deviceLabel())
                    }.accessibilityLabel("Сменить или добавить аккаунт").disabled(busy)
                }
                ToolbarItemGroup(placement: .topBarTrailing) {
                    Button("Новый чат", systemImage: "square.and.pencil") {
                        invitation = nil
                        showStart = true
                    }
                }
            }
            .refreshable { [weak session] in
                guard let session else { return }
                session.syncFeed().retry()
                await refresh(session)
            }
        }
    }

    private func restore(forget: Bool = false, slot: String? = nil) async {
        guard !busy else { return }
        busy = true
        if slot != nil { checked = false }
        failure = nil
        defer { busy = false }
        do {
            let (client, cached, saved) = try await Task.detached {
                try protectSessionItems()
                if let slot { try selectAccount(slot: slot) }
                if forget { try forgetLocalDevice() }
                let client = try resumeSession()
                return (client, try client?.cachedChats() ?? [], try client?.savedDrafts() ?? [])
            }.value
            drafts = Dictionary(uniqueKeysWithValues: saved.map { ($0.room, Draft(text: $0.text, reply: $0.reply, html: $0.html)) })
            rooms = cached
            session = client
            if let client {
                restoreLocation(client)
                returnSlot = nil
                target = nil
                password = ""
                account = ""
                server = ""
                registrationToken = ""
                registering = false
                termsAccepted = false
            }
            if client == nil { await notifications.attach(nil) }
            checked = true
            issue = nil
        } catch let error as ChatError {
            issue = SessionIssue(error)
            failure = issue == .revoked ? nil : errorMessage(error: error)
        } catch {
            issue = .retry
            failure = errorMessage(error: .Storage)
        }
    }

    private func checkServer() {
        busy = true
        failure = nil
        let user = account, address = server
        Task {
            defer { busy = false }
            do {
                let discovered = try await Task.detached { try discoverLogin(account: user, server: address) }.value
                if registering && !discovered.passwordAvailable() {
                    registering = false
                    failure = errorMessage(error: .PasswordUnsupported)
                }
                target = discovered
            } catch let error as ChatError {
                failure = errorMessage(error: error)
            } catch { failure = errorMessage(error: .Discovery) }
        }
    }

    private func signIn(sso: Bool) {
        guard !busy, let target else { return }
        busy = true
        failure = nil
        let token = registering ? registrationToken : nil
        registrationToken = ""
        let secret = sso ? "" : password
        password = ""
        Task {
            defer { busy = false }
            do {
                if let token {
                    session = try await Task.detached { try target.register(password: secret, token: token) }.value
                    registering = false
                } else if sso {
                    let attempt = try await Task.detached { try target.beginSso() }.value
                    guard let url = URL(string: attempt.browserUrl()) else { throw ChatError.Sso }
                    let callback = try await browser.authenticate(using: url, callbackURLScheme: "org.element-native.sso")
                    session = try await Task.detached { try attempt.finish(callback: callback.absoluteString) }.value
                } else {
                    session = try await Task.detached { try target.signIn(password: secret) }.value
                }
                self.target = nil
                returnSlot = nil
                account = ""
                server = ""
                issue = nil
            } catch ChatError.Existing {
                if issue == .signIn {
                    failure = errorMessage(error: .AccountMismatch)
                } else {
                    checked = false
                    issue = .retry
                    failure = errorMessage(error: .Existing)
                }
            } catch ASWebAuthenticationSessionError.canceledLogin {
                failure = nil
            } catch let error as ChatError {
                failure = errorMessage(error: error)
            } catch {
                failure = errorMessage(error: sso ? .Sso : .Login)
            }
        }
    }

    private func chatRow(_ room: Chat, _ session: Session) -> some View {
        let large = typeSize.isAccessibilitySize
        let layout = large
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 6))
            : AnyLayout(HStackLayout(spacing: 12))
        return layout {
            if !large {
                ChatAvatar(room: room, session: session, online: connection == .online,
                           revision: room.invited ? nil : session.avatarRevision(roomId: room.id))
            }
            VStack(alignment: .leading) {
                HStack {
                    Text(room.title).font(.callout.weight(.semibold)).lineLimit(large ? nil : 1)
                    if room.alerts == .silent && !room.invited && !room.space {
                        Image(systemName: "bell.slash").font(.caption).foregroundStyle(.secondary)
                            .accessibilityLabel("Уведомления отключены")
                    }
                    if room.favourite {
                        Image(systemName: "star.fill").font(.caption).foregroundStyle(.orange)
                            .accessibilityLabel("Избранное")
                    }
                }
                Group {
                    if room.invited {
                        Text("Приглашение").foregroundStyle(.blue)
                    } else if let draft = drafts[room.id], !draft.text.isEmpty {
                        Text(String(localized: "Черновик · ") + draft.document.preview()).foregroundStyle(.orange)
                    } else if let topic = room.preview ?? room.topic {
                        Text(verbatim: topic).foregroundStyle(.secondary)
                    }
                }.font(.subheadline).lineLimit(large ? 3 : 1)
            }.frame(maxWidth: .infinity, alignment: .leading)
            if room.latest > 0 || room.unread > 0 || room.mentioned || room.markedUnread {
                VStack(alignment: .trailing, spacing: 5) {
                    if room.latest > 0 {
                        TimelineView(.everyMinute) { clock in
                            ChatStamp.label(Date(timeIntervalSince1970: Double(room.latest) / 1000), now: clock.date)
                        }.font(.caption2).foregroundStyle(.secondary).fixedSize()
                    }
                    HStack(spacing: 4) {
                        if room.mentioned && !room.invited {
                            Image(systemName: "at.circle.fill").foregroundStyle(.blue)
                                .accessibilityLabel("Вас упомянули")
                        }
                        if room.unread > 0 {
                            Text(String(room.unread)).font(.caption.bold()).foregroundStyle(.white)
                                .padding(.horizontal, 6).frame(minWidth: 22, minHeight: 22)
                                .background(room.alerts == .silent ? Color.gray : .accentColor, in: Capsule())
                                .accessibilityLabel("Непрочитанных сообщений: \(room.unread)")
                        } else if room.markedUnread {
                            Circle().fill(Color.accentColor).frame(width: 12, height: 12)
                                .accessibilityLabel("Непрочитанные сообщения")
                        }
                    }
                }.layoutPriority(1)
            }
        }.padding(.vertical, 3).contentShape(Rectangle())
    }

    @ViewBuilder
    private func readButton(_ room: Chat, _ client: Session) -> some View {
        if room.unread > 0 {
            Button("Отметить прочитанным", systemImage: "envelope.open") {
                updateRoom(client, reading: room.id) {
                    guard let event = room.latestEvent else { throw ChatError.Receipt }
                    try client.markRead(id: room.id, eventId: event, visibility: .private)
                }
            }.disabled(busy)
        } else {
            Button(room.markedUnread ? String(localized: "Отметить прочитанным") : String(localized: "Пометить непрочитанным"),
                   systemImage: room.markedUnread ? "envelope.open" : "envelope.badge") {
                updateRoom(client) { try client.setUnread(id: room.id, unread: !room.markedUnread) }
            }.disabled(busy)
        }
    }

    private func muteButton(_ room: Chat, _ client: Session) -> some View {
        let muted = room.alerts == .silent
        return Button(muted ? String(localized: "Включить уведомления") : String(localized: "Отключить уведомления"),
                      systemImage: muted ? "bell" : "bell.slash") {
            updateRoom(client) { try client.setAlerts(id: room.id, alerts: muted ? .default : .silent) }
        }.disabled(busy)
    }

    private func archiveButton(_ room: Chat, _ client: Session) -> some View {
        Button(room.archived ? String(localized: "Вернуть из архива") : String(localized: "В архив"), systemImage: "archivebox") {
            updateRoom(client) { _ = try client.manage(action: .archive(id: room.id, enabled: !room.archived), input: "") }
        }.disabled(busy)
    }

    private func favouriteButton(_ room: Chat, _ client: Session) -> some View {
        Button(room.favourite ? String(localized: "Убрать из избранного") : String(localized: "В избранное"),
               systemImage: room.favourite ? "star.slash" : "star") {
            updateRoom(client) { try client.setFavourite(id: room.id, enabled: !room.favourite) }
        }.disabled(busy)
    }

    @ViewBuilder
    private func roomSettings(_ room: Chat, _ client: Session) -> some View {
        Button("Информация о чате", systemImage: "info.circle") {
            organization = OrganizationSelection(action: .room(id: room.id))
        }
        readButton(room, client)
        archiveButton(room, client)
        favouriteButton(room, client)
        Menu("Уведомления", systemImage: "bell") {
            RoomAlertsPicker(selection: Binding(get: { room.alerts }, set: { mode in
                updateRoom(client) { try client.setAlerts(id: room.id, alerts: mode) }
            }))
        }
    }

    private func updateRoom(_ client: Session, reading room: String? = nil,
                            _ change: @escaping @Sendable () throws -> Void) {
        guard session === client, !busy else { return }
        busy = true
        let before = Date()
        Task {
            defer { busy = false }
            do {
                try await Task.detached(operation: change).value
                guard session === client else { return }
                failure = nil
                if let room { await notifications.clearRead(room: room, before: before, for: client) }
                await refresh(client)
            } catch {
                guard session === client else { return }
                failure = room == nil
                    ? String(localized: "Не удалось изменить настройки чата.")
                    : String(localized: "Не удалось отметить чат прочитанным. Проверьте соединение и последнее сообщение.")
            }
        }
    }

    private func followNotice(afterOnlineRefresh: Bool = false) {
        guard let route = notifications.route, handoff == nil, !showProfiles, !profileNotices, !busy, checked, connection != .expired,
              notifications.attached(to: session) else { switchNotice = nil; return }
        switch route.destination(notifications.settings, profiles: notifications.profiles,
                                 unlocked: phase == .active && !lock.locked) {
        case .wait: return
        case .confirm:
            switchNotice = route
            return
        case .reject:
            notifications.route = nil
            return
        case .current: switchNotice = nil
        }
        guard let session else { return }
        if let action = route.action, let event = route.event, let tag = route.tag {
            guard connection != nil else { return }
            notifications.route = nil
            guard connection == .online else { retryNotice = route; return }
            busy = true
            let before = Date()
            Task {
                defer { busy = false }
                guard self.session === session, !lock.locked, phase == .active else {
                    retryNotice = route
                    return
                }
                do {
                    try await Task.detached {
                        try session.applyNotice(tag: tag, room: route.room, event: event, action: action)
                    }.value
                    if action == .read { await notifications.clearRead(room: route.room, before: before, for: session) }
                } catch {
                    if self.session === session { retryNotice = route }
                }
            }
            return
        }
        guard let room = rooms.first(where: { $0.id == route.room && !$0.invited }) else {
            let invited = rooms.contains { $0.id == route.room && $0.space && $0.invited }
            if let preview = route.preview ?? (invited ? Manage.previewSpace(address: route.room, via: []) : nil) {
                notifications.route = nil
                notifications.target = nil
                showAccount = false
                showStart = false
                showSearch = false
                selected = nil
                spacePath = invited ? [.home, .invites, .preview(preview)] : [.home, .preview(preview)]
                return
            }
            if afterOnlineRefresh {
                notifications.route = nil
                retryNotice = route
            }
            return
        }
        notifications.route = nil
        var target = route
        target.firstAttempt = revision
        notifications.target = route.event == nil ? nil : target
        showAccount = false
        showStart = false
        showSearch = false
        filter.reset()
        if room.space {
            notifications.target = nil
            selected = nil
            spacePath = [.home, .card(room.id)]
        } else { selected = room }
    }

    private func showSpaces() {
        guard !lock.locked, sceneActive else { return }
        organization = nil
        selected = nil
        spacePath = [.home]
    }

    private func signOut(_ client: Session, slot: String) {
        guard !busy, session === client, !lock.locked, phase == .active else { return }
        if client.accountSlot() == slot {
            guard !client.switchBlocked() else { failure = errorMessage(error: .Call); return }
            logout(client)
            return
        }
        busy = true
        Task {
            defer { busy = false }
            do {
                try await Task.detached { try client.logoutParked(slot: slot) }.value
                guard session === client else { return }
                profiles[slot] = nil
                locations[slot] = nil
                await notifications.attach(client)
            } catch { failure = errorMessage(error: error as? ChatError ?? .Storage) }
        }
    }

    private func switchProfile(_ route: NoticeRoute? = nil, slot: String? = nil, notices: Bool = false) {
        guard !busy, phase == .active, !lock.locked, connection != .expired else { return }
        if startingOrRecording || notifications.systemCalls?.waitingForSync == true {
            failure = errorMessage(error: .InUse)
            return
        }
        if route == nil { notifications.route = nil }
        if let session, let call = session.callInfo(), !call.phase.finished {
            handoff = CallHandoff(owner: session.accountSlot(), call: call.id, route: route, slot: slot, notices: notices)
            return
        }
        if let route {
            guard notifications.route == route, route.tag != nil else { return }
        } else {
            guard let slot else {
                if let session { logout(session, pause: true) }
                return
            }
            guard let session, slot != session.accountSlot() else { return }
        }
        let previous = session
        let generation = activeAccount.generation
        busy = true
        activeAccount.transition = Task {
            defer {
                activeAccount.transition = nil
                writes.frozen = false
                busy = false
            }
            do {
                let (next, cached, saved) = try await Task.detached {
                    let next: Session
                    if let route, let tag = route.tag {
                        guard let profile = try savedNoticeProfiles(active: previous).first(where: { $0.settings.tag == tag })
                        else { throw ChatError.Notifications }
                        next = profile.session
                        try next.checkNoticeTarget(tag: tag, room: route.room)
                    } else if let previous, let slot {
                        next = try previous.openAccount(slot: slot)
                    } else { throw ChatError.Storage }
                    return (next, try next.cachedChats(), try next.savedDrafts())
                }.value
                guard !Task.isCancelled, activeAccount.matches(previous, generation: generation),
                      notifications.route == route, connection != .expired,
                      phase == .active, !lock.locked, !startingOrRecording,
                      notifications.systemCalls?.waitingForSync != true else { return }
                guard writes.pendingSends == 0 else {
                    failure = errorMessage(error: .InUse)
                    return
                }
                writes.frozen = true
                try await Task.detached {
                    if let tag = route?.tag {
                        try next.activateNotice(active: previous, tag: tag)
                    } else if let previous {
                        try next.activateAccount(active: previous)
                    } else { throw ChatError.Storage }
                }.value
                // The device index has committed. Adopt it even if navigation must wait.
                guard activeAccount.matches(previous, generation: generation) else { return }
                let pending = notifications.route
                let navigate = !Task.isCancelled && phase == .active && !lock.locked && pending == route
                clearAccount(keepRegistration: true)
                drafts = Dictionary(uniqueKeysWithValues: saved.map { ($0.room, Draft(text: $0.text, reply: $0.reply, html: $0.html)) })
                rooms = cached
                session = next
                restoreLocation(next, openRoom: navigate && route == nil)
                profileNotices = navigate && notices
                notifications.route = pending
            } catch {
                guard !Task.isCancelled, activeAccount.matches(previous, generation: generation),
                      notifications.route == route, phase == .active, !lock.locked else { return }
                notifications.route = nil
                if let route { retryNotice = route }
                else { failure = errorMessage(error: error as? ChatError ?? .Storage) }
            }
        }
    }

    private func refresh(_ client: Session) async {
        let requested = revision
        let online = connection == .online
        do {
            let chats = try await Task.detached { try client.cachedChats() }.value
            guard session === client, connection != .expired, revision == requested else { return }
            spacePath.reconcile(previous: rooms, current: chats)
            rooms = chats
            if let selected, !chats.contains(where: { $0.id == selected.id && !$0.invited }) {
                self.selected = nil
            }
            revision += 1
            followNotice(afterOnlineRefresh: online)
        } catch ChatError.Cancelled {
            // A newer sync invalidated these previews.
            return
        } catch {
            guard session === client, revision == requested else { return }
            failure = String(localized: "Не удалось прочитать список чатов")
        }
    }

    private func logoutButton(_ session: Session) -> some View {
        Button("Выйти", role: .destructive) { confirmLogout = true }.disabled(busy)
            .confirmationDialog("Доступ к локальным ключам будет потерян. Проверьте резервную копию.", isPresented: $confirmLogout, titleVisibility: .visible) {
                Button("Выйти", role: .destructive) { logout(session) }
            }
    }

    private func logout(_ client: Session, pause: Bool = false) {
        guard !busy, session === client else { return }
        if writes.pendingSends != 0 || startingOrRecording || client.switchBlocked() || notifications.systemCalls?.waitingForSync == true {
            failure = errorMessage(error: .InUse)
            return
        }
        busy = true
        writes.frozen = true
        Task {
            defer { writes.frozen = false; busy = false }
            do {
                try await Task.detached {
                    if pause { try client.pauseAccount() } else { try client.logout() }
                }.value
                guard session === client else { return }
                clearAccount(keepRegistration: pause)
                if pause { returnSlot = client.accountSlot() }
            } catch { showAccount = false; failure = String(localized: "Выход не выполнен. Повторите попытку.") }
        }
    }

    private func restoreLocation(_ client: Session, openRoom: Bool = true) {
        guard let location = locations.removeValue(forKey: client.accountSlot()) else { return }
        filter.tab = location.tab
        filter.tab.validate(folders: ChatListFilter.folders(in: rooms))
        if openRoom { selected = location.chat(in: rooms) }
    }

    private func clearAccount(keepRegistration: Bool = false) {
        if let session {
            if !keepRegistration { profiles[session.accountSlot()] = nil }
            locations[session.accountSlot()] = keepRegistration
                ? AccountLocation(tab: filter.tab, room: selected?.id) : nil
        }
        showProfiles = false
        handoff = nil
        profileNotices = false
        returnSlot = nil
        retryNotice = nil
        switchNotice = nil
        password = ""
        registrationToken = ""
        target = nil
        server = ""
        started = false
        registering = false
        showStart = false
        confirmLogout = false
        termsAccepted = false
        showSearch = false
        privacy = ChatPrivacy(tag: nil)
        organization = nil
        spaceReturn = nil
        spacePath.removeAll()
        notifications.reset(keepRegistration: keepRegistration)
        showAccount = false
        selected = nil
        invitation = nil
        drafts.removeAll()
        writes.frozen = true
        writes = DraftWrites()
        account = ""
        filter.reset()
        pendingDevice = nil
        pendingContacts = []
        incoming = nil
        connection = nil
        showRecovery = false
        session = nil
        revision += 1
        rooms = []
        failure = nil
    }
}

extension ContactRequest: Identifiable {
    public var id: String { flowId }
}

private struct AttachmentDocument: FileDocument {
    static let readableContentTypes = [UTType.data]
    let data: Data
    init(_ data: Data) { self.data = data }
    init(configuration: ReadConfiguration) throws {
        guard let data = configuration.file.regularFileContents else { throw ChatError.Attachment }
        self.data = data
    }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}

private struct NoticeLookup: Equatable {
    let target: NoticeRoute?
    let revision: Int
}

struct SessionHelp: View {
    let session: Session
    let text: String

    var body: some View {
        VStack {
            Text(verbatim: text)
            HStack {
                NavigationLink("Устройства") { DevicesView(session: session) }
                NavigationLink("Восстановить историю") { BackupView(session: session, restoring: true) }
            }
        }.font(.caption).padding(5)
    }
}

struct Conversation: View {
    @Environment(DraftWrites.self) private var writes
    @EnvironmentObject private var calls: Calls
    @ObservedObject var notifications: Notifications
    @Environment(\.dynamicTypeSize) private var typeSize
    let privacy: ChatPrivacy
    let foreground: Bool
    // The navigation destination can be built before the selection has changed.
    @Binding var activeRoom: Chat?
    @EnvironmentObject private var lock: AppLock
    @Environment(\.scenePhase) private var phase
    @AppStorage("chat.showTyping") private var showTyping = true
    @State private var typingPublisher = TypingPublisher()
    @State private var typingTask: Task<Void, Never>?
    @State private var visibleTail: String?
    @State private var lastRead: String?
    @State private var archive: ArchiveHit?
    @State private var blockedUsers = [String]()
    @State private var searching = false
    @State private var found: String?
    @State private var transfer: Transfer?
    @State private var inspecting: Post?
    @State private var confirmExport = false
    @State private var exporting = false
    @State private var document: AttachmentDocument?
    @State private var filename = ""
    let session: Session
    let room: Chat
    let rooms: [Chat]
    let online: Bool
    @State private var selection = Set<String>()
    @State private var forwarding: MessageBatch?
    @State private var discussion: DiscussionSelection?
    let revision: Int
    @State private var loaded: (page: History, rows: [(index: Int, id: String)])?
    private var history: History? { loaded?.page }
    private var posts: [Post] { history?.posts ?? [] }
    private var pending: [PendingMessage] { history?.pending ?? [] }
    @Binding var organization: OrganizationSelection?
    @Binding var draft: Draft
    @State var timeline: Timeline? = nil
    var newlyCreated = false
    private var hasOlder: Bool { history?.hasOlder ?? false }
    @AppStorage("chat.wallpaper") private var wallpaper = Wallpaper.sky
    @State private var visibleBottom: String?
    @State private var loading = false
    @State private var composing = false
    @State private var sending = false
    @State private var editing: String?
    @State private var editDraft = Draft()
    @State private var pendingDelete: [String]?
    private var canPin: Bool { history?.canPin ?? false }
    @State private var pinTarget: Post?
    @State private var confirmPin = false
    private var firstUnread: String? { history?.firstUnread }
    @State private var seekingUnread = false
    @State private var readTarget: String?
    @State private var confirmRead = false
    @State private var reactionTarget: String?
    @State private var actionID: String?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var actionPost: Post? {
        guard let actionID else { return nil }
        return posts.first { $0.system == nil && $0.id == actionID && !blockedUsers.contains($0.sender) }
    }
    @State private var reactionInformed = false
    @State private var confirmDelete = false
    @State private var failure: String?
    @State private var composerCovered = false
    @State private var mediaCovered = false
    @State private var recordingVoice = false
    @Environment(\.layoutDirection) private var direction
    @Environment(\.dismiss) private var dismiss
    @State private var chatWidth: CGFloat = 320
    @Environment(\.colorScheme) private var scheme
    @State private var nearHead = false
    @State private var stalled = false
    @State private var loadFailed = false
    private var people: RoomPeople? { history?.people }
    @State private var showTrust = false
    @State private var pendingRefresh = false

    private var activity: ChatActivity {
        let covered = composerCovered || mediaCovered || recordingVoice || actionID != nil || organization != nil || archive != nil || discussion != nil || forwarding != nil
            || inspecting != nil || reactionTarget != nil || !selection.isEmpty || showTrust
            || confirmExport || exporting || confirmPin || confirmRead || confirmDelete || loadFailed || calls.coversChat
        return ChatActivity(active: foreground && activeRoom?.id == room.id && phase == .active, locked: lock.locked, online: online,
                            searching: searching, covered: covered)
    }

    private var noticeTarget: NoticeRoute? {
        guard activity.canNavigate, let target = notifications.target, target.room == room.id,
              let settings = notifications.settings, target.matches(settings) else { return nil }
        return target
    }

    private var readTargetID: String? {
        guard privacy.available, let chat = rooms.first(where: { $0.id == room.id }),
              visibleBottom == posts.last?.id, chat.latestEvent != lastRead else { return nil }
        return activity.readTarget(posts: posts, firstUnread: firstUnread, unread: chat.unread,
                                   marked: chat.markedUnread, latest: chat.latestEvent, visible: visibleTail, callEnd: history?.callEnd)
    }

    private var canType: Bool {
        privacy.available && privacy.sendTyping && activity.canPublish && composing && editing == nil
    }

    private func typing(_ started: Bool) {
        guard started || typingTask != nil else { return }
        typingTask?.cancel()
        let task = Task { [typingPublisher, session, room] in
            await typingPublisher.send(started, session: session, room: room.id)
            guard started else { return }
            do { try await Task.sleep(for: .seconds(4)) } catch { return }
            await typingPublisher.send(false, session: session, room: room.id)
        }
        typingTask = started ? task : nil
    }

    @ViewBuilder private var typingLabel: some View {
        if online && showTyping {
            let ids = session.typingUsers(roomId: room.id).filter { !blockedUsers.contains($0) }
            if let first = ids.first {
                let name = people?.names[first] ?? first
                Text(ids.count == 1 ? String(localized: "\(name) печатает…") : String(localized: "Несколько участников печатают…"))
                    .font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
        }
    }

    @ViewBuilder private var messageList: some View {
        let current = rooms.first { $0.id == room.id }
        let badge = current?.unread ?? 0
        let jump = UnreadJump(posts: posts, first: firstUnread, badge: badge, hasOlder: hasOlder)
        let away = visibleBottom != nil && visibleBottom != posts.last?.id
        ScrollViewReader { reader in
            ChatScrollView(reader: reader, bottom: $visibleBottom, last: posts.last?.id) {
                LazyVStack(spacing: 0) {
                    if hasOlder {
                        Group {
                            if stalled || loadFailed {
                                Button("Показать более ранние сообщения") {
                                    Task { await load(older: true) }
                                }.disabled(loading)
                            } else if loading {
                                ProgressView()
                            } else {
                                Color.clear.frame(height: 1)
                            }
                        }
                    }
                    let snapshot = posts
                    let lastMessage = snapshot.last(where: \.acceptsReadReceipt)?.id
                    ForEach(loaded?.rows ?? [], id: \.id) { index, _ in
                        let post = snapshot[index]
                        let unread = post.id == firstUnread
                        let layout = MessageLayout(previous: index > 0 ? snapshot[index - 1] : nil, post: post, unread: unread)
                        VStack(spacing: 4) {
                            if layout.showDate {
                                DayLabel(date: layout.date)
                                    .font(.caption.weight(.semibold)).foregroundStyle(.white)
                                    .padding(.horizontal, 12).padding(.vertical, 4)
                                    .background(Color(red: 0.25, green: 0.35, blue: 0.43).opacity(0.65), in: Capsule()).padding(.vertical, 6)
                            }
                            if unread {
                                Text("Непрочитанные сообщения").font(.caption.bold()).foregroundStyle(.blue)
                                    .frame(maxWidth: .infinity).padding(.vertical, 5).background(.thinMaterial)
                            }
                            Group {
                                if post.system != nil {
                                    let author = people?.names[post.sender] ?? post.sender
                                    HStack(spacing: 5) {
                                        Text(verbatim: "\(author) · \(post.protectedPreview)").multilineTextAlignment(.center)
                                        post.keySourceBadge
                                        Text(layout.date, style: .time)
                                    }
                                    .font(.caption).padding(.horizontal, 12).padding(.vertical, 5)
                                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
                                    .accessibilityElement(children: .combine)
                                } else {
                                    let next = index + 1 < snapshot.count ? snapshot[index + 1] : nil
                                    let last = next.map { !MessageLayout(previous: post, post: $0, unread: $0.id == firstUnread).continued } ?? true
                                    HStack(alignment: .bottom, spacing: 7) {
                                        if !selection.isEmpty {
                                            Image(systemName: selection.contains(post.id) ? "checkmark.circle.fill" : "circle")
                                                .font(.title2).foregroundStyle(.blue)
                                        }
                                        if needsAuthor(post) {
                                            if !last {
                                                Color.clear.frame(width: 32, height: 1)
                                            } else {
                                                Button {
                                                    organization = OrganizationSelection(action: .member(id: room.id, user: post.sender))
                                                } label: {
                                                    RemotePortrait(session: session, room: room.id, user: post.sender,
                                                                   name: people?.names[post.sender] ?? post.sender, size: 32, online: online)
                                                        .padding(6).contentShape(Rectangle()).padding(-6)
                                                }.accessibilityLabel(Text(verbatim: people?.names[post.sender] ?? post.sender))
                                            }
                                        }
                                        bubble(post, layout, reader, last: last)
                                    }
                                    .allowsHitTesting(selection.isEmpty)
                                    .accessibilityHidden(!selection.isEmpty)
                                    .overlay {
                                        if !selection.isEmpty { selectionButton(post) }
                                    }
                                }
                            }
                            .padding(.trailing, jump != nil || away ? 42 : 0)
                            .overlay {
                                if post.id == lastMessage {
                                    Color.clear.allowsHitTesting(false)
                                        .onGeometryChange(for: Bool.self) { proxy in
                                            guard let viewport = proxy.bounds(of: .scrollView) else { return false }
                                            return viewport.height > 0 && proxy.size.height > viewport.minY
                                                && proxy.size.height <= viewport.maxY + 1
                                        } action: { visible in
                                            visibleTail = visible ? post.id : nil
                                        }
                                        .onDisappear { if visibleTail == post.id { visibleTail = nil } }
                                }
                            }
                        }
                        .padding(.top, layout.continued ? 3 : 10)
                        .padding(.bottom, index == snapshot.count - 1 ? 14 : 0)
                    }
                }
                .scrollTargetLayout()
                .onGeometryChange(for: Bool.self) { proxy in
                    guard let viewport = proxy.bounds(of: .scrollView) else { return false }
                    return HistoryEdge.needsPage(top: -viewport.minY, viewport: viewport.height)
                } action: { nearHead = $0 }
                .padding(.horizontal, 10).padding(.top, 5)
            }
            .overlay(alignment: .bottom) {
                if newlyCreated, history != nil, posts.isEmpty, pending.isEmpty, !hasOlder {
                    Text("Вы создали чат. Напишите первое сообщение.").font(.footnote.weight(.medium))
                        .foregroundStyle(.white).padding(.horizontal, 12).padding(.vertical, 8)
                        .background(.black.opacity(0.42), in: Capsule()).padding(.bottom, 20)
                }
            }
            .task(id: nearHead && hasOlder && online && !loading && !stalled && !loadFailed && !seekingUnread) {
                guard nearHead && hasOlder && online && !loading && !stalled && !loadFailed && !seekingUnread else { return }
                do { try await Task.sleep(for: .milliseconds(120)) } catch { return }
                if !loading { await load(older: true) }
            }
            .onChange(of: posts.last?.reactions.isEmpty) { _, _ in followEnd(reader) }
            .onChange(of: posts.first?.id) { old, _ in
                if old != nil, !seekingUnread, let visibleBottom {
                    reader.scrollTo(visibleBottom, anchor: .bottom)
                }
            }
            .task(id: firstUnread) {
                if seekingUnread, let id = firstUnread {
                    visibleBottom = id
                    seekingUnread = false
                }
            }
            .task(id: NoticeLookup(target: noticeTarget, revision: revision)) {
                guard let target = noticeTarget, let event = target.event else { return }
                if posts.contains(where: { $0.id == event }) {
                    found = event
                    reader.scrollTo(event, anchor: .center)
                    notifications.target = nil
                    return
                }
                let context = Timeline(session: session, room: room.id)
                let hit = try? await Task.detached { try context.archiveEvent(event: event) }.value
                guard !Task.isCancelled, noticeTarget == target else { return }
                if let hit {
                    if timeline == nil { timeline = context }
                    found = hit.target
                    archive = hit
                } else if NoticeRoute.shouldWaitForSync(firstAttempt: target.firstAttempt, revision: revision) {
                    return
                }
                notifications.target = nil
            }
            .safeAreaInset(edge: .top, spacing: 0) {
                VStack(spacing: 0) {
                    ChatHeader(room: current ?? room, session: session, online: online, people: people) {
                        organization = OrganizationSelection(action: .room(id: room.id), people: people)
                    } actions: { chatActions }
                    if let sendHelp = people?.sendHelp { SessionHelp(session: session, text: sendHelp) }
                    if let trust = people?.trust {
                        let plain = trust.shield == .unencrypted
                        let warning = plain || trust.shield == .identityChanged || trust.shield == .pinChanged || trust.shield == .unverifiedDevices
                        let detail = plain ? String(localized: "Чат без сквозного шифрования") : trust.detail
                        let compact = trust.shield == .incomplete ? String(localized: "Проверены не все устройства") : String(localized: "Безопасность чата")
                        Button { showTrust = true } label: {
                            HStack(spacing: 8) {
                                Image(systemName: warning || trust.shield == .incomplete ? "exclamationmark.shield" : "lock.shield")
                                    .foregroundStyle(warning ? Color.red : .orange)
                                Text(verbatim: warning ? detail : compact)
                                Image(systemName: "chevron.right").font(.caption2)
                            }
                            .font(.footnote.weight(.medium)).foregroundStyle(warning ? Color.red : .secondary)
                            .padding(.horizontal, 10).padding(.vertical, 5)
                            .frame(maxWidth: .infinity, minHeight: 35).contentShape(Rectangle())
                            .overlay(alignment: .top) { Color.secondary.opacity(0.16).frame(height: 0.5) }
                        }
                        .accessibilityLabel(Text(verbatim: detail))
                        .alert("Безопасность чата", isPresented: $showTrust) {} message: { Text(verbatim: detail) }
                    }
                    if searching, let timeline {
                        MessageSearch(timeline: timeline, show: { hit in
                            found = hit.target
                            if posts.contains(where: { $0.id == hit.target }) {
                                reader.scrollTo(hit.target, anchor: .center)
                            } else { archive = hit }
                        }, found: $found)
                    }
                    if let history, let timeline, !history.pinnedIds.isEmpty {
                        let request = PinRequest(room: room.id, ids: history.pinnedIds,
                                                 missing: history.pinnedRemote, blocked: blockedUsers)
                        PinnedBar(session: session, timeline: timeline, page: history, request: request, online: online) { id in
                            found = id
                            reader.scrollTo(id, anchor: .center)
                        }
                    }
                }
                .frame(maxWidth: .infinity)
                .background(ChatStyle.glass).background(.regularMaterial)
            }
            .background(wallpaper.backdrop)
            .overlay(alignment: .bottomTrailing) { jumpButtons(jump) }
        }
    }

    private var chatWithDialogs: some View {
        messageList
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { chatWidth = $0 }
        .toolbar(.hidden, for: .navigationBar)
        .simultaneousGesture(DragGesture(minimumDistance: 24).onEnded { drag in
            let rtl = direction == .rightToLeft
            let inset = rtl ? chatWidth - drag.startLocation.x : drag.startLocation.x
            let distance = rtl ? -drag.translation.width : drag.translation.width
            if inset < 20, distance > max(70, abs(drag.translation.height) * 2), activity.canNavigate {
                dismiss()
            }
        })
        .sheet(item: $archive) { hit in
            if let timeline { ArchiveView(hit: hit, timeline: timeline, session: session, room: room.id, title: room.title, people: people, allowServer: !room.encrypted) }
        }
        .sheet(item: $discussion) { target in
            DiscussionView(session: session, room: room.id, online: online, target: target, revision: revision,
                           people: people, pending: pending.filter { $0.threadRoot == target.id })
        }
        .sheet(item: $forwarding) { batch in
            ForwardView(session: session, source: room.id, batch: batch, queued: { selection.remove($0) }, rooms: rooms)
        }
        .sheet(item: $inspecting) { post in
            MessageDetails(session: session, room: room.id, post: post, revision: revision, people: people, rooms: rooms)
        }
        .alert("Экспорт чата", isPresented: $confirmExport) {
            Button("TXT") { exportChat(.txt) }
            Button("HTML") { exportChat(.html) }
            Button("JSON") { exportChat(.json) }
            Button("Отмена", role: .cancel) {}
        } message: {
            Text("Доступны только сообщения из кэша этого устройства. История может быть неполной.") +
            Text(verbatim: "\n\n") +
            Text("Файл сохранится вне Federra без шифрования. Его смогут прочитать другие приложения.")
        }
        .fileExporter(isPresented: $exporting, document: document, contentType: .data, defaultFilename: filename) { result in
            if case .failure = result { failure = String(localized: "Не удалось сохранить файл.") }
        }
        .onChange(of: exporting) { if !exporting { document = nil } }
        .confirmationDialog("Изменить закреплённые сообщения для всех?", isPresented: $confirmPin,
                            titleVisibility: .visible, presenting: pinTarget) { post in
            Button(post.pinned ? String(localized: "Открепить") : String(localized: "Закрепить")) { changePin(post) }
            Button("Отмена", role: .cancel) {}
        } message: { post in Text(verbatim: String(post.body.prefix(160))) }
        .confirmationDialog("Отметить весь чат прочитанным?", isPresented: $confirmRead,
                            titleVisibility: .visible, presenting: readTarget) { id in
            Button("Только для меня") { markRead(id, .private) }
            Button("Сообщить участникам") { markRead(id, .public) }
            Button("Отмена", role: .cancel) {}
        } message: { _ in
            Text("Личная отметка видна вам и серверу.")
        }
        .sheet(isPresented: Binding(get: { reactionTarget != nil }, set: { if !$0 { reactionTarget = nil } })) {
            if let post = posts.first(where: { $0.id == reactionTarget }) {
                NavigationStack {
                    VStack {
                        Text(verbatim: post.protectedPreview).lineLimit(1).font(.callout.weight(.medium))
                        Text("Сервер видит реакцию и ID сообщения.").font(.caption).foregroundStyle(.secondary)
                        EmojiGrid(reactions: post.reactions) { key in
                            reactionTarget = nil
                            react(post.id, key: key)
                        }
                    }
                    .navigationTitle("Реакция").navigationBarTitleDisplayMode(.inline)
                    .toolbar { Button("Отмена") { reactionTarget = nil } }
                }
                .presentationDetents([.medium, .large])
            }
        }
        .confirmationDialog(selection.isEmpty ? String(localized: "Удалить сообщение для всех?") : String(localized: "Удалить для всех только свои сообщения?"),
                            isPresented: $confirmDelete, titleVisibility: .visible, presenting: pendingDelete) { ids in
            Button("Удалить для всех", role: .destructive) { deleteMessages(ids) }
            Button("Отмена", role: .cancel) {}
        }
    }

    private var chatContent: some View {
        VStack(spacing: 0) {
            chatWithDialogs
            VStack {
                if let transfer {
                    Button("Отменить загрузку") { transfer.cancel() }
                }
                if loadFailed { Text("Не удалось загрузить сообщения").foregroundStyle(.red) }
                if let failure { Text(failure).foregroundStyle(.red) }
                if !pending.isEmpty {
                    ScrollView {
                        LazyVStack {
                            ForEach(pending, id: \.id) { item in
                                HStack {
                                    Text(item.reason ?? (item.failed ? String(localized: "Не отправлено") : String(localized: "В очереди"))).foregroundStyle(.secondary)
                                    Text(verbatim: (item.threadRoot == nil ? "" : String(localized: "Ветка · ")) + item.body).lineLimit(1)
                                    Spacer()
                                    if item.failed {
                                        Button("Повторить") { change(item, .retry) }
                                    }
                                    Button("Отменить") { change(item, .cancel) }
                                }.font(.callout)
                            }
                        }
                    }
                    .frame(height: min(CGFloat(pending.count) * 34 + (pending.contains { $0.reason != nil } ? 62 : 0), 136))
                    .disabled(sending)
                }
                typingLabel
                if selection.isEmpty { composer } else { batchBar }
            }.padding(.horizontal, 9).padding(.vertical, 8).background(ChatStyle.glass).background(.regularMaterial)
        }
        .allowsHitTesting(actionID == nil)
        .accessibilityHidden(actionID != nil)
        .overlay {
            if let post = actionPost {
                MessageActions(post: post, author: post.mine ? String(localized: "Вы") : people?.names[post.sender] ?? post.sender,
                               canPin: canPin, sending: sending, editing: editing != nil, informed: reactionInformed,
                               close: { actionID = nil }, choose: { perform($0, id: post.id) }, react: { key in
                    guard actionPost?.id == post.id else { return }
                    actionID = nil
                    react(post.id, key: key)
                })
                .id(post.id).transition(.opacity)
            }
        }
    }

    var body: some View {
        chatContent
        .onChange(of: actionPost?.id) { _, id in if id == nil { actionID = nil } }
        .onChange(of: lock.locked) { if lock.locked { actionID = nil } }
        .onChange(of: phase) { if phase != .active { actionID = nil } }
        .onChange(of: draft.text) { _, text in typing(canType && !text.isEmpty) }
        .onChange(of: canType) { _, enabled in if !enabled { typing(false) } }
        .onDisappear { typing(false) }
        .task(id: readTargetID) { await markVisibleRead() }
        .task(id: revision) {
            let blocked = session.blockedUserIds()
            if blockedUsers != blocked {
                blockedUsers = blocked
                archive = nil
                searching = false
                found = nil
            }
            if timeline == nil { timeline = Timeline(session: session, room: room.id) }
            await load(older: false)
        }
    }

    private func markVisibleRead() async {
        guard let target = readTargetID else { return }
        do { try await Task.sleep(for: .milliseconds(500)) } catch { return }
        guard !Task.isCancelled, readTargetID == target else { return }
        let visibility: ReadVisibility = privacy.publicReceipts ? .public : .private
        let before = Date()
        do {
            try await Task.detached { [session, room] in
                try session.markRead(id: room.id, eventId: target, visibility: visibility)
            }.value
            lastRead = target
            await notifications.clearRead(room: room.id, before: before, for: session)
        } catch { return }
    }

    @ViewBuilder private var chatActions: some View {
        Button(searching ? String(localized: "Закрыть поиск") : String(localized: "Поиск"), systemImage: searching ? "xmark" : "magnifyingglass") {
            searching.toggle()
            found = nil
        }
        if room.allowsCalls {
            Group {
                Button("Аудиозвонок", systemImage: "phone") {
                    calls.request = .init(room: room.id, video: false, answer: nil)
                }
                Button("Видеозвонок", systemImage: "video") {
                    calls.request = .init(room: room.id, video: true, answer: nil)
                }
            }.disabled(!online || calls.recording || calls.starting || calls.info != nil)
        }
        Button("Отметить чат прочитанным", systemImage: "checkmark.circle") {
            readTarget = history?.callEnd ?? posts.last(where: \.acceptsReadReceipt)?.id
            confirmRead = readTarget != nil
        }.disabled(!posts.contains(where: \.acceptsReadReceipt) || sending)
        Button("Экспорт чата", systemImage: "square.and.arrow.up") { confirmExport = true }
            .disabled(sending || history == nil)
    }

    @ViewBuilder private var composer: some View {
        if editing != nil {
            HStack {
                Text("Редактирование").font(.callout)
                Spacer()
                Button("Отмена") { editing = nil; editDraft = Draft() }.disabled(sending)
            }
        } else if let reply = draft.reply {
            HStack {
                let original = posts.first { $0.id == reply }
                ReplyPreview(original: original, author: original.flatMap { people?.names[$0.sender] })
                Spacer()
                Button("Отменить ответ", systemImage: "xmark") { draft.reply = nil }.labelStyle(.iconOnly)
            }
        }
        let input = editing == nil ? $draft : $editDraft
        HStack(alignment: .bottom, spacing: 5) {
            if editing == nil {
                MediaMenu(session: session, room: room, timeline: timeline, covered: $mediaCovered,
                          sending: $sending, failure: $failure) {
                    await load(older: false)
                }.disabled(sending)
            }
            ComposerField(mentions: MentionRoom(session: session, room: room.id, online: online), covered: $composerCovered, draft: input, focused: $composing, placeholder: String(localized: "Сообщение"))
                .id(editing)
            if editing == nil && draft.text.isEmpty {
                VoiceButton(session: session, room: room, showing: $recordingVoice) { await load(older: false) }
                    .disabled(sending)
            } else {
                Button(editing == nil ? String(localized: "Отправить") : String(localized: "Сохранить"),
                       systemImage: editing == nil ? "arrow.up.circle.fill" : "checkmark.circle.fill", action: send)
                    .labelStyle(.iconOnly).font(.title).frame(width: 44, height: 44)
                    .disabled(!canSubmit(body: input.wrappedValue.text, busy: sending))
            }
        }
    }

    private func selectionButton(_ post: Post) -> some View {
        let checked = selection.contains(post.id)
        return Button {
            if checked { selection.remove(post.id) } else { selection.insert(post.id) }
        } label: {
            Color.clear.contentShape(Rectangle())
        }
        .accessibilityLabel(Text(verbatim: post.protectedPreview))
        .accessibilityAddTraits(checked ? .isSelected : [])
        .disabled(sending)
    }

    private var batchBar: some View {
        let batch = MessageBatch(posts: posts, selected: selection)
        return HStack {
            Button("Снять выделение", systemImage: "xmark") { selection.removeAll() }
            Spacer()
            Text("Выбрано") + Text(verbatim: " · \(batch.posts.count)")
            Spacer()
            Button("Переслать", systemImage: "arrowshape.turn.up.right") { forwarding = batch }
                .disabled(!batch.canForward)
            Button("Удалить…", systemImage: "trash", role: .destructive) {
                pendingDelete = batch.own
                confirmDelete = true
            }.disabled(batch.own.isEmpty)
        }
        .labelStyle(.iconOnly).buttonStyle(.bordered).controlSize(.large).disabled(sending)
    }

    private func needsAuthor(_ post: Post) -> Bool {
        !post.mine && showAuthor(sender: post.sender, direct: room.direct, peer: people?.directPeer,
                                 joined: people?.joined ?? 0)
    }

    private func messageStatus(_ post: Post, _ layout: MessageLayout) -> some View {
        MessageStatus(session: session, room: room.id, post: post, date: layout.date, people: people)
    }

    private func bubble(_ post: Post, _ layout: MessageLayout, _ reader: ScrollViewProxy, last: Bool) -> some View {
        let color = ChatStyle.author(post.sender, scheme: scheme)
        let shape = UnevenRoundedRectangle(topLeadingRadius: 18, bottomLeadingRadius: last && !post.mine ? 6 : 18,
                                           bottomTrailingRadius: last && post.mine ? 6 : 18, topTrailingRadius: 18)
        return VStack(alignment: .leading, spacing: 3) {
            post.timelineWarning
            if needsAuthor(post) && !layout.continued {
                Text(verbatim: people?.names[post.sender] ?? post.sender).font(.subheadline.weight(.semibold))
                    .foregroundStyle(color).lineLimit(1)
            }
            if let root = post.threadRoot {
                Button("К ветке", systemImage: "bubble.left.and.bubble.right") {
                    discussion = DiscussionSelection(id: root, reply: nil)
                }.font(.caption).disabled(sending)
            } else if post.threadReplies > 0 {
                let label = post.threadUnread > 0 ? String(localized: "Ветка · новых \(post.threadUnread)") : String(localized: "Ветка · ") + String(post.threadReplies)
                Button(label, systemImage: "bubble.left.and.bubble.right") {
                    discussion = DiscussionSelection(id: post.id, reply: nil)
                }.font(.caption).disabled(sending)
            }
            if let id = post.replyTo {
                Button {
                    if posts.contains(where: { $0.id == id }) {
                        found = id
                        reader.scrollTo(id, anchor: .center)
                    } else if let timeline {
                        Task {
                            do {
                                archive = try await Task.detached {
                                    try timeline.archiveEvent(event: id)
                                }.value
                            } catch { failure = String(localized: "Исходное сообщение недоступно") }
                        }
                    }
                } label: {
                    let original = posts.first { $0.id == id }
                    ReplyPreview(original: original, author: original.flatMap { $0.mine ? String(localized: "Вы") : people?.names[$0.sender] }, tint: color)
                        .padding(.vertical, 3)
                }.buttonStyle(.plain)
            }
            if let point = post.coordinates, let url = URL(string: "https://maps.apple.com/?ll=" + point) {
                Link(String(localized: "Открыть на карте · ") + point, destination: url)
            }
            if let name = post.filename {
                if post.media != .document {
                    MediaPreview(session: session, room: room.id, post: post)
                }
                if post.media != .photo && post.media != .sticker && post.media != .video {
                    Button { download(post.id, name: name) } label: {
                        Label(name, systemImage: "arrow.down.doc")
                    }.disabled(sending)
                }
            }
            if post.undecrypted {
                Label { Text(verbatim: post.body) } icon: { Image(systemName: "lock") }
                    .foregroundStyle(.secondary)
            } else if post.filename != post.body {
                if post.reactions.isEmpty && post.poll == nil {
                    ViewThatFits(in: .horizontal) {
                        HStack(alignment: .bottom, spacing: 6) {
                            RichText(post: post, selectable: false).fixedSize(horizontal: true, vertical: true)
                            messageStatus(post, layout).fixedSize()
                        }
                        VStack(alignment: .trailing, spacing: 1) {
                            if post.edited || post.pinned || post.protection == .insecureSource || typeSize.isAccessibilitySize ||
                                post.spans.contains(where: \.spoiler) {
                                RichText(post: post, selectable: false)
                                messageStatus(post, layout)
                            } else {
                                RichText(post: post, selectable: false, reserveTime: layout.date)
                                    .overlay(alignment: .bottomTrailing) { messageStatus(post, layout).fixedSize() }
                            }
                        }
                    }
                } else { RichText(post: post, selectable: false) }
            }
            if let poll = post.poll {
                PollCard(session: session, room: room.id, event: post.id, poll: poll, mine: post.mine)
            }
            if post.undecrypted || post.filename == post.body || !post.reactions.isEmpty || post.poll != nil {
                HStack(alignment: .bottom) {
                    if !post.reactions.isEmpty {
                        ReactionBar(reactions: post.reactions, informed: reactionInformed,
                                    toggle: { react(post.id, key: $0) }, more: { reactionTarget = post.id })
                            .disabled(sending)
                    }
                    messageStatus(post, layout)
                }
            }
        }
        .padding(.horizontal, 11).padding(.vertical, 8)
        .frame(minWidth: 82, alignment: .leading)
        .background {
            shape.fill(found == post.id ? Color.yellow.opacity(0.5) : (post.mine ? outgoingBubble(scheme) : ChatStyle.paper))
                .shadow(color: .black.opacity(0.09), radius: 0.7, y: 0.8)
        }
        .contentShape(shape)
        .accessibilityActions {
            Button("Ответить", systemImage: "arrowshape.turn.up.left") { reply(to: post) }.disabled(!canReply)
            Button("Реакция") { reactionTarget = post.id }.disabled(sending)
            Button("Ещё") { showActions(post.id) }
        }
        .simultaneousGesture(LongPressGesture(minimumDuration: 0.38).onEnded { _ in showActions(post.id) })
        .modifier(SwipeReply(enabled: canReply) { reply(to: post) })
        .frame(maxWidth: typeSize.isAccessibilitySize ? .infinity : min(520, (chatWidth - 20) * 0.81), alignment: post.mine ? .trailing : .leading)
        .frame(maxWidth: .infinity, alignment: post.mine ? .trailing : .leading)
    }

    private func showActions(_ id: String) {
        guard actionID == nil, selection.isEmpty, !lock.locked,
              posts.contains(where: { $0.id == id && !blockedUsers.contains($0.sender) }) else { return }
        composing = false
        withAnimation(reduceMotion ? nil : .easeOut(duration: 0.15)) { actionID = id }
    }

    private func perform(_ action: MessageAction, id: String) {
        guard let post = actionPost, post.id == id, !lock.locked,
              action.enabled(sending: sending, editing: editing != nil),
              MessageAction.primary(for: post, canPin: canPin).contains(action) ||
              MessageAction.additional(for: post).contains(action) else { return }
        actionID = nil
        switch action {
        case .select: selection = [id]
        case .react: reactionTarget = id
        case .moderate:
            organization = OrganizationSelection(action: .message(id: room.id, event: id, user: post.sender))
        case .mention:
            draft.text = appendMention(text: draft.text, sender: post.sender)
            composing = true
        case .reply: reply(to: post)
        case .thread: discussion = DiscussionSelection(id: id, reply: nil)
        case .pin, .unpin:
            pinTarget = post
            confirmPin = true
        case .forward: forwarding = MessageBatch(posts: [post], selected: [id])
        case .details: inspecting = post
        case .edit:
            editing = id
            editDraft = Draft(editing: post)
            composing = true
        case .delete:
            pendingDelete = [id]
            confirmDelete = true
        case .save:
            if let name = post.filename { download(id, name: name) }
        case .copy: UIPasteboard.general.string = post.body
        }
    }

    private var canReply: Bool {
        MessageAction.reply.enabled(sending: sending, editing: editing != nil) && selection.isEmpty
    }

    private func reply(to post: Post) {
        guard canReply else { return }
        if let root = post.threadRoot {
            discussion = DiscussionSelection(id: root, reply: post.id)
        } else {
            draft.reply = post.id
            composing = true
        }
    }

    private func followEnd(_ reader: ScrollViewProxy) {
        if let last = posts.last?.id, visibleBottom == last {
            reader.scrollTo(last, anchor: .bottom)
        }
    }

    private func jumpButtons(_ jump: UnreadJump?) -> some View {
        VStack(spacing: 8) {
            if let jump {
                Button {
                    composing = false
                    if failure == String(localized: "Не найдено") { failure = nil }
                    switch jump {
                    case .message(let id, _):
                        visibleBottom = id
                    case .earlier:
                        seekingUnread = true
                    }
                } label: {
                    VStack(spacing: 1) {
                        Image(systemName: "envelope.badge")
                        Text(String(jump.count)).font(.caption.bold())
                    }
                    .frame(minWidth: 44, minHeight: 44)
                    .background(.regularMaterial, in: Capsule())
                }
                .accessibilityLabel("К первому непрочитанному. Непрочитанных сообщений: \(jump.count)")
                .disabled(loading || seekingUnread)
            }
            if let last = posts.last?.id, visibleBottom != nil, visibleBottom != last {
                Button {
                    visibleBottom = last
                } label: {
                    Image(systemName: "chevron.down").bold().frame(width: 44, height: 44)
                        .background(.regularMaterial, in: Circle())
                }.accessibilityLabel("К последнему сообщению")
            }
        }
        .padding(10)
        .task(id: seekingUnread) {
            guard seekingUnread else { return }
            // Bound each tap even if the server never supplies a read receipt.
            for _ in 0..<3 {
                let previous = posts.first?.id
                await load(older: true)
                if Task.isCancelled || firstUnread != nil { return }
                if loadFailed || !hasOlder || posts.first?.id == previous { break }
            }
            seekingUnread = false
            if !loadFailed { failure = String(localized: "Не найдено") }
        }
    }

    private func load(older: Bool) async {
        guard let timeline else { return }
        if loading {
            pendingRefresh = true
            return
        }
        loading = true

        do {
            let anchor = !older && visibleBottom == posts.last?.id ? nil : posts.first?.id
            let page = try await Task.detached { try timeline.loadAnchored(older: older, anchor: anchor) }.value
            let position = readingPosition(visibleBottom, old: posts, new: page.posts, older: older)
            if let reactionTarget, !page.posts.contains(where: { $0.system == nil && $0.id == reactionTarget }) {
                self.reactionTarget = nil
            }
            let rows = page.posts.enumerated().map { (index: $0.offset, id: $0.element.id) }
            if older {
                stalled = HistoryEdge.stalled(previous: posts.first?.id, next: page.posts.first?.id, more: page.hasOlder)
            } else if page.posts.first?.id != posts.first?.id { stalled = false }
            loaded = (page, rows)
            if !selection.isEmpty { selection.formIntersection(page.posts.lazy.filter { $0.system == nil }.map(\.id)) }
            if position != visibleBottom { visibleBottom = position }
            loadFailed = false
        } catch { loadFailed = true }
        loading = false
        if pendingRefresh {
            pendingRefresh = false
            await load(older: false)
        }
    }

    private func changePin(_ post: Post) {
        guard canPin, posts.contains(where: { $0.id == post.id && $0.pinned == post.pinned }) else { return }
        sending = true
        Task {
            defer { sending = false }
            do {
                try await Task.detached { [session, room] in
                    try session.setPinned(id: room.id, eventId: post.id, enabled: !post.pinned)
                }.value
                failure = nil
            } catch { failure = String(localized: "Проверьте права в чате и соединение.") }
        }
    }

    private func markRead(_ id: String, _ visibility: ReadVisibility) {
        lastRead = id
        sending = true
        Task {
            defer { sending = false }
            do {
                let before = Date()
                try await Task.detached { [session, room] in
                    try session.markRead(id: room.id, eventId: id, visibility: visibility)
                }.value
                await notifications.clearRead(room: room.id, before: before, for: session)
                failure = nil
            } catch { failure = String(localized: "Проверьте соединение и последнее сообщение в чате.") }
        }
    }

    private func react(_ id: String, key: String) {
        guard !sending, let post = posts.first(where: { $0.id == id }) else { return }
        let enabled = !post.reactions.contains { $0.key == key && $0.mine }
        reactionInformed = true
        sending = true
        Task {
            defer { sending = false }
            do {
                try await Task.detached { [session, room] in
                    try session.setReaction(id: room.id, eventId: id, key: key, enabled: enabled)
                }.value
                failure = nil
                await load(older: false)
            } catch { failure = String(localized: "Не удалось изменить реакцию.") }
        }
    }

    private func deleteMessages(_ ids: [String]) {
        sending = true
        Task {
            defer { sending = false }
            do {
                for id in ids {
                    try await Task.detached { [session, room] in
                        try session.deleteMessage(id: room.id, eventId: id)
                    }.value
                    selection.remove(id)
                    if draft.reply == id { draft.reply = nil }
                }
                failure = nil
            } catch { failure = String(localized: "Не удалось удалить сообщение") }
        }
    }

    private func exportChat(_ format: ChatExportFormat) {
        guard !sending else { return }
        sending = true
        Task {
            defer { sending = false }
            do {
                let file = try await Task.detached { [session, room] in
                    try session.exportChat(roomId: room.id, title: room.title, format: format)
                }.value
                document = AttachmentDocument(file.data)
                filename = file.filename
                failure = nil
                exporting = true
            } catch { failure = String(localized: "Не удалось сохранить файл.") }
        }
    }

    private func download(_ event: String, name: String) {
        sending = true
        let request = Transfer()
        transfer = request
        Task {
            defer { sending = false; transfer = nil }
            do {
                let data = try await Task.detached { [session, room] in
                    try request.download(session: session, id: room.id, eventId: event, preview: false)
                }.value
                document = AttachmentDocument(data)
                filename = name
                exporting = true
                failure = nil
            } catch ChatError.Cancelled { failure = nil }
            catch let error as ChatError { failure = errorMessage(error: error) }
            catch { failure = String(localized: "Не удалось скачать файл.") }
        }
    }

    private func change(_ item: PendingMessage, _ action: QueueAction) {
        guard !sending else { return }
        sending = true
        Task {
            defer { sending = false }
            do {
                try await Task.detached { [session, room] in
                    try session.changePending(id: room.id, transaction: item.id, action: action)
                }.value
                failure = nil
            } catch { failure = String(localized: "Не удалось изменить очередь отправки.") }
            await load(older: false)
        }
    }

    private func send() {
        let event = editing
        let sent = event == nil ? draft : editDraft
        guard !writes.frozen, sent.beginSend(&sending) else { return }
        writes.pendingSends += 1
        Task { [writes] in
            defer { writes.pendingSends -= 1; sending = false }
            do {
                try await Task.detached { [session, room] in
                    let html = sent.document.html()
                    if let event {
                        try session.editMessageRich(id: room.id, eventId: event, body: sent.text, html: html)
                    } else {
                        _ = try session.enqueueMessageRich(id: room.id, body: sent.text, replyTo: sent.reply, html: html)
                    }
                }.value
                if let event {
                    if event == editing && sent == editDraft {
                        editing = nil
                        editDraft = Draft()
                    }
                } else if sent == draft {
                    draft = Draft()
                }
                failure = nil
                await load(older: false)
            } catch { failure = String(localized: "Не удалось сохранить сообщение в очереди") }
        }
    }
}
