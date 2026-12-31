import AVFAudio
import CallKit
import PushKit
import UserNotifications
import UIKit

struct FinishedCalls {
    private var recent = [NoticeRoute]()

    mutating func remember(_ route: NoticeRoute?) {
        guard let route, !recent.contains(route) else { return }
        if recent.count == 64 { recent.removeFirst() }
        recent.append(route)
    }

    func contains(_ route: NoticeRoute?) -> Bool {
        guard let route else { return false }
        return recent.contains(route)
    }

    func shouldDecline(_ call: CallInfo, tag: String) -> Bool {
        call.phase == .incoming && contains(NoticeRoute(room: call.room, tag: tag, event: call.id))
    }
}

// A VoIP push is a wake-up hint. Only the matching encrypted room's sync event can open media.
struct PushCall {
    let id = UUID()
    let route: NoticeRoute?
    var requestedVideo: Bool?
    var prompted = false
    var matched = false

    func displaced(by other: CallInfo?) -> Bool {
        matched || other?.phase.finished == false
    }

    func canRing(tag: String, info: CallInfo?) -> Bool {
        guard !tag.isEmpty, route?.tag == tag else { return false }
        guard let info else { return true }
        if matches(info, tag: tag) { return info.phase == .incoming }
        return info.phase.finished
    }

    func matches(_ call: CallInfo, tag: String) -> Bool {
        route?.tag == tag && !tag.isEmpty && route?.event == call.id && route?.room == call.room
    }
}

@MainActor
final class SystemCalls: NSObject, @preconcurrency PKPushRegistryDelegate, @preconcurrency CXProviderDelegate {
    private let gateway: String
    private let appID: String
    private let registry = PKPushRegistry(queue: .main)
    private let controller = CXCallController()
    private let provider: CXProvider
    private weak var session: Session?
    private var tag = ""
    private var current: PushCall?
    var waitingForSync: Bool { current?.matched == false }
    private var declined = FinishedCalls()
    private var finished = FinishedCalls()
    private var answer: CXAnswerCallAction?
    private var registration: Task<Void, Never>?

    init?(bundle: Bundle = .main) {
        guard let gateway = bundle.object(forInfoDictionaryKey: "MatrixVoIPGateway") as? String,
              let url = URL(string: gateway), url.scheme == "https", url.host?.isEmpty == false,
              url.user == nil, url.password == nil,
              let appID = bundle.object(forInfoDictionaryKey: "MatrixVoIPAppID") as? String,
              !appID.isEmpty, appID != bundle.object(forInfoDictionaryKey: "MatrixPushAppID") as? String,
              let modes = bundle.object(forInfoDictionaryKey: "UIBackgroundModes") as? [String],
              modes.contains("voip") else { return nil }
        self.gateway = gateway
        self.appID = appID
        let config = CXProviderConfiguration()
        config.includesCallsInRecents = false
        config.maximumCallGroups = 1
        config.maximumCallsPerCallGroup = 1
        config.supportsVideo = true
        provider = CXProvider(configuration: config)
        super.init()
        provider.setDelegate(self, queue: .main)
        registry.delegate = self
        registry.desiredPushTypes = [.voIP]
    }

    func attach(_ client: Session?, settings: NoticeSettings?) {
        let nextTag = settings?.delivery == .off ? "" : (settings?.tag ?? "")
        if (session != nil && session !== client) || (current != nil && current?.route?.tag != nextTag) {
            finish(.remoteEnded)
        }
        session = client
        tag = nextTag
        if let token = registry.pushToken(for: .voIP) { register(token) }
    }

    private func register(_ token: Data) {
        guard let session, !tag.isEmpty else { return }
        let previous = registration
        registration = Task.detached { [gateway, appID, tag] in
            await previous?.value
            try? session.registerVoip(gateway: gateway, appId: appID, token: token.base64EncodedString(), tag: tag)
        }
    }

    func pushRegistry(_ registry: PKPushRegistry, didUpdate credentials: PKPushCredentials, for type: PKPushType) {
        if type == .voIP { register(credentials.token) }
    }

    func pushRegistry(_ registry: PKPushRegistry, didInvalidatePushTokenFor type: PKPushType) {
        guard type == .voIP, let session else { return }
        let previous = registration
        registration = Task.detached {
            await previous?.value
            try? session.removeVoip()
        }
    }

    func pushRegistry(_ registry: PKPushRegistry, didReceiveIncomingPushWith payload: PKPushPayload,
                      for type: PKPushType, completion: @escaping () -> Void) {
        let route = NoticeRoute.response(payload.dictionaryPayload, identifier: UNNotificationDefaultActionIdentifier)
        let duplicate = current != nil && current?.route == route
        let call = (duplicate ? current : nil) ?? PushCall(route: route)
        let reject = route == nil || finished.contains(route) || (!duplicate && (current != nil
            || (session != nil && !call.canRing(tag: tag, info: session?.callInfo()))))
        if !reject { current = call }
        let update = CXCallUpdate()
        update.remoteHandle = CXHandle(type: .generic, value: "Federra")
        update.supportsHolding = false
        update.supportsGrouping = false
        update.supportsUngrouping = false
        update.supportsDTMF = false
        provider.reportNewIncomingCall(with: call.id, update: update) { [weak self] error in
            DispatchQueue.main.async {
                defer { completion() }
                guard let self else { return }
                if error == nil && (reject || self.current?.id != call.id) {
                    self.provider.reportCall(with: call.id, endedAt: Date(), reason: .failed)
                } else if error != nil && !duplicate && self.current?.id == call.id {
                    self.clear()
                }
            }
        }
        guard !duplicate, !reject else { return }
        Task {
            try? await Task.sleep(for: .seconds(25))
            if current?.id == call.id && current?.matched == false {
                declined.remember(call.route)
                finish(.unanswered)
            }
        }
    }

    func locked() {
        guard let call = current else { return }
        declined.remember(call.route)
        finish(.remoteEnded)
    }

    private func finish(_ reason: CXCallEndedReason) {
        guard let call = current else { return }
        clear()
        provider.reportCall(with: call.id, endedAt: Date(), reason: reason)
    }

    private func clear() {
        answer?.fail()
        answer = nil
        finished.remember(current?.route)
        current = nil
    }

    func cancelAnswer(_ event: String) {
        guard let call = current, call.route?.event == event else { return }
        declined.remember(call.route)
        if let info = session?.callInfo(), call.matches(info, tag: tag) { session?.endCall(id: event) }
        finish(.unanswered)
    }

    // An answer from our full-screen invitation must also dismiss the matching system ring.
    func requestAnswer(_ request: Calls.Request) -> Bool {
        guard let event = request.answer, let call = current, let info = session?.callInfo(),
              info.phase == .incoming, info.room == request.room, event == info.id,
              call.matches(info, tag: tag), answer == nil else { return false }
        guard call.requestedVideo == nil else { return true }
        current?.requestedVideo = request.video
        controller.request(CXTransaction(action: CXAnswerCallAction(call: call.id))) { [weak self] error in
            guard error != nil else { return }
            Task { @MainActor in
                guard let self, self.current?.id == call.id, self.answer == nil else { return }
                self.finish(.failed)
            }
        }
        return true
    }

    func reconcile(_ info: CallInfo?, active: Bool, calls: Calls) {
        if let info, declined.shouldDecline(info, tag: tag) {
            session?.endCall(id: info.id)
            return
        }
        if let info, info.phase.finished && info.id.first == "$" {
            finished.remember(NoticeRoute(room: info.room, tag: tag, event: info.id))
        }
        guard let call = current else { return }
        guard let info, call.matches(info, tag: tag) else {
            if call.displaced(by: info) { finish(.remoteEnded) }
            return
        }
        if info.phase.finished { finish(.remoteEnded); return }
        current?.matched = true
        guard let answer else { return }
        if info.phase == .active && calls.window != nil {
            answer.fulfill()
            self.answer = nil
        } else if active && !call.prompted && info.phase == .incoming && !calls.recording && !calls.starting {
            current?.prompted = true
            calls.request = .init(room: info.room, video: call.requestedVideo ?? false, answer: info.id)
        }
    }

    func providerDidReset(_ provider: CXProvider) {
        declined.remember(current?.route)
        if let info = session?.callInfo(), current?.matches(info, tag: tag) == true { session?.endCall(id: info.id) }
        clear()
    }

    func provider(_ provider: CXProvider, perform action: CXAnswerCallAction) {
        guard action.callUUID == current?.id, answer == nil else { action.fail(); return }
        do {
            try AVAudioSession.sharedInstance().setCategory(.playAndRecord, mode: .voiceChat, options: [.allowBluetoothHFP])
            answer = action
        } catch {
            action.fail()
            finish(.failed)
        }
    }

    func provider(_ provider: CXProvider, timedOutPerforming action: CXAction) {
        guard let pending = answer, pending.uuid == action.uuid else { return }
        answer = nil
        if let event = current?.route?.event { cancelAnswer(event) }
    }

    func provider(_ provider: CXProvider, perform action: CXEndCallAction) {
        guard let call = current, call.id == action.callUUID else { action.fail(); return }
        declined.remember(call.route)
        if let info = session?.callInfo(), call.matches(info, tag: tag) { session?.endCall(id: info.id) }
        clear()
        action.fulfill()
    }
}
