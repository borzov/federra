import CryptoKit
import SwiftUI

@Observable
final class ChatPrivacy {
    private let defaults: UserDefaults
    private let key: String?
    var available: Bool { key != nil }

    var sendTyping: Bool {
        didSet { if let key { defaults.set(sendTyping, forKey: key + ".typing") } }
    }
    var publicReceipts: Bool {
        didSet { if let key { defaults.set(publicReceipts, forKey: key + ".receipts") } }
    }

    init(tag: String?, defaults: UserDefaults = .standard) {
        self.defaults = defaults
        // Keep Matrix IDs out of defaults. The notification tag rotates when delivery changes.
        let key = tag.flatMap { $0.isEmpty ? nil : "chat." + Data(SHA256.hash(data: Data($0.utf8))).base64EncodedString() }
        self.key = key
        sendTyping = key.map { defaults.bool(forKey: $0 + ".typing") } ?? false
        publicReceipts = key.map { defaults.bool(forKey: $0 + ".receipts") } ?? false
    }
}

enum ChatTheme: String {
    case system, light, dark
    var scheme: ColorScheme? {
        switch self {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }
}

func outgoingBubble(_ scheme: ColorScheme) -> Color {
    scheme == .dark ? Color(red: 0.09, green: 0.31, blue: 0.28) : Color(red: 0.82, green: 0.96, blue: 0.87)
}

enum Wallpaper: String, CaseIterable {
    var title: LocalizedStringKey {
        switch self {
        case .sky: "Голубой"
        case .mint: "Мятный"
        case .gray: "Серый"
        }
    }
    var backdrop: ChatBackdrop { ChatBackdrop(wallpaper: self) }
    case sky, mint, gray
    var color: Color {
        switch self {
        case .sky: .blue.opacity(0.08)
        case .mint: .mint.opacity(0.12)
        case .gray: Color(.systemGroupedBackground)
        }
    }
}

enum MessageSize: Int, CaseIterable {
    case small = 16, standard = 17, large = 20
    var font: Font {
        switch self {
        case .small: .callout
        case .standard: .body
        case .large: .title3
        }
    }
}

struct SettingsLabel: View {
    let title: LocalizedStringKey
    let icon: String
    let color: Color

    var body: some View {
        Label {
            Text(title)
        } icon: {
            RowIcon(symbol: icon, color: color)
        }
    }
}

struct SecurityMark: View {
    let symbol: String
    var color: Color = .blue
    var body: some View {
        Image(systemName: symbol).font(.system(size: 36, weight: .medium))
            .foregroundStyle(color).frame(width: 76, height: 76)
            .background(color.opacity(0.12), in: Circle()).accessibilityHidden(true)
            .frame(maxWidth: .infinity).listRowBackground(Color.clear)
    }
}

struct AppearanceSettings: View {
    @Environment(\.colorScheme) private var scheme
    @AppStorage("chat.theme") private var theme = ChatTheme.system
    @AppStorage("chat.wallpaper") private var wallpaper = Wallpaper.sky
    @AppStorage("chat.text") private var size = MessageSize.standard
    @AppStorage("chat.readers") private var readers = true
    @AppStorage("chat.showTyping") private var showTyping = true

    var body: some View {
        Form {
            VStack(spacing: 6) {
                Text("Сообщение").padding(10)
                    .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 14))
                    .frame(maxWidth: .infinity, alignment: .leading)
                Label("Отправлено", systemImage: "checkmark").padding(10)
                    .background(outgoingBubble(scheme), in: RoundedRectangle(cornerRadius: 14))
                    .frame(maxWidth: .infinity, alignment: .trailing)
            }.font(size.font).padding(.vertical, 12).listRowBackground(wallpaper.backdrop)
            Picker("Тема", selection: $theme) {
                Text("Как в системе").tag(ChatTheme.system)
                Text("Светлая").tag(ChatTheme.light)
                Text("Тёмная").tag(ChatTheme.dark)
            }.pickerStyle(.segmented)
            Section("Размер текста сообщений") {
                Picker("Размер текста сообщений", selection: $size) {
                    ForEach(MessageSize.allCases, id: \.self) { size in
                        Text(verbatim: String(size.rawValue)).tag(size)
                    }
                }.pickerStyle(.segmented)
            }
            Toggle(isOn: $readers) {
                SettingsLabel(title: "Показывать отметки о прочтении", icon: "checkmark.circle", color: .blue)
            }
            Toggle(isOn: $showTyping) {
                SettingsLabel(title: "Показывать, кто печатает", icon: "ellipsis", color: .blue)
            }
            Section("Обои чата") {
                HStack(spacing: 2) {
                    ForEach(Wallpaper.allCases, id: \.self) { item in
                        Button { wallpaper = item } label: {
                            item.backdrop.frame(height: 118)
                                .overlay { Rectangle().stroke(Color.secondary.opacity(0.22), lineWidth: 1) }
                                .overlay {
                                    if wallpaper == item {
                                        Image(systemName: "checkmark.circle.fill").font(.title2)
                                            .symbolRenderingMode(.palette).foregroundStyle(.white, Color.accentColor)
                                    }
                                }.contentShape(Rectangle())
                        }.buttonStyle(.plain).accessibilityLabel(Text(item.title))
                            .accessibilityAddTraits(item == wallpaper ? .isSelected : [])
                    }
                }.listRowInsets(EdgeInsets())
            }
        }.navigationTitle("Оформление").groupedScreen()
    }
}

struct KeySettings: View {
    let session: Session
    var recovery: BackupView { BackupView(session: session, restoring: true) }

    var body: some View {
        NavigationLink { recovery } label: {
            SettingsLabel(title: "Восстановить историю", icon: "key", color: .blue)
        }
        NavigationLink { BackupView(session: session) } label: {
            SettingsLabel(title: "Резервная копия ключей", icon: "icloud.and.arrow.up", color: .orange)
        }
        NavigationLink { KeyFileView(session: session) } label: {
            SettingsLabel(title: "Импорт и экспорт ключей", icon: "doc.badge.gearshape", color: .blue)
        }
    }
}

struct PrivacySettings: View {
    let session: Session
    @Bindable var privacy: ChatPrivacy
    @State private var blocked = false

    var body: some View {
        Form {
            LockControls()
            Section {
                Toggle(isOn: $privacy.publicReceipts) {
                    SettingsLabel(title: "Отправлять публичные отметки о прочтении", icon: "checkmark", color: .blue)
                }
                Toggle(isOn: $privacy.sendTyping) {
                    SettingsLabel(title: "Отправлять статус «печатает…»", icon: "ellipsis", color: .blue)
                }
            } footer: { Text("Когда конец чата виден полсекунды, Federra отмечает чат прочитанным. По умолчанию отметку видите только вы.") }
            .disabled(!privacy.available)
            Button { blocked = true } label: {
                SettingsLabel(title: "Заблокированные пользователи", icon: "nosign", color: .blue)
            }.buttonStyle(.plain)
                .sheet(isPresented: $blocked) {
                    OrganizationView(session: session, start: .blockedUsers) { _ in }
                }
            Section {
                NavigationLink { DevicesView(session: session) } label: {
                    SettingsLabel(title: "Устройства", icon: "checkmark.shield", color: .blue)
                }
                KeySettings(session: session)
            }
        }.navigationTitle("Конфиденциальность").groupedScreen()
    }
}

extension CacheUsage {
    var total: UInt64 { images + video + audio + files }
    var segments: [(label: String, bytes: UInt64, color: Color, start: CGFloat, end: CGFloat)] {
        let values: [(String, UInt64, Color)] = [
            (String(localized: "Фото"), images, .blue), (String(localized: "Видео"), video, .purple),
            (String(localized: "Аудио"), audio, .orange), (String(localized: "Файлы"), files, .teal)
        ]
        var sum: UInt64 = 0
        return values.filter { $0.1 > 0 }.map { label, bytes, color in
            let start = CGFloat(sum) / CGFloat(total)
            sum += bytes
            return (label, bytes, color, start, CGFloat(sum) / CGFloat(total))
        }
    }
}

struct StorageSettings: View {
    let session: Session
    @State private var usage: CacheUsage?
    @State private var selected: String?
    @State private var busy = false
    @State private var status: String?
    @State private var confirm = false

    var body: some View {
        Form {
            if let usage {
                Section("Медиа из истории на устройстве") {
                    VStack(alignment: .leading, spacing: 14) {
                        let segments = usage.segments
                        let current = segments.first { $0.label == selected }
                        ZStack {
                            Circle().stroke(.secondary.opacity(0.12), lineWidth: 16)
                            ForEach(segments, id: \.label) { item in
                                Circle().trim(from: item.start, to: item.end)
                                    .stroke(item.color, lineWidth: selected == item.label ? 23 : 16)
                                    .rotationEffect(.degrees(-90))
                                    .onTapGesture { selected = selected == item.label ? nil : item.label }
                                    .accessibilityHidden(true)
                            }
                            Button { selected = nil } label: {
                                VStack {
                                    Text(Int64(clamping: current?.bytes ?? usage.total).formatted(.byteCount(style: .file)))
                                        .font(.title2.bold()).minimumScaleFactor(0.6)
                                    Text(current?.label ?? String(localized: "Медиа и файлы"))
                                        .font(.footnote).foregroundStyle(.secondary)
                                }.multilineTextAlignment(.center).frame(width: 125)
                            }.buttonStyle(.plain)
                        }.frame(width: 174, height: 174).padding(.vertical, 16).frame(maxWidth: .infinity)
                        ForEach(segments, id: \.label) { item in
                            Button {
                                selected = selected == item.label ? nil : item.label
                            } label: {
                                HStack {
                                    Circle().fill(item.color).frame(width: 10, height: 10)
                                    Text(item.label)
                                    Spacer()
                                    Text(Int64(clamping: item.bytes).formatted(.byteCount(style: .file))).foregroundStyle(.secondary)
                                    if selected == item.label { Image(systemName: "checkmark").foregroundStyle(.tint) }
                                }.frame(minHeight: 44).contentShape(Rectangle())
                            }.buttonStyle(.plain).accessibilityAddTraits(selected == item.label ? .isSelected : [])
                        }
                    }.padding(.vertical, 8)
                }
            } else if busy { ProgressView() }
            if let status { Text(status) }
            Button("Обновить") { measure(clear: false) }
            Button("Очистить кэш", role: .destructive) { confirm = true }
        }
        .navigationTitle("Данные и хранилище").groupedScreen()
        .disabled(busy)
        .onAppear { measure(clear: false) }
        .confirmationDialog("Очистить кэш", isPresented: $confirm, titleVisibility: .visible) {
            Button("Очистить кэш", role: .destructive) { measure(clear: true) }
        }
    }

    private func measure(clear: Bool) {
        guard !busy else { return }
        busy = true
        status = nil
        usage = nil
        selected = nil
        Task {
            defer { busy = false }
            if clear {
                do {
                    try await Task.detached { [session] in try session.clearMediaCache() }.value
                    status = String(localized: "Кэш вложений очищен")
                } catch { status = String(localized: "Не удалось очистить кэш") }
            }
            usage = try? await Task.detached { [session] in try session.cacheUsage() }.value
            if usage == nil { status = String(localized: "Список недоступен") }
        }
    }
}

struct KeywordSettings: View {
    let session: Session
    @State private var words: [String] = []
    @State private var input = ""
    @State private var failed = false
    @State private var busy = false

    var body: some View {
        Section {
            if words.isEmpty && !busy && !failed { Text("Ключевых слов для уведомлений пока нет.").foregroundStyle(.secondary) }
            ForEach(words, id: \.self) { word in
                HStack {
                    Text(verbatim: word)
                    Spacer()
                    Button("Убрать", role: .destructive) {
                        update { try $0.removeNotificationKeyword(keyword: word) }
                    }.buttonStyle(.borderless)
                }
            }
            let word = input.trimmingCharacters(in: .whitespacesAndNewlines)
            TextField("Добавить слово", text: $input)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
            Button("Добавить слово") {
                update { try $0.addNotificationKeyword(keyword: word) }
            }.disabled(word.isEmpty || word.unicodeScalars.count > 120 || words.contains(word))
            if busy { ProgressView() }
            if failed { Text("Проверьте соединение и повторите попытку.").foregroundStyle(.red) }
            Button("Обновить") { reload() }
        } header: { Text("Ключевые слова") }
          footer: { Text("Слова сохраняются на сервере и синхронизируются между вашими устройствами.") }
        .disabled(busy)
        .onAppear { reload() }
    }

    private func reload() {
        update { try $0.notificationKeywords() }
    }

    private func update(_ action: @escaping @Sendable (Session) throws -> [String]) {
        guard !busy else { return }
        busy = true
        failed = false
        Task {
            defer { busy = false }
            do {
                words = try await Task.detached { [session] in try action(session) }.value
                if words.contains(input.trimmingCharacters(in: .whitespacesAndNewlines)) { input = "" }
            } catch { failed = true }
        }
    }
}
