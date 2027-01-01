import SwiftUI

enum SpacePanel: Hashable {
    case manage, add, existing(Manage?), sub, chooseSub, edit, publish, share, links, invite, members, leave
    case previewShare(SpaceCard, String)
    case unlink(String, String), person(String, MemberBadge), transfer(Choice), repair(Choice, String, Bool)

    var title: LocalizedStringKey {
        switch self {
        case .manage: "Управление"
        case .add: "Добавить"
        case .existing: "Добавить существующий"
        case .sub: "Подпространство"
        case .chooseSub: "Выбрать пространство"
        case .edit: "Изменить пространство"
        case .publish: "Публикация"
        case .share, .previewShare: "Поделиться"
        case .links: "Управление списком"
        case .invite: "Пригласить"
        case .members: "Участники и права"
        case .leave: "Выйти из пространства"
        case .unlink: "Убрать из пространства"
        case .person: "Профиль участника"
        case .transfer: "Передать управление"
        case .repair: "Повторить добавление"
        }
    }

    func read(_ id: String) -> Manage? {
        switch self {
        case .existing: .candidates(id: id)
        case .chooseSub: .subspaces(id: id)
        case .members, .invite: .members(id: id)
        case .person(let user, _): .member(id: id, user: user)
        case .unlink, .transfer, .repair, .previewShare: nil
        default: .spaceCard(id: id)
        }
    }
}

struct SpacePanelView: View {
    let session: Session
    let id: String
    let panel: SpacePanel
    let server: String
    let rooms: [Chat]
    let page: Management?
    let rejected: Manage?
    @Binding var path: [SpaceRoute]
    let submit: (Manage, String) -> Void
    let manage: (OrganizationSelection) -> Void
    @State private var name = ""
    @State private var topic = ""
    @State private var user = ""
    @State private var contacts: [InviteContact] = []
    @State private var confirmation: Choice?
    @State private var copied = false
    @State private var scroll: String?
    @State private var loaded = false
    @State private var search = ""
    @FocusState private var focus: Bool

    private var rows: [Choice] { page?.rows ?? [] }
    private var title: String { page?.title ?? "" }
    private var canName: Bool { rows.contains { $0.action == .rename(id: id) } }
    private var canTopic: Bool { rows.contains { $0.action == .spaceTopic(id: id) } }
    private var chat: Manage? { rows.first { if case .newChat = $0.action { true } else { false } }?.action }
    private func show(_ destination: SpacePanel) { path.append(.panel(id, destination)) }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                switch panel {
                case .transfer(let choice):
                    notice(choice.label, choice.confirmation ?? "", symbol: "shield") { submit(choice.action, "") }
                case .unlink(let child, let name):
                    notice(name, String(localized: "Исчезнет только связь с пространством. Участники сохранят членство в чате или подпространстве."), symbol: "link") {
                        submit(.link(id: id, child: child, add: false), "")
                    }
                case .repair(let choice, let name, let sub):
                    let child = choice.action.linkTarget?.1
                    block {
                        VStack(alignment: .leading, spacing: 12) {
                            Label(sub ? "Подпространство" : "Чат создан, но не добавлен", systemImage: "link.badge.plus")
                                .font(.headline)
                            Text(verbatim: rooms.first { $0.id == child }?.title ?? name).font(.callout.bold())
                            Text(verbatim: choice.label).font(.callout).foregroundStyle(.secondary)
                            Button("Повторить добавление") { submit(choice.action, "") }.buttonStyle(SpaceActionStyle())
                        }.padding(.vertical, 14)
                    }
                case .members: members
                case .invite:
                    if rows.contains(where: { $0.action == .invite(id: id) }) { invitations }
                    else if page != nil { Text("У вас нет прав на изменение.") }
                case .person(let user, let badge): person(user, badge)
                case .existing, .chooseSub: candidates
                default:
                    if let card = page?.space {
                        if card.syncing {
                            Label("Синхронизируем…", systemImage: "clock")
                            Button("Обновить") { submit(.spaceCard(id: id), "") }
                        } else { content(card) }
                    }
                }
            }.frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 12).padding(.vertical, 20)
        }
        .scrollPosition(id: $scroll)
        .scrollDismissesKeyboard(.interactively)
        .background(Color(uiColor: .systemGroupedBackground))
        .confirmationDialog(Text(verbatim: confirmation?.label ?? ""), isPresented: Binding(
            get: { confirmation != nil }, set: { if !$0 { confirmation = nil } }
        ), titleVisibility: .visible, presenting: confirmation) { choice in
            Button("Подтвердить") { submit(choice.action, "") }
            Button("Отмена", role: .cancel) {}
        } message: { choice in Text(verbatim: choice.confirmation ?? "") }
        .onChange(of: page, initial: true) { _, new in
            guard !loaded, let card = new?.space, !card.syncing else { return }
            name = new?.title ?? ""
            topic = card.topic
            loaded = true
        }
    }

    private func block<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 0, content: content)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 12).background(.background, in: RoundedRectangle(cornerRadius: 15))
    }

    private func row(_ label: LocalizedStringKey, _ icon: String, detail: String = "", action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: icon).foregroundStyle(.white).frame(width: 40, height: 40)
                    .background(Color.blue.gradient, in: Circle())
                VStack(alignment: .leading, spacing: 3) {
                    Text(label).font(.callout.weight(.medium))
                    if !detail.isEmpty { Text(verbatim: detail).font(.footnote).foregroundStyle(.secondary) }
                }
                Spacer()
                Image(systemName: "chevron.right").font(.caption).foregroundStyle(.secondary)
            }.frame(minHeight: 64).contentShape(Rectangle())
        }.buttonStyle(.plain)
    }

    private func notice(_ name: String, _ message: String, symbol: String, action: @escaping () -> Void) -> some View {
        block {
            Label(name, systemImage: symbol).font(.headline)
            Text(verbatim: message).foregroundStyle(.secondary).padding(.vertical, 10)
            Button(role: .destructive, action: action) { Text(panel.title) }.frame(minHeight: 44)
            Button("Отмена") { path.removeLast() }.frame(minHeight: 44)
        }.padding(.vertical, 8)
    }

    @ViewBuilder private func content(_ card: SpaceCard) -> some View {
        switch panel {
        case .manage:
            Text(verbatim: title + (card.role.isEmpty ? "" : " · " + card.role))
                .font(.footnote.bold()).foregroundStyle(.secondary).padding(.horizontal, 12)
            block {
                if canName || canTopic { row("Название и описание", "pencil") { show(.edit) } }
                if card.canPublish {
                    row("Каталог", "globe", detail: catalogStatus(card)) { show(.publish) }
                }
                if card.canEdit {
                    row("Добавить чат или пространство", "plus") { show(.add) }
                    row("Управление списком", "square.3.layers.3d") { show(.links) }
                }
                if card.canInvite { row("Пригласить", "person.badge.plus") { show(.invite) } }
                row("Участники и права", "person.2") { show(.members) }
                if !card.link.isEmpty { row("Ссылка на пространство", "link") { show(.share) } }
            }
            if let report = rows.first(where: { $0.action == .report(id: id) }) {
                Button(report.label, role: .destructive) { manage(OrganizationSelection(action: report.action, initial: report)) }
                    .frame(minHeight: 44).padding(.horizontal, 12)
            }
            if card.lastAdmin { Text("Перед выходом назначьте другого администратора.").foregroundStyle(.secondary) }
            Button("Выйти из пространства", systemImage: "rectangle.portrait.and.arrow.right", role: .destructive) { show(.leave) }
                .frame(minHeight: 44).padding(.horizontal, 12)
        case .add:
            Text(verbatim: title).font(.headline)
            if card.canEdit {
                block {
                    if let chat {
                        row("Создать чат", "bubble.left", detail: String(localized: "Кто может вступить")) { path.append(.create(chat)) }
                    }
                    row("Добавить существующий", "link", detail: String(localized: "Правила входа сохранятся. Участники могут увидеть название.")) { show(.existing(chat)) }
                    row("Подпространство", "square.3.layers.3d", detail: String(localized: "Создать или связать другое пространство")) { show(.sub) }
                }
            } else { Text("У вас нет прав на изменение.") }
        case .sub:
            if card.canEdit {
                block {
                    row("Создать новое", "plus", action: createSub)
                    row("Добавить существующее", "square.3.layers.3d") { show(.chooseSub) }
                }
            } else { Text("У вас нет прав на изменение.") }
        case .edit:
            Text("Название").font(.callout.bold())
            block { TextField("Название", text: $name).disabled(!canName).padding(.vertical, 14) }
            Text("Описание").font(.callout.bold())
            block { TextField("Описание", text: $topic, axis: .vertical).disabled(!canTopic).padding(.vertical, 14) }
            Button {
                submit(.editSpace(id: id, name: name.trimmingCharacters(in: .whitespacesAndNewlines), topic: topic), "")
            } label: { Text("Сохранить").frame(maxWidth: .infinity) }
                .buttonStyle(SpaceActionStyle()).disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ||
                    (!canName || name == title) && (!canTopic || topic == card.topic))
        case .publish:
            Text(verbatim: title + " · " + server).font(.callout.bold())
            block {
                Toggle("Показывать в каталоге", isOn: Binding(get: { card.listed == true }, set: { listed in
                    submit(.publishSpace(id: id, listed: listed), "")
                })).padding(.vertical, 12)
                    .disabled(!card.canPublish || card.listed == nil || (card.access != "public" && card.listed != true))
            }
            if card.access == "public" {
                Text("В каталоге будут видны название и описание. Правила входа и видимость чатов не изменятся. Сервер может ограничивать публикацию.")
                    .font(.callout).foregroundStyle(.secondary)
            } else { Text("Только по приглашению").foregroundStyle(.secondary) }
            if card.listed == nil {
                ForEach(rows.filter { $0.action == .spaceCard(id: id) }, id: \.self) { item in
                    Button(item.label) { submit(item.action, "") }
                }
            }
            if let rejected {
                block {
                    VStack(alignment: .leading, spacing: 10) {
                        Label("Сервер отклонил публикацию", systemImage: "exclamationmark.shield").font(.headline)
                        Text("Сервер не разрешил изменить видимость в каталоге. Правила входа не изменились.")
                            .font(.callout).foregroundStyle(.secondary)
                        Button("Повторить публикацию") { submit(rejected, "") }.frame(minHeight: 44)
                    }.padding(.vertical, 14)
                }
            }
            if card.listed == true {
                Button("Проверить в поиске", systemImage: "magnifyingglass") { path.append(.search(server, title)) }
                    .buttonStyle(SpaceActionStyle(primary: false))
            }
            Button("Поделиться ссылкой", systemImage: "link") { show(.share) }.frame(minHeight: 44)
        case .share, .previewShare:
            VStack(spacing: 14) {
                SpaceArt(session: session, id: id, space: true, load: session.spaceInfo(id: id)?.hasAvatar == true)
                    .frame(width: 68, height: 68).clipShape(Circle())
                Text(verbatim: title).font(.title2.bold())
                Text(card.access == "invite" ? "Только по приглашению" : "По ссылке откроется карточка пространства.")
                    .foregroundStyle(.secondary)
                Text(verbatim: card.link).textSelection(.enabled).padding(14)
                    .frame(maxWidth: .infinity).background(.background, in: RoundedRectangle(cornerRadius: 12))
                Button {
                    UIPasteboard.general.string = card.link
                    copied = true
                } label: {
                    Label(copied ? "Ссылка скопирована" : "Скопировать ссылку", systemImage: copied ? "checkmark" : "doc.on.doc")
                        .frame(maxWidth: .infinity)
                }
                    .buttonStyle(SpaceActionStyle())
                Button("Проверить ссылку", systemImage: "magnifyingglass") { path.append(.search(server, card.link)) }
                if let url = URL(string: card.link), !card.link.isEmpty {
                    ShareLink(item: url) { Label("Поделиться", systemImage: "square.and.arrow.up") }
                }
            }.frame(maxWidth: .infinity).multilineTextAlignment(.center)
        case .links:
            linkedRooms
            if card.canEdit { Button("Добавить", systemImage: "plus") { show(.add) }.buttonStyle(SpaceActionStyle(primary: false)) }
        case .leave:
            if card.lastAdmin {
                Label("Перед выходом назначьте другого администратора.", systemImage: "shield")
                Button("Участники и права") { show(.members) }.buttonStyle(SpaceActionStyle())
            } else {
                notice(title, String(localized: "Выйти из пространства? Вы останетесь в чатах."), symbol: "rectangle.portrait.and.arrow.right") {
                    submit(.leave(id: id), "")
                }
            }
        default: EmptyView()
        }
    }

    private func catalogStatus(_ card: SpaceCard) -> String {
        guard let listed = card.listed, card.access == "public" else { return server }
        return (listed ? String(localized: "В каталоге") : String(localized: "Вход открыт · вне каталога")) + " " + server
    }

    private func createSub() {
        path.append(.create(.newSpace(parent: id, public: false, topic: "", alias: "")))
    }

    @ViewBuilder private var candidates: some View {
        let sub = panel == .chooseSub
        let choices = rows.filter { $0.action.linkTarget != nil }
        Text("Правила входа сохранятся. Участники могут увидеть название.")
            .font(.callout).foregroundStyle(.secondary)
        if choices.isEmpty, page != nil { Text("Нет доступных вариантов.") }
        block {
            ForEach(choices, id: \.action) { item in
                if let (_, child) = item.action.linkTarget {
                    let room = rooms.first { $0.id == child }
                    let access = session.roomAccess(id: child)
                    Button { confirmation = item } label: {
                        SpaceRow(session: session, id: child, name: room?.title ?? item.label,
                                 detail: !sub && access == "public" ? String(localized: "Вход свободный") : access.map(spaceAccess) ?? "", art: true,
                                 space: sub, compact: true)
                    }.buttonStyle(.plain).id(child)
                }
            }
        }.scrollTargetLayout()
        if sub {
            Button("Новое подпространство", systemImage: "plus", action: createSub)
                .buttonStyle(SpaceActionStyle(primary: false))
        } else if case .existing(let chat?) = panel {
            Button("Создать чат", systemImage: "plus") { path.append(.create(chat)) }.buttonStyle(SpaceActionStyle(primary: false))
        }
    }

    @ViewBuilder private var linkedRooms: some View {
        let links = rows.filter { if case .link(_, _, false) = $0.action { true } else { false } }
        if links.isEmpty { Text("Нет доступных вариантов.").foregroundStyle(.secondary) }
        block {
            ForEach(links, id: \.action) { item in
                if case .link(_, let child, _) = item.action {
                    let entry = rows.first { $0.action.spaceItemID == child }
                    if case let .spaceItem(_, _, space, _, state, title, _) = entry?.action {
                        Button { show(.unlink(child, title)) } label: {
                            HStack {
                                SpaceRow(session: session, id: child, name: title, detail: String(localized: "Убрать из пространства"),
                                         art: state == "join", space: space)
                                Image(systemName: "xmark").foregroundStyle(.red)
                            }
                        }.buttonStyle(.plain).id(child)
                    }
                }
            }
        }.scrollTargetLayout()
        ForEach(rows.filter { if case .children = $0.action { true } else { false } }, id: \.self) { item in
            Button(item.label) { submit(item.action, "") }
        }
    }

    private var people: [Choice] { rows.filter { $0.member != nil } }

    @ViewBuilder private var invitations: some View {
        let existing = Set(people.compactMap { item -> String? in
            if case .member(_, let user) = item.action { return user }
            return nil
        })
        let invited = people.filter { $0.member?.invited == true }
        let choices = ChatPicker.contacts(contacts, matching: user).filter { !existing.contains($0.id) }
        block {
            TextField("@имя:сервер", text: $user).textInputAutocapitalization(.never)
                .autocorrectionDisabled().focused($focus).frame(minHeight: 50)
            if !user.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                Button("Пригласить", systemImage: "person.badge.plus") {
                    focus = false
                    submit(.invite(id: id), user.trimmingCharacters(in: .whitespacesAndNewlines))
                }.frame(minHeight: 44)
            }
        }
        Text("Контакты").font(.footnote.bold()).foregroundStyle(.secondary)
        block {
            ForEach(invited, id: \.action) { item in
                if let badge = item.member, case .member(_, let person) = item.action {
                    Button { show(.person(person, badge)) } label: {
                        HStack {
                            PersonRow(session: session, room: id, id: person, name: badge.name)
                            Text("Отозвать").font(.footnote).foregroundStyle(.blue)
                        }
                    }.buttonStyle(.plain)
                }
            }
            ForEach(choices, id: \.id) { contact in
                Button {
                    focus = false
                    submit(.invite(id: id), contact.id)
                } label: {
                    HStack {
                        PersonRow(session: session, room: contact.room, id: contact.id, name: contact.name)
                        Image(systemName: "plus").foregroundStyle(.blue)
                    }
                }.buttonStyle(.plain).id(contact.id)
            }
        }.scrollTargetLayout()
        if choices.isEmpty && invited.isEmpty { Text("Нет доступных вариантов.").foregroundStyle(.secondary) }
        Button("Поделиться ссылкой", systemImage: "link") { show(.share) }
            .buttonStyle(SpaceActionStyle(primary: false))
            .task(id: page) {
                let values = try? await Task.detached { [session, id] in try session.inviteContacts(target: id) }.value
                guard !Task.isCancelled else { return }
                contacts = values ?? []
            }
    }

    @ViewBuilder private var members: some View {
        if rows.contains(where: { $0.action == .invite(id: id) }) {
            Button("Пригласить", systemImage: "person.badge.plus") { show(.invite) }
                .buttonStyle(SpaceActionStyle(primary: false))
        }
        block {
            HStack {
                TextField("Поиск по имени", text: $search).autocorrectionDisabled()
                    .submitLabel(.search).onSubmit { submit(.members(id: id), search) }
                Button("Поиск", systemImage: "magnifyingglass") { submit(.members(id: id), search) }.labelStyle(.iconOnly)
            }.frame(minHeight: 46)
            ForEach(rows.filter { $0.action == .info }, id: \.self) { item in
                Text(verbatim: item.label).foregroundStyle(.secondary).font(.footnote)
            }
            ForEach(people, id: \.action) { item in
                if let badge = item.member, case .member(_, let person) = item.action {
                    Button { show(.person(person, badge)) } label: {
                        PersonRow(session: session, room: id, id: person, name: badge.name,
                                  state: badge.state, role: badge.role)
                    }.buttonStyle(.plain).id(person)
                }
            }
        }.scrollTargetLayout()
    }

    @ViewBuilder private func person(_ person: String, _ badge: MemberBadge) -> some View {
        VStack(spacing: 8) {
            RemotePortrait(session: session, room: id, user: person, name: badge.name, size: 76)
            Text(verbatim: badge.name).font(.title2.bold())
            Text(verbatim: person).textSelection(.enabled)
            Text(verbatim: badge.role).foregroundStyle(.secondary)
        }.frame(maxWidth: .infinity)
        block {
            ForEach(rows, id: \.self) { item in
                switch item.action {
                case .moderate(_, _, let role):
                    Button { confirmation = item } label: {
                        HStack {
                            Text(verbatim: item.label)
                            Spacer()
                            if (role == .moderator && badge.rank == 50) || (role == .participant && badge.rank == 0) ||
                                (role == .administrator && badge.rank >= 100) { Image(systemName: "checkmark") }
                        }.frame(minHeight: 48)
                    }
                case .direct:
                    row("Написать", "bubble.left") { confirmation = item }
                case .block(_, let blocked):
                    if blocked { ContactVerificationLink(session: session, user: person) }
                    Button(item.label) { confirmation = item }.frame(minHeight: 44)
                case .reportUser:
                    Button(item.label, role: .destructive) { manage(OrganizationSelection(action: item.action, initial: item)) }
                        .frame(minHeight: 44)
                case .transferSpace: row("Передать управление", "shield") { show(.transfer(item)) }
                case .revokeInvite: Button("Отозвать", role: .destructive) { confirmation = item }.frame(minHeight: 48)
                default: EmptyView()
                }
            }
        }
        ForEach(page?.memberManagement.filter { $0.action == .info } ?? [], id: \.self) { item in
            Text(verbatim: item.label).foregroundStyle(.secondary)
        }
    }
}
