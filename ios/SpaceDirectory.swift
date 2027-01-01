import SwiftUI

struct SpaceQuery: Equatable {
    var server: String
    var text: String

    var request: Manage {
        let value = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if ["#", "!", "https:", "http:", "matrix:"].contains(where: value.lowercased().hasPrefix) {
            return .previewSpace(address: value, via: [])
        }
        return .searchSpaces(server: server, query: value, next: nil)
    }
}

struct SpaceWait: View {
    let until: Date

    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { context in
            let seconds = UInt64(max(0, ceil(until.timeIntervalSince(context.date))))
            Label(String(localized: "Повторите через \(seconds) с."), systemImage: "clock")
                .font(.callout).foregroundStyle(.secondary)
        }
    }
}

struct SpaceDirectory: View {
    let session: Session
    let home: String
    let active: Bool
    let open: (Manage) -> Void
    @State var query: SpaceQuery
    @State private var draft = ""
    @State private var changeServer = false
    @State private var page: Management?
    @State private var loaded: Manage?
    @State private var next: Manage?
    @State private var failure: ChatError?
    @State private var until: Date?
    @State private var loading = false
    @State private var scroll: String?
    @State private var selection: String?
    @AccessibilityFocusState private var focused: String?
    @FocusState private var editing: Bool
    @Environment(\.locale) private var locale

    private var request: Manage? { active && failure == nil && until == nil ? next ?? query.request : nil }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                HStack {
                    Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                    TextField("Название, #адрес или ссылка", text: $query.text)
                        .focused($editing).textInputAutocapitalization(.never).autocorrectionDisabled()
                        .submitLabel(.search).onSubmit { editing = false }
                    if !query.text.isEmpty {
                        Button("Очистить поиск", systemImage: "xmark.circle.fill") { query.text = "" }
                            .labelStyle(.iconOnly).foregroundStyle(.secondary)
                    }
                }.padding(.horizontal, 14).frame(minHeight: 48).background(.background, in: RoundedRectangle(cornerRadius: 13))
                Button { draft = query.server; changeServer = true } label: {
                    ViewThatFits(in: .horizontal) {
                        HStack {
                            Label("Каталог", systemImage: "server.rack").fixedSize().foregroundStyle(Color.secondary)
                            Spacer()
                            Text(verbatim: query.server).fixedSize()
                            Image(systemName: "chevron.down")
                        }
                        VStack(alignment: .leading, spacing: 4) {
                            Label("Каталог", systemImage: "server.rack").foregroundStyle(Color.secondary)
                            HStack {
                                Text(verbatim: query.server).multilineTextAlignment(.leading)
                                Spacer()
                                Image(systemName: "chevron.down")
                            }
                        }.padding(.vertical, 10)
                    }.font(.callout).frame(minHeight: 48).padding(.horizontal, 14)
                        .background(.background, in: RoundedRectangle(cornerRadius: 13))
                }
                Text("Поиск по опубликованным пространствам одного сервера. По ссылке можно открыть и те, которых нет в каталоге.")
                    .font(.footnote).foregroundStyle(.secondary).padding(.horizontal, 6)
                if let page { results(page) }
                if let until {
                    Label("Слишком много запросов", systemImage: "clock").font(.headline)
                    SpaceWait(until: until)
                } else if let failure {
                    Label(errorMessage(error: failure), systemImage: "exclamationmark.circle")
                    Button("Повторить") { self.failure = nil; loaded = nil }
                    if query.server != home { Button(home) { query.server = home } }
                } else if loading { ProgressView("Ищем пространства…").frame(maxWidth: .infinity) }
            }.padding(.horizontal, 12).padding(.vertical, 16)
        }
        .scrollPosition(id: $scroll)
        .scrollDismissesKeyboard(.interactively)
        .background(Color(uiColor: .systemGroupedBackground))
        .alert("Изменить сервер", isPresented: $changeServer) {
            TextField("Сервер Matrix", text: $draft).textInputAutocapitalization(.never).autocorrectionDisabled()
            Button("Отмена", role: .cancel) {}
            Button("Готово") {
                let value = draft.trimmingCharacters(in: .whitespacesAndNewlines)
                query.server = value.isEmpty ? home : value
            }
        }
        .onChange(of: query.request) {
            page = nil
            next = nil
            loaded = nil
            selection = nil
            failure = nil
        }
        .task(id: until) {
            guard let until else { return }
            try? await Task.sleep(for: .seconds(max(0, until.timeIntervalSinceNow)))
            if !Task.isCancelled { self.until = nil }
        }
        .task(id: request) {
            guard let request else { return }
            guard request != loaded else { focused = selection; return }
            loading = true
            do {
                if next == nil { try await Task.sleep(for: .milliseconds(320)) }
                try Task.checkCancellation()
                let result = try await Task.detached { [session] in try session.manage(action: request, input: "") }.value
                guard !Task.isCancelled, self.request == request else { return }
                if let page, next != nil {
                    var stack = [OrganizationPage(action: query.request, page: page)]
                    stack.show(result, after: request)
                    self.page = stack.first?.page
                } else { page = result }
                loaded = query.request
                next = nil
                failure = nil
                focused = selection
            } catch let error as ChatError {
                guard !Task.isCancelled else { return }
                failure = error
                if case .SpaceRateLimited(let seconds) = error { until = Date().addingTimeInterval(Double(seconds)) }
            } catch { return }
            loading = false
        }
    }

    @ViewBuilder private func results(_ result: Management) -> some View {
        let matches = result.rows.filter { $0.action.spaceItemID != nil }
        let more = result.rows.first { if case .searchSpaces(_, _, .some) = $0.action { true } else { false } }
        let filtered = result.rows.first { $0.action == .spaceFiltered }
        if let filtered {
            if matches.isEmpty {
                VStack(alignment: .leading, spacing: 12) {
                    Label("Сервер не различает типы комнат", systemImage: "info.circle").font(.headline)
                    Text("Попробуйте другой сервер или вставьте ссылку.").font(.callout).foregroundStyle(.secondary)
                    if query.server != home { Button(home) { query.server = home }.frame(minHeight: 44) }
                }.padding(16).frame(maxWidth: .infinity, alignment: .leading)
                    .background(.background, in: RoundedRectangle(cornerRadius: 14))
            } else { Text(verbatim: filtered.label).font(.footnote).foregroundStyle(.secondary) }
        }
        if let card = result.space {
            Text("По ссылке").font(.footnote.bold()).foregroundStyle(.secondary)
            row(.previewSpace(address: card.id, via: card.via), id: card.id, title: result.title, access: card.access, joined: card.membership == "join", count: card.memberCount)
        } else if let choice = result.rows.first(where: { if case .open = $0.action { true } else { false } }) {
            Button(choice.label) { open(choice.action) }
        } else if !matches.isEmpty {
            Text("Пространства").font(.footnote.bold()).foregroundStyle(.secondary)
            LazyVStack(spacing: 0) {
                ForEach(matches, id: \.action.spaceItemID) { item in
                    if case let .spaceItem(id, _, _, access, membership, title, count) = item.action {
                        row(item.action, id: id, title: title, access: access, joined: membership == "join", count: count)
                        if item != matches.last { Divider().padding(.leading, 67) }
                    }
                }
            }.scrollTargetLayout().clipShape(RoundedRectangle(cornerRadius: 14))
        } else if more == nil && filtered == nil {
            VStack(alignment: .leading, spacing: 10) {
                Label("Ничего не найдено", systemImage: "magnifyingglass").font(.headline)
                Text("Проверьте адрес, смените сервер или попросите ссылку у организатора.")
                    .foregroundStyle(.secondary).font(.callout)
                Button("Очистить поиск") { query.text = "" }.frame(minHeight: 44)
            }.padding(16).frame(maxWidth: .infinity, alignment: .leading)
                .background(.background, in: RoundedRectangle(cornerRadius: 14))
        }
        if let more, failure == nil, !loading {
            Button(more.label) { next = more.action }.frame(maxWidth: .infinity, minHeight: 44)
        }
    }

    private func row(_ action: Manage, id: String, title: String, access: String, joined: Bool, count: UInt64) -> some View {
        let amount = count > 0 ? RoomCounts.label(count, language: locale.language.languageCode?.identifier) + " · " : ""
        return Button {
            editing = false
            selection = id
            open(action)
        } label: {
            SpaceRow(session: session, id: id, name: title,
                     detail: amount + (joined ? String(localized: "Вы состоите") : spaceAccess(access)),
                     art: session.spaceInfo(id: id)?.hasAvatar == true, space: true, compact: true)
                .padding(.horizontal, 12).background(.background)
        }.buttonStyle(.plain).id(id).accessibilityFocused($focused, equals: id)
    }
}
