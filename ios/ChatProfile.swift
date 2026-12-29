import SwiftUI
import UniformTypeIdentifiers

struct MatrixLinkButton: View {
    let id: String

    var body: some View {
        if let link = matrixToUrl(id: id) {
            Button("Скопировать ссылку", systemImage: "link") { UIPasteboard.general.string = link }
        }
    }
}

struct RoomAlertsPicker: View {
    @Binding var selection: Alerts

    var body: some View {
        Picker("Уведомления", selection: $selection) {
            Text("По умолчанию").tag(Alerts.default)
            Text("Все сообщения").tag(Alerts.all)
            Text("Упоминания и ключевые слова").tag(Alerts.mentions)
            Text("Отключить").tag(Alerts.silent)
        }
    }
}

struct RoomCounts: View {
    let people: RoomPeople
    let online: Bool
    @Environment(\.locale) private var locale

    static func label(_ count: UInt64, language: String?) -> String {
        guard language == "ru" else { return "\(String(localized: "Участники")) · \(count)" }
        let plural = (11...14).contains(count % 100) ? 0 : count % 10
        let noun = plural == 1 ? "участник" : (2...4).contains(plural) ? "участника" : "участников"
        return "\(count) \(noun)"
    }

    var body: some View {
        HStack(spacing: 4) {
            Text(verbatim: Self.label(people.joined, language: locale.language.languageCode?.identifier))
                .layoutPriority(1)
            if let count = people.online, online {
                ViewThatFits(in: .horizontal) {
                    Text(verbatim: "· \(count) " + String(localized: "В сети").lowercased())
                        .fixedSize(horizontal: true, vertical: false)
                    Color.clear.frame(width: 0, height: 0)
                }
            }
        }.foregroundStyle(.secondary).lineLimit(1)
    }
}

struct ChatProfile: View {
    let session: Session
    let room: Chat
    let rooms: [Chat]
    let online: Bool
    let people: RoomPeople?
    let openChat: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @EnvironmentObject private var calls: Calls
    @State private var searching = false
    @State private var recent = [Post]()
    @State private var trust: RoomTrust?
    @State private var checkingTrust = false
    @State private var gallery = false

    @Environment(\.dynamicTypeSize) private var textSize

    @State private var rights: GroupPermissions?
    @State private var loadedPeople: RoomPeople?
    @State private var peopleFailed = false
    @State private var attempt = 0
    private var members: RoomPeople? { people ?? loadedPeople }
    private var resolvingContact: Bool { room.direct && members == nil }
    private var profileTitle: LocalizedStringKey {
        if resolvingContact { return "Информация о чате" }
        return peer == nil ? "О группе" : "Контакт"
    }
    private var peer: String? { room.direct && members?.joined == 2 ? members?.directPeer : nil }
    private var hasWarning: Bool { trust?.shield == .identityChanged || trust?.shield == .pinChanged }
    private var securityDetail: String? {
        if !room.encrypted { return String(localized: "Чат без сквозного шифрования") }
        if hasWarning { return trust?.detail }
        if trust?.shield == .incomplete || trust?.shield == .unverifiedDevices {
            return String(localized: "Проверены не все устройства")
        }
        return String(localized: "Зашифрованный чат")
    }

    @State private var destination: OrganizationSelection?
    @State private var archive: ArchiveHit?
    @State private var found: String?
    @State var timeline: Timeline? = nil
    @State private var saving = false
    @State private var failed = false
    @State private var alerts: Alerts?

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                ProfileBar(title: profileTitle) {
                    if let rights, !resolvingContact, peer == nil, rights.avatar || rights.topic || rights.name {
                        NavigationLink {
                            Form {
                                GroupDetails(session: session, room: room, rights: rights, denied: { self.rights = nil })
                            }.navigationTitle("Редактировать группу").groupedScreen()
                        } label: {
                            Label("Редактировать группу", systemImage: "pencil").labelStyle(.iconOnly)
                                .font(.title3).frame(width: 44, height: 44).background(ChatStyle.paper, in: Circle())
                        }
                    } else { Color.clear }
                }
                ScrollView {
                    VStack(spacing: 17) {
                        profileHeader
                        shortcuts
                        if failed { Text("Не удалось изменить настройки чата.").foregroundStyle(.red) }
                        if searching, let timeline {
                            MessageSearch(timeline: timeline, show: { archive = $0 }, found: $found)
                        }
                        InsetCard {
                            if let peer {
                                Text(verbatim: peer).textSelection(.enabled).padding(15)
                                NavigationLink { VerificationScreen(session: session, target: .contact(peer)) } label: {
                                    ProfileRow(title: "Проверить контакт", symbol: "checkmark.shield")
                                }
                            } else if let topic = room.topic, !topic.isEmpty {
                                Text(verbatim: topic).font(.callout).lineSpacing(2).textSelection(.enabled)
                                    .frame(maxWidth: .infinity, alignment: .leading).padding(15)
                            }
                            if peer != nil || room.topic?.isEmpty == false { Divider() }
                            NavigationLink { security } label: {
                                ProfileRow(title: "Шифрование", symbol: room.encrypted ? "checkmark.shield" : "lock.open",
                                           color: .orange, detail: securityDetail, warning: hasWarning || !room.encrypted)
                            }
                        }
                        if peopleFailed {
                            Button("Повторить", systemImage: "arrow.clockwise") { attempt += 1 }.foregroundStyle(.tint)
                        }
                        if peer == nil { roomControls }
                        InsetCard {
                            Button { gallery = true } label: {
                                ProfileRow(title: "Медиа и файлы", symbol: "photo.on.rectangle", color: .purple)
                            }.disabled(timeline == nil)
                            if !recent.isEmpty {
                                HStack(spacing: 2) {
                                    ForEach(recent, id: \.id) { post in
                                        MediaPreview(session: session, room: room.id, post: post, tile: true)
                                    }
                                    ForEach(recent.count..<3, id: \.self) { _ in Color.clear.aspectRatio(1, contentMode: .fit) }
                                }
                            }
                        }
                        InsetCard {
                            if let timeline {
                                NavigationLink { RoomPins(session: session, timeline: timeline, room: room.id) } label: {
                                    ProfileRow(title: "Закреплённые", symbol: "pin")
                                }
                                Divider().padding(.leading, 14)
                            }
                            Button { destination = OrganizationSelection(action: .spaces) } label: {
                                ProfileRow(title: "Пространства", symbol: "square.grid.2x2")
                            }
                            Divider().padding(.leading, 14)
                            Button { destination = OrganizationSelection(action: .room(id: room.id)) } label: {
                                ProfileRow(title: "Управление", symbol: "slider.horizontal.3")
                            }
                        }
                        if peer != nil { roomControls }
                        MatrixLinkButton(id: room.id).foregroundStyle(.tint)
                    }.buttonStyle(.plain).padding(.horizontal, 16).padding(.bottom, 18)
                }
            }
            .background(ChatStyle.surface).toolbar(.hidden, for: .navigationBar)
            .task(id: room.id) {
                rights = try? await Task.detached { [session, room] in try session.groupPermissions(id: room.id) }.value
            }
            .task(id: attempt) {
                peopleFailed = false
                let source = timeline ?? Timeline(session: session, room: room.id)
                timeline = source
                if people == nil {
                    let page = try? await Task.detached { try source.loadAnchored(older: false, anchor: nil) }.value
                    guard !Task.isCancelled else { return }
                    loadedPeople = page?.people
                    peopleFailed = page == nil
                }
                let photos = try? await Task.detached { try source.galleryPage(before: nil, filter: .visual) }.value
                guard !Task.isCancelled else { return }
                recent = Array((photos ?? []).prefix(3))
            }
            .task(id: online) { await checkTrust() }
            .sheet(isPresented: $gallery) {
                if let timeline { MediaGallery(session: session, room: room.id, timeline: timeline) }
            }
            .sheet(item: $archive) { hit in
                if let timeline { ArchiveView(hit: hit, timeline: timeline) }
            }
            .sheet(item: $destination) { item in
                OrganizationView(session: session, start: item.action, openChat: openChat)
            }
        }
    }

    private var profileHeader: some View {
        VStack(spacing: 9) {
            ChatAvatar(room: room, session: session, online: online,
                       revision: session.avatarRevision(roomId: room.id), size: 94)
                .shadow(color: .black.opacity(0.11), radius: 4, y: 1)
            Text(verbatim: room.title).font(.title2.bold()).tracking(-0.5).multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
            if let peer {
                let status = online ? session.syncFeed().contactActivity(users: [peer])[peer] : nil
                ContactStatus(activity: status).font(.subheadline).foregroundStyle(.secondary)
            } else if let people = members, people.joined > 0 {
                RoomCounts(people: people, online: online).font(.subheadline)
            }
        }.padding(.vertical, 4)
    }

    private var shortcuts: some View {
        let link = matrixToUrl(id: room.id).flatMap(URL.init(string:))
        let count = peer != nil ? (room.allowsCalls ? 4 : 2) : 2 + (room.allowsCalls ? 1 : 0) + (link == nil ? 0 : 1)
        let columns = textSize.isAccessibilitySize ? 1 : textSize >= .xxLarge ? 2 : count
        let unavailable = !online || calls.recording || calls.starting || calls.info != nil
        return LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 7), count: columns), spacing: 7) {
            if peer != nil {
                Button { openChat(room.id) } label: { ShortcutLabel(title: "Сообщение", symbol: "bubble.left") }
            }
            if room.allowsCalls {
                if peer != nil {
                    Button { call(video: false) } label: { ShortcutLabel(title: "Звонок", symbol: "phone") }.disabled(unavailable)
                    Button { call(video: true) } label: { ShortcutLabel(title: "Видео", symbol: "video") }.disabled(unavailable)
                } else {
                    Menu {
                        Button("Аудиозвонок", systemImage: "phone") { call(video: false) }
                        Button("Видеозвонок", systemImage: "video") { call(video: true) }
                    } label: { ShortcutLabel(title: "Звонок", symbol: "phone") }.disabled(unavailable)
                }
            }
            Menu {
                RoomAlertsPicker(selection: Binding(get: { alerts ?? room.alerts }, set: setAlerts)).pickerStyle(.inline)
            } label: {
                ShortcutLabel(title: "Звук", symbol: (alerts ?? room.alerts) == .silent ? "bell.slash" : "bell")
            }.disabled(saving)
            if peer == nil {
                Button { searching.toggle() } label: { ShortcutLabel(title: "Поиск", symbol: "magnifyingglass") }
                if let link {
                    ShareLink(item: link) { ShortcutLabel(title: "Ссылка", symbol: "square.and.arrow.up") }
                }
            }
        }
    }

    private var roomControls: some View {
        InsetCard {
            Button { destination = OrganizationSelection(action: .members(id: room.id)) } label: {
                ProfileRow(title: "Участники и роли", symbol: "person.2", color: .teal,
                           value: members.map { String($0.joined) })
            }
            Divider().padding(.leading, 14)
            NavigationLink {
                RoomSettingsView(session: session, room: room, rooms: rooms, openChat: openChat, rights: $rights)
            } label: { ProfileRow(title: "Настройки комнаты", symbol: "gearshape", color: .gray) }
        }
    }

    private var security: some View {
        Form {
            SecurityMark(symbol: "exclamationmark.shield", color: hasWarning ? .orange : .blue)
            if checkingTrust { ProgressView() }
            else if let trust {
                Text(verbatim: trust.detail)
                ForEach(trust.unsignedUsers, id: \.self) { user in
                    NavigationLink {
                        VerificationScreen(session: session, target: .contact(user))
                    } label: { Text(verbatim: user) }
                }
            } else { Text("Список недоступен") }
            DisclosureGroup("Адрес комнаты") {
                Text(verbatim: room.id).font(.caption).textSelection(.enabled)
                MatrixLinkButton(id: room.id)
            }
        }.navigationTitle("Шифрование").groupedScreen().task { await checkTrust() }
    }

    private func call(video: Bool) {
        dismiss()
        calls.request = .init(room: room.id, video: video, answer: nil)
    }

    private func checkTrust() async {
        guard !checkingTrust else { return }
        checkingTrust = true
        defer { checkingTrust = false }
        trust = try? await Task.detached { [session, room] in try session.roomTrust(roomId: room.id) }.value
    }

    private func setAlerts(_ mode: Alerts) {
        guard !saving else { return }
        saving = true
        failed = false
        Task {
            defer { saving = false }
            do {
                try await Task.detached { [session, room] in try session.setAlerts(id: room.id, alerts: mode) }.value
                alerts = mode
            } catch { failed = true }
        }
    }
}

extension RoomOptions {
    var published: [String] { (main.map { [$0] } ?? []) + self.public }
    var unpublished: [String] { (local ?? []).filter { !published.contains($0) } }

    func spaceIDs(in rooms: [Chat]) -> [String] {
        allowedSpaces + rooms.filter { $0.space && !$0.invited && !allowedSpaces.contains($0.id) }.map(\.id)
    }
}

private struct RoomSettingsView: View {
    let session: Session
    let room: Chat
    let rooms: [Chat]
    let openChat: (String) -> Void
    @State private var members = false
    @State private var options: RoomOptions?
    @Binding var rights: GroupPermissions?
    @State private var busy = false
    @State private var failure: String?
    @State private var address = ""
    @State private var pending: RoomChange?
    @State private var warning = ""
    @State private var confirming = false

    var body: some View {
        Form {
            if let failure {
                Text(failure).foregroundStyle(.red)
                Button("Обновить") { apply(nil) }
            }
            if let options {
                Section {
                    if let rights, rights.avatar || rights.topic || rights.name {
                        NavigationLink {
                            Form { GroupDetails(session: session, room: room, rights: rights, denied: resetAccess) }
                                .navigationTitle("Редактировать группу").groupedScreen()
                        } label: {
                            HStack {
                                ChatAvatar(room: room, session: session, online: true, revision: session.avatarRevision(roomId: room.id))
                                VStack(alignment: .leading) {
                                    Text(verbatim: room.title).font(.headline).lineLimit(2)
                                    Text("Редактировать группу").font(.footnote).foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                    NavigationLink {
                        rulePage("Доступ") { access(options) }
                    } label: { SettingsLabel(title: "Доступ", icon: "key", color: .green) }
                    NavigationLink {
                        rulePage("Адреса") { addresses(options) }
                    } label: { SettingsLabel(title: "Адреса", icon: "at", color: .blue) }
                    Button { members = true } label: {
                        SettingsLabel(title: "Участники и роли", icon: "person.2", color: .teal)
                    }.buttonStyle(.plain)
                }
                Section("Сквозное шифрование") {
                    if options.encrypted {
                        Label("Зашифрованный чат", systemImage: "lock")
                        Text("Правило передачи ключей на этом устройстве действует для всех комнат.").font(.caption).foregroundStyle(.secondary)
                    } else if options.canEncrypt {
                        Button("Включить шифрование") { request(.enableEncryption, options) }.disabled(options.history == "world_readable")
                    } else { Text("Чат без сквозного шифрования") }
                }
            }
        }
        .navigationTitle("Настройки комнаты").groupedScreen()
        .sheet(isPresented: $members) {
            OrganizationView(session: session, start: .members(id: room.id), openChat: openChat)
        }
        .disabled(busy)
        .overlay { if busy { ProgressView() } }
        .onAppear { if options == nil { apply(nil) } }
        .alert("Подтвердить", isPresented: $confirming, presenting: pending) { change in
            Button("Подтвердить") { apply(change) }
            Button("Отмена", role: .cancel) { pending = nil }
        } message: { _ in Text(verbatim: warning) }
    }

    private func rulePage<Contents: View>(_ title: LocalizedStringKey, @ViewBuilder content: () -> Contents) -> some View {
        Form {
            if let failure { Text(failure).foregroundStyle(.red) }
            content()
        }
        .navigationTitle(title).groupedScreen()
        .disabled(busy).overlay { if busy { ProgressView() } }
        .alert("Подтвердить", isPresented: $confirming, presenting: pending) { change in
            Button("Подтвердить") { apply(change) }
            Button("Отмена", role: .cancel) { pending = nil }
        } message: { _ in Text(verbatim: warning) }
    }

    @ViewBuilder private func access(_ o: RoomOptions) -> some View {
        Section("Доступ") {
            Picker("Кто может вступить", selection: Binding(get: { o.access }, set: { request(.access(rule: $0), o) })) {
                ForEach(o.accessRules, id: \.self) {
                    Text(verbatim: roomRuleLabel(rule: $0)).tag($0)
                }
            }.disabled(!o.canAccess || o.history == "world_readable")
            if o.history == "world_readable" {
                Text("Чтобы изменить доступ или включить шифрование, сначала ограничьте историю участниками.").font(.caption)
            }
            Picker("Кто может читать историю?", selection: Binding(get: { o.history }, set: { request(.history(visibility: $0), o) })) {
                ForEach(o.historyRules, id: \.self) {
                    Text(verbatim: roomRuleLabel(rule: $0)).tag($0)
                }
            }.disabled(!o.canHistory)
            if let listed = o.listed {
                Toggle("Показывать в каталоге", isOn: Binding(get: { listed }, set: { apply(.directory(listed: $0)) }))
                    .disabled(!o.canAddress || (!listed && o.access != "public"))
                if !listed && o.access != "public" { Text("Для публикации откройте доступ всем.").font(.caption) }
            } else { Text("Каталог недоступен").foregroundStyle(.secondary) }
        }
        let spaces = o.spaceIDs(in: rooms).filter { $0 != room.id }
        if !spaces.isEmpty && (o.canChooseSpaces || !o.allowedSpaces.isEmpty) {
            Section("Участники пространств") {
                Text("Участники выбранных пространств могут вступить без приглашения.").font(.caption).foregroundStyle(.secondary)
                ForEach(spaces, id: \.self) { id in
                    Toggle(isOn: Binding(get: { o.allowedSpaces.contains(id) },
                                         set: { request(.space(id: id, allowed: $0), o) })) {
                        if let space = rooms.first(where: { $0.id == id }) { Text(verbatim: space.title) }
                        Text(verbatim: id).font(.caption)
                    }.disabled(!o.canAccess || !o.canChooseSpaces || o.history == "world_readable")
                }
            }
        }
    }

    @ViewBuilder private func addresses(_ o: RoomOptions) -> some View {
        Section("Адреса") {
            LabeledContent("Основной адрес", value: o.main ?? String(localized: "Не указан"))
            ForEach(o.published, id: \.self) { alias in
                Menu {
                    MatrixLinkButton(id: alias)
                    if o.canAddress {
                        Button(alias == o.main ? String(localized: "Снять основной") : String(localized: "Сделать основным")) {
                            apply(.main(address: alias == o.main ? nil : alias))
                        }
                        Button("Скрыть") { apply(.unpublish(address: alias)) }
                    }
                } label: { Text(verbatim: alias) }
            }
            if o.canAddress {
                TextField("Адрес комнаты", text: $address).textInputAutocapitalization(.never).autocorrectionDisabled()
                Group {
                    Button("Добавить локальный") { apply(.addLocal(address: address)) }
                    Button("Опубликовать существующий") { apply(.publish(address: address)) }
                }.disabled(address.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        Section("Локальные адреса") {
            LabeledContent("Сервер", value: o.server)
            if o.local == nil { Text("Список недоступен").foregroundStyle(.secondary) }
            ForEach(o.unpublished, id: \.self) { alias in
                Menu {
                    MatrixLinkButton(id: alias)
                    if o.canAddress {
                        Button("Опубликовать") { apply(.publish(address: alias)) }
                        Button("Удалить адрес", role: .destructive) { request(.removeLocal(address: alias), o) }
                    }
                } label: { Text(verbatim: alias) }
            }
        }
    }

    private func request(_ change: RoomChange, _ options: RoomOptions) {
        guard let text = roomChangeWarning(options: options, change: change, title: room.title) else { return }
        warning = text
        pending = change
        confirming = true
    }

    private func resetAccess() {
        options = nil
        rights = nil
        failure = String(localized: "Проверьте соединение и права доступа к комнате.")
    }

    private func apply(_ change: RoomChange?) {
        guard !busy else { return }
        busy = true
        failure = nil
        pending = nil
        Task {
            defer { busy = false }
            do {
                let result = try await Task.detached { [session, room] in
                    let updated = try session.roomOptions(id: room.id, change: change)
                    return (updated, try? session.groupPermissions(id: room.id))
                }.value
                (options, rights) = result
                switch change {
                case .addLocal(let value), .publish(let value):
                    if address == value { address = "" }
                default: break
                }
            } catch ChatError.Address {
                failure = String(localized: "Проверьте адрес комнаты")
            } catch {
                resetAccess()
            }
        }
    }
}

private struct GroupDetails: View {
    let session: Session
    let room: Chat
    let rights: GroupPermissions
    let denied: () -> Void
    @State private var title = ""
    @State private var topic = ""
    @State private var photo = false
    @State private var busy = false
    @State private var status: String?

    var body: some View {
        Section {
            if rights.name {
                TextField("Название группы", text: $title, axis: .vertical)
                    .onAppear { if title.isEmpty { title = room.title } }
                if title != room.title {
                    Button("Сохранить") {
                        update { [session, room, title] in _ = try session.manage(action: .rename(id: room.id), input: title) }
                    }.disabled(title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
            if rights.topic {
                TextField("Описание группы", text: $topic, axis: .vertical)
                    .onAppear { topic = room.topic ?? "" }
                    .onChange(of: topic) { status = nil }
                Button("Сохранить") { update { [session, room, topic] in try session.setGroupTopic(id: room.id, topic: topic) } }
            }
            if rights.avatar {
                Button("Выбрать фото группы") { photo = true }
                    .fileImporter(isPresented: $photo, allowedContentTypes: [.jpeg, .png, .gif, .webP]) { result in
                        guard case .success(let url) = result else { return }
                        update { [session, room] in
                            let scoped = url.startAccessingSecurityScopedResource()
                            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                            guard let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize,
                                  size <= 25 * 1024 * 1024 else { throw ChatError.AttachmentSize }
                            try session.setGroupPhoto(id: room.id, data: Data(contentsOf: url))
                        }
                    }
            }
            if let status { Text(status) }
            if busy { ProgressView() }
        } header: { Text("Редактировать группу") }
          footer: { Text("Данные группы не защищены сквозным шифрованием.") }
        .disabled(busy)
    }

    private func update(_ work: @escaping @Sendable () throws -> Void) {
        busy = true
        status = nil
        Task {
            defer { busy = false }
            do {
                try await Task.detached(operation: work).value
                status = String(localized: "Готово")
            } catch ChatError.Membership, ChatError.MissingRoom { denied() }
            catch ChatError.AttachmentSize { status = String(localized: "Вложение превышает 25 МиБ.") }
            catch { status = String(localized: "Не удалось изменить настройки чата.") }
        }
    }
}
