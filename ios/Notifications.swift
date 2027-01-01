import CryptoKit
import SwiftUI
import UserNotifications

struct NoticeRoute: Equatable {
    let room: String
    let tag: String?
    var event: String? = nil
    var firstAttempt: Int?
    var action: NoticeAction? = nil
    var preview: Manage?

    static func matrixLink(_ link: String) -> Self? {
        if case .previewSpace(let address, let via) = previewLink(link: link) {
            return Self(room: address, tag: nil, preview: .previewSpace(address: address, via: via))
        }
        guard let room = linkedRoom(link: link) else { return nil }
        return Self(room: room, tag: nil, event: linkedEvent(link: link))
    }

    static var category: UNNotificationCategory {
        let options: UNNotificationActionOptions = [.authenticationRequired, .foreground]
        return UNNotificationCategory(identifier: "FEDERRA_MESSAGE", actions: [
            UNTextInputNotificationAction(identifier: "reply", title: String(localized: "Ответить"), options: options,
                                          textInputButtonTitle: String(localized: "Отправить"), textInputPlaceholder: ""),
            UNNotificationAction(identifier: "read", title: String(localized: "Отметить прочитанным"), options: options),
            UNNotificationAction(identifier: "mute", title: String(localized: "Отключить уведомления"), options: options)
        ], intentIdentifiers: [])
    }

    static func response(_ info: [AnyHashable: Any], identifier: String, reply: String? = nil) -> Self? {
        let invalid = CharacterSet.whitespacesAndNewlines.union(.controlCharacters)
        guard let room = info["room_id"] as? String, room.first == "!", room.count > 1,
              let event = info["event_id"] as? String, event.first == "$", event.count > 1,
              let tag = info["element_device"] as? String, !tag.isEmpty,
              [room, event, tag].allSatisfy({ $0.rangeOfCharacter(from: invalid) == nil }) else { return nil }
        var route = Self(room: room, tag: tag, event: event)
        switch identifier {
        case UNNotificationDefaultActionIdentifier: break
        case "reply":
            guard let reply, !reply.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
            route.action = .reply(reply)
        case "read": route.action = .read
        case "mute": route.action = .mute
        default: return nil
        }
        return route
    }

    enum Destination: Equatable { case wait, current, confirm(String), reject }

    func destination(_ active: NoticeSettings?, profiles: [String: String], unlocked: Bool) -> Destination {
        guard unlocked else { return .wait }
        if let active, matches(active) { return .current }
        guard let tag else { return .wait }
        if let label = profiles[tag] { return .confirm(label) }
        return .reject
    }

    func content() -> UNNotificationContent {
        let content = UNMutableNotificationContent()
        content.title = "Federra"
        content.body = String(localized: "Новое сообщение")
        content.categoryIdentifier = Self.category.identifier
        content.sound = .default
        if let tag, let event {
            content.threadIdentifier = tag + "/" + room
            content.userInfo = ["room_id": room, "event_id": event, "element_device": tag]
        }
        return content
    }

    static func shouldWaitForSync(firstAttempt: Int?, revision: Int) -> Bool {
        firstAttempt == nil || firstAttempt == revision
    }

    func matches(_ settings: NoticeSettings) -> Bool {
        noticeMatches(tag: tag, active: settings.tag, delivery: settings.delivery)
    }
}

struct NoticeHistory {
    private static let storageKey = "federra.notificationResponses"
    private let defaults: UserDefaults?
    private var seen: [Data]
    private var presented = [Data]()

    init(defaults: UserDefaults? = nil) {
        self.defaults = defaults
        seen = defaults?.array(forKey: Self.storageKey) as? [Data] ?? []
    }

    private func digest(_ route: NoticeRoute) -> Data? {
        guard let tag = route.tag, let event = route.event else { return nil }
        let bytes = [tag, route.room, event].joined(separator: "\0").utf8
        return Data(SHA256.hash(data: Data(bytes)))
    }

    private static func remember(_ key: Data, in keys: inout [Data]) -> Bool {
        guard !keys.contains(key) else { return false }
        keys.append(key)
        if keys.count > 512 { keys.removeFirst(keys.count - 512) }
        return true
    }

    mutating func present(_ route: NoticeRoute) -> Bool {
        guard let key = digest(route), !seen.contains(key) else { return false }
        return Self.remember(key, in: &presented)
    }

    mutating func insert(_ route: NoticeRoute) -> Bool {
        guard let key = digest(route), Self.remember(key, in: &seen) else { return false }
        defaults?.set(seen, forKey: Self.storageKey)
        return true
    }
}

@MainActor
final class Notifications: NSObject, UIApplicationDelegate, ObservableObject, UNUserNotificationCenterDelegate {
    @Published private(set) var settings: NoticeSettings?
    @Published private(set) var changing = false
    @Published private(set) var status = ""
    @Published private(set) var permissionDenied = false
    @Published var route: NoticeRoute?
    @Published var target: NoticeRoute?
    @Published var preview: Notice?
    private(set) var profiles = [String: String]()
    private var ready = false
    private var history = NoticeHistory(defaults: .standard)
    private var registration: Task<Void, Never>?
    weak var lock: AppLock?
    private weak var client: Session?
    private let center = UNUserNotificationCenter.current()
    private let gateway = Bundle.main.object(forInfoDictionaryKey: "MatrixPushGateway") as? String ?? ""
    private let appID = Bundle.main.object(forInfoDictionaryKey: "MatrixPushAppID") as? String ?? ""
    private(set) var systemCalls: SystemCalls?
    var hasGateway: Bool { !gateway.isEmpty && !appID.isEmpty }

    func application(_ application: UIApplication,
                     didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        systemCalls = SystemCalls()
        center.delegate = self
        center.setNotificationCategories([NoticeRoute.category])
        return true
    }

    func attached(to session: Session?) -> Bool { ready && client === session }

    func attach(_ session: Session?) async {
        client = session
        ready = false
        permissionDenied = false
        status = ""
        settings = nil
        let (saved, labels) = await Task.detached {
            let saved = try? session?.noticeSettings()
            let parked = (try? savedNoticeProfiles(active: session)) ?? []
            var labels = [String: String]()
            for profile in parked { labels[profile.settings.tag] = profile.session.deviceLabel() }
            return (saved, labels)
        }.value
        guard !Task.isCancelled, client === session else { return }
        settings = saved
        systemCalls?.attach(session, settings: saved)
        profiles = labels
        ready = true
        if enabled { await activate(session) }
    }

    private var enabled: Bool { (settings?.delivery ?? .off) != .off || !profiles.isEmpty }

    private func activate(_ session: Session?) async {
        let permission = await center.notificationSettings()
        guard client === session, ready, enabled else { return }
        permissionDenied = permission.authorizationStatus == .denied
        guard [.authorized, .provisional, .ephemeral].contains(permission.authorizationStatus) else {
            status = String(localized: "Разрешите уведомления в настройках iOS.")
            return
        }
        guard hasGateway else { status = ""; return }
        status = String(localized: "Регистрация в APNs…")
        UIApplication.shared.registerForRemoteNotifications()
    }

    func refreshPermission() async {
        guard let session = client, !changing, let settings else { return }
        let permission = await center.notificationSettings()
        guard client === session, self.settings == settings, !changing else { return }
        if permission.authorizationStatus == .denied {
            permissionDenied = true
            status = String(localized: "Уведомления запрещены в настройках iOS.")
        } else if permissionDenied {
            permissionDenied = false
            status = ""
            if enabled { await activate(session) }
        }
    }

    func change(_ delivery: Delivery) async {
        guard let session = client, !changing else { return }
        changing = true
        defer { changing = false }
        do {
            if delivery != .off {
                let granted = try await center.requestAuthorization(options: [.alert, .sound])
                guard client === session else { return }
                permissionDenied = !granted
                guard granted else {
                    status = String(localized: "Уведомления запрещены в настройках iOS.")
                    return
                }
            }
            guard client === session else { return }
            let saved = try await Task.detached { try session.setDelivery(delivery: delivery) }.value
            guard client === session else { return }
            let previous = settings?.tag
            settings = saved
            systemCalls?.attach(session, settings: saved)
            preview = nil
            if delivery == .off {
                status = ""
                if route?.tag == previous { route = nil }
                if target?.tag == previous { target = nil }
                removeNotifications(tag: previous)
            } else {
                await activate(session)
            }
        } catch {
            guard client === session else { return }
            status = String(localized: "Настройки не изменены. Проверьте подключение и повторите.")
        }
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data) {
        guard ready, enabled, hasGateway else { return }
        let previous = registration
        previous?.cancel()
        registration = Task { [weak session = client, gateway, appID] in
            await previous?.value
            guard !Task.isCancelled, client === session else { return }
            var failed = false
            var devices = [NoticeProfile]()
            if let session, let settings, settings.delivery != .off {
                devices.append(NoticeProfile(session: session, settings: settings))
            }
            do {
                devices += try await Task.detached { try savedNoticeProfiles(active: session) }.value
            } catch { failed = true }
            for device in devices {
                guard !Task.isCancelled, client === session else { return }
                do {
                    try await Task.detached {
                        try device.session.registerApns(gateway: gateway, appId: appID,
                                                        token: token.base64EncodedString(), tag: device.settings.tag)
                    }.value
                } catch { failed = true }
            }
            guard !Task.isCancelled, client === session, enabled else { return }
            status = failed ? String(localized: "Шлюз не зарегистрирован. Проверьте сеть и повторите.")
                            : String(localized: "Шлюз зарегистрирован. В фоне текст всегда скрыт.")
        }
    }

    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
        if enabled { status = String(localized: "APNs недоступен. Проверьте подпись приложения и сеть.") }
    }

    private func removeNotifications(tag: String?) {
        guard let tag, !tag.isEmpty else { return }
        Task {
            let delivered = await center.deliveredNotifications().map(\.request)
            let pending = await center.pendingNotificationRequests()
            func ids(_ requests: [UNNotificationRequest]) -> [String] {
                requests.filter { $0.content.userInfo["element_device"] as? String == tag }.map(\.identifier)
            }
            center.removeDeliveredNotifications(withIdentifiers: ids(delivered))
            center.removePendingNotificationRequests(withIdentifiers: ids(pending))
        }
    }

    func reset(keepRegistration: Bool = false) {
        registration?.cancel()
        if keepRegistration, let tag = settings?.tag, !tag.isEmpty {
            profiles[tag] = client?.deviceLabel()
        } else {
            removeNotifications(tag: settings?.tag)
        }
        systemCalls?.attach(nil, settings: nil)
        client = nil
        permissionDenied = false
        settings = nil
        route = nil
        target = nil
        preview = nil
        status = ""
    }

    func clearRead(room: String, before: Date, for session: Session) async {
        guard client === session, let tag = settings?.tag, !tag.isEmpty else { return }
        let items = await center.deliveredNotifications()
        guard client === session, settings?.tag == tag else { return }
        let ids = items.compactMap { item -> String? in
            let info = item.request.content.userInfo
            guard item.date <= before, info["element_device"] as? String == tag,
                  info["room_id"] as? String == room else { return nil }
            return item.request.identifier
        }
        if !ids.isEmpty { center.removeDeliveredNotifications(withIdentifiers: ids) }
    }

    func present(_ feed: SyncFeed, protected: Bool, activeRoom: String?) {
        guard !protected, let settings, !changing, UIApplication.shared.applicationState == .active else {
            _ = feed.takeNotices(delivery: .off, active: nil)
            return
        }
        for item in feed.takeNotices(delivery: settings.delivery, active: activeRoom) {
            let route = NoticeRoute(room: item.room, tag: settings.tag, event: item.event)
            if settings.delivery == .preview {
                if history.present(route) { preview = item }
            } else { banner(route) }
        }
    }

    private func banner(_ route: NoticeRoute) {
        guard history.present(route) else { return }
        center.add(UNNotificationRequest(identifier: UUID().uuidString, content: route.content(), trigger: nil)) { _ in }
    }

    // Only the active profile has a sync feed. Never display text from a remote payload.
    func userNotificationCenter(_ center: UNUserNotificationCenter,
                                willPresent notification: UNNotification) async -> UNNotificationPresentationOptions {
        let request = notification.request
        guard lock?.locked == false, UIApplication.shared.applicationState == .active, ready,
              let notice = NoticeRoute.response(request.content.userInfo, identifier: UNNotificationDefaultActionIdentifier),
              let tag = notice.tag else { return [] }
        let parked = profiles[tag] != nil
        if request.trigger is UNPushNotificationTrigger {
            if parked { banner(notice) }
            return []
        }
        guard parked || (!changing && settings.map(notice.matches) == true) else { return [] }
        return [.banner, .sound]
    }

    func receive(_ notice: NoticeRoute) {
        guard history.insert(notice) else { return }
        preview = nil
        route = notice
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter,
                                didReceive response: UNNotificationResponse) async {
        if let notice = NoticeRoute.response(response.notification.request.content.userInfo,
                                             identifier: response.actionIdentifier,
                                             reply: (response as? UNTextInputNotificationResponse)?.userText) {
            receive(notice)
        }
    }
}

struct NoticeControls: View {
    @Environment(\.scenePhase) private var phase
    @ObservedObject var notifications: Notifications

    var body: some View {
        Section("Уведомления на этом устройстве") {
            Picker("Показывать", selection: Binding(
                get: { notifications.settings?.delivery ?? .off },
                set: { choice in Task { await notifications.change(choice) } }
            )) {
                Text("Выключено").tag(Delivery.off)
                Text("Без текста").tag(Delivery.hidden)
                Text("С текстом в приложении").tag(Delivery.preview)
            }
            .pickerStyle(.inline)
            if !notifications.hasGateway {
                Text("Только при открытом приложении. Шлюз фоновых уведомлений не настроен.").font(.footnote)
            }
            if !notifications.status.isEmpty { Text(notifications.status).font(.footnote) }
            if notifications.permissionDenied {
                Link("Настройки уведомлений iOS", destination: URL(string: UIApplication.openNotificationSettingsURLString)!)
            } else if notifications.hasGateway, let mode = notifications.settings?.delivery, mode != .off {
                Button("Обновить регистрацию") { Task { await notifications.change(mode) } }
            }
        }
        .disabled(notifications.changing || notifications.settings == nil)
        .task(id: phase) {
            if phase == .active { await notifications.refreshPermission() }
        }
    }
}
