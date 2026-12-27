import SwiftUI
import UserNotifications

struct NoticeRoute: Equatable {
    let room: String
    let tag: String?
    var event: String? = nil
    var firstAttempt: Int?
    var action: NoticeAction? = nil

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
        guard let room = info["room_id"] as? String, room.first == "!", room.count > 1,
              let event = info["event_id"] as? String, event.first == "$", event.count > 1,
              let tag = info["element_device"] as? String, !tag.isEmpty,
              ![room, event, tag].contains(where: { $0.contains(where: \.isWhitespace) }) else { return nil }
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
    private var seen = [[String]]()

    mutating func insert(_ route: NoticeRoute) -> Bool {
        guard let tag = route.tag, let event = route.event else { return false }
        let key = [tag, route.room, event]
        guard !seen.contains(key) else { return false }
        if seen.count >= 512 { seen.removeFirst() }
        seen.append(key)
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
    weak var lock: AppLock?
    private weak var client: Session?
    private let center = UNUserNotificationCenter.current()
    private let gateway = Bundle.main.object(forInfoDictionaryKey: "MatrixPushGateway") as? String ?? ""
    private let appID = Bundle.main.object(forInfoDictionaryKey: "MatrixPushAppID") as? String ?? ""
    var hasGateway: Bool { !gateway.isEmpty && !appID.isEmpty }

    func application(_ application: UIApplication,
                     didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        center.delegate = self
        return true
    }

    func attach(_ session: Session) async {
        client = session
        permissionDenied = false
        status = ""
        settings = nil
        let saved = try? await Task.detached { try session.noticeSettings() }.value
        guard client === session else { return }
        settings = saved
        if let saved, saved.delivery != .off { await activate(session) }
    }

    private func activate(_ session: Session) async {
        let permission = await center.notificationSettings()
        guard client === session, let settings, settings.delivery != .off else { return }
        permissionDenied = permission.authorizationStatus == .denied
        guard [.authorized, .provisional, .ephemeral].contains(permission.authorizationStatus) else {
            status = String(localized: "Разрешите уведомления в настройках iOS.")
            return
        }
        guard hasGateway else {
            status = String(localized: "Только при открытом приложении. Шлюз фоновых уведомлений не настроен.")
            return
        }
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
            if settings.delivery != .off { await activate(session) }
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
            settings = saved
            center.removeAllPendingNotificationRequests()
            center.removeAllDeliveredNotifications()
            if delivery == .off {
                status = ""
                route = nil
                UIApplication.shared.unregisterForRemoteNotifications()
            } else {
                await activate(session)
            }
        } catch { status = String(localized: "Настройки не изменены. Проверьте подключение и повторите.") }
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data) {
        guard let session = client, let settings, settings.delivery != .off, hasGateway else { return }
        Task {
            do {
                try await Task.detached { [gateway, appID] in
                    try session.registerApns(gateway: gateway, appId: appID,
                                             token: token.base64EncodedString(), tag: settings.tag)
                }.value
                guard client === session, self.settings?.tag == settings.tag else { return }
                status = String(localized: "Шлюз зарегистрирован. В фоне текст всегда скрыт.")
            } catch {
                guard client === session, self.settings?.tag == settings.tag else { return }
                status = String(localized: "Шлюз не зарегистрирован. Проверьте сеть и повторите.")
            }
        }
    }

    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
        if let settings, settings.delivery != .off { status = String(localized: "APNs недоступен. Проверьте подпись приложения и сеть.") }
    }

    func reset() {
        client = nil
        permissionDenied = false
        settings = nil
        route = nil
        target = nil
        status = ""
        center.removeAllPendingNotificationRequests()
        center.removeAllDeliveredNotifications()
        UIApplication.shared.unregisterForRemoteNotifications()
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
            let content = UNMutableNotificationContent()
            content.title = item.title
            content.body = item.body
            content.sound = .default
            content.threadIdentifier = settings.tag + "/" + item.room
            content.userInfo = ["room_id": item.room, "event_id": item.event, "element_device": settings.tag]
            center.add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)) { _ in }
        }
    }

    // Use sync for foreground delivery. Never show a second banner for the APNs copy.
    func userNotificationCenter(_ center: UNUserNotificationCenter,
                                willPresent notification: UNNotification) async -> UNNotificationPresentationOptions {
        let request = notification.request
        guard lock?.locked == false, !(request.trigger is UNPushNotificationTrigger), UIApplication.shared.applicationState == .active,
              let settings, settings.delivery != .off, !changing,
              request.content.userInfo["element_device"] as? String == settings.tag else { return [] }
        return [.banner, .sound]
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter,
                                didReceive response: UNNotificationResponse) async {
        let info = response.notification.request.content.userInfo
        guard response.actionIdentifier == UNNotificationDefaultActionIdentifier,
              let room = info["room_id"] as? String,
              let tag = info["element_device"] as? String, !tag.isEmpty else { return }
        route = NoticeRoute(room: room, tag: tag, event: info["event_id"] as? String)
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
