import UIKit
import XCTest
@testable import Federra

final class ConversationTests: XCTestCase {
    func testPaginationStopsWhenServerReturnsTheSameHead() {
        XCTAssertTrue(HistoryEdge.needsPage(top: -120, viewport: 600))
        XCTAssertFalse(HistoryEdge.needsPage(top: -800, viewport: 600))
        XCTAssertTrue(HistoryEdge.needsPage(top: 230, viewport: 600))
        XCTAssertFalse(HistoryEdge.needsPage(top: 0, viewport: 0))
        XCTAssertTrue(HistoryEdge.stalled(previous: "a", next: "a", more: true))
        XCTAssertFalse(HistoryEdge.stalled(previous: "a", next: "b", more: true))
        XCTAssertFalse(HistoryEdge.stalled(previous: nil, next: nil, more: false))
    }

    func testDirectFlagDoesNotHideThirdPartySenders() {
        XCTAssertFalse(showAuthor(sender: "b", direct: true, peer: "b", joined: 2))
        XCTAssertTrue(showAuthor(sender: "b", direct: true, peer: "b", joined: 3))
        XCTAssertTrue(showAuthor(sender: "a", direct: true, peer: "b", joined: 2))
        XCTAssertTrue(showAuthor(sender: "b", direct: true, peer: nil, joined: 2))
        XCTAssertTrue(showAuthor(sender: "b", direct: true, peer: "b", joined: 0))
        XCTAssertTrue(showAuthor(sender: "b", direct: false, peer: "b", joined: 2))
    }

    private var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 3600)!
        return calendar
    }

    private func post(_ id: String, _ ms: UInt64, _ sender: String = "a") -> Post {
        Post(system: nil, protection: .plain, undecrypted: false, id: id, sender: sender, body: id, mine: false,
             seen: false, readers: [], readerCount: 0, activityCount: 0, pinned: false, edited: false, reactions: [],
             editable: false, forwardable: false, media: nil, durationMs: nil, coordinates: nil,
             filename: nil, fileSize: nil, timestamp: ms, replyTo: nil, threadRoot: nil,
             threadReplies: 0, threadUnread: 0, mentionsMe: false, spans: [], poll: nil)
    }

    func testArchiveFindsAuthorsAndOnlyVisiblePreviewText() {
        let first = post("Берег", 1, "@user:test")
        var second = post("скрыто", 2, "@other:test")
        second.spans = [TextSpan(text: second.body, bold: false, italic: false, code: false, strike: false,
                                 underline: false, link: nil, spoiler: true, quote: false, pre: false)]
        let hit = ArchiveHit(posts: [first, second], target: first.id)
        XCTAssertEqual(hit.matching("", names: [:]), hit.posts)
        XCTAssertEqual(hit.matching("бер", names: [:]), [first])
        XCTAssertEqual(hit.matching("@other", names: [:]), [second])
        XCTAssertEqual(hit.matching("лиза", names: [first.sender: "Лиза"]), [first])
        XCTAssertTrue(hit.matching("скрыто", names: [:]).isEmpty)
    }

    func testActionPanelRespectsCurrentPermissionsAndSpoilers() {
        var item = post("hidden", 1)
        item.forwardable = true
        XCTAssertEqual(MessageAction.primary(for: item, canPin: true), [.reply, .thread, .forward, .copy, .details, .pin])
        item.spans = [TextSpan(text: item.body, bold: false, italic: false, code: false, strike: false,
                              underline: false, link: nil, spoiler: true, quote: false, pre: false)]
        XCTAssertFalse(item.protectedPreview.contains(item.body))
        item.filename = "lake.jpg"
        XCTAssertTrue(MessageAction.additional(for: item).contains(.save))
        item.undecrypted = true
        XCTAssertFalse(MessageAction.additional(for: item).contains(.save))
        item.filename = nil
        XCTAssertFalse(MessageAction.reply.enabled(sending: true, editing: false))
        XCTAssertFalse(MessageAction.reply.enabled(sending: false, editing: true))
        XCTAssertNotEqual(MessageSize.standard.font, MessageSize.small.font)
        item.forwardable = false
        item.threadRoot = "thread"
        XCTAssertEqual(MessageAction.primary(for: item, canPin: false), [.reply, .details])
        XCTAssertFalse(MessageAction.additional(for: item).contains(.delete))
        XCTAssertFalse(MessageAction.mention.enabled(sending: false, editing: true))
        XCTAssertFalse(MessageAction.pin.enabled(sending: true, editing: false))
    }

    @MainActor
    func testSelectionReturnsFromFormattingEvenWhenDocumentIsUnchanged() {
        let draft = Draft(text: "Слово 👋")
        let view = UITextView()
        view.text = draft.text
        view.selectedRange = NSRange(location: 0, length: 5)
        let cursor = NSRange(location: draft.text.utf16.count, length: 0)
        let choice = ComposerSelection(document: draft.document, range: cursor)
        choice.restore(in: view, for: draft.document)
        XCTAssertEqual(view.selectedRange, cursor)
        view.selectedRange = NSRange(location: 0, length: 0)
        choice.restore(in: view, for: Draft(text: draft.text).document)
        XCTAssertEqual(view.selectedRange.location, 0)
    }

    func testMentionOnlyReplacesThePendingToken() {
        XCTAssertEqual(MentionPicker.inserting("@m:test", into: "Привет @ан"), "Привет @m:test ")
        XCTAssertEqual(MentionPicker.inserting("@m:test", into: "@other:test "), "@other:test @m:test ")
    }

    func testHistoryPreviewKeepsTheBodyAndCriticalWarnings() {
        var message = post("history", 1)
        message.protection = .insecureSource
        XCTAssertEqual(message.protectedPreview, message.body)
        XCTAssertNotNil(messageWarning(protection: message.protection))
        message.protection = .mismatchedSender
        XCTAssertTrue(message.protectedPreview.hasPrefix("⚠ "))
    }

    func testLocalSearchReusesOnlyCompletedIndexes() {
        final class Index: HistorySearch, @unchecked Sendable {
            var cancelled = false
            override func cancel() { cancelled = true }
        }
        var local = LocalHistorySearch()
        let first = Index(noHandle: .init())
        XCTAssertTrue(local.begin(first) === first)
        local.finish()
        local.cancel()
        XCTAssertFalse(first.cancelled)
        let second = Index(noHandle: .init())
        XCTAssertTrue(local.begin(second) === first)
        local.cancel()
        XCTAssertTrue(first.cancelled)
        XCTAssertTrue(local.begin(second) === second)
    }

    func testSearchUsesLocalDayAcrossDaylightSaving() throws {
        var local = calendar
        local.timeZone = try XCTUnwrap(TimeZone(identifier: "Europe/Berlin"))
        let day = try XCTUnwrap(local.date(from: DateComponents(year: 2026, month: 3, day: 29)))
        let query = SearchFilters(day: day).query(calendar: local)
        XCTAssertEqual(query.since, UInt64(day.timeIntervalSince1970 * 1000))
        XCTAssertEqual(try XCTUnwrap(query.until) - XCTUnwrap(query.since), 23 * 3600_000)
    }

    @MainActor
    func testSwitchAccountWhileSearchPageArrives() async throws {
        let account = ActiveAccount()
        let original = Session(noHandle: .init())
        account.client = original
        let page = HistoryPage(hits: [], contexts: [:], more: false, next: nil)
        let stale = try await account.searchPage(for: original) {
            account.client = Session(noHandle: .init())
            return page
        }
        XCTAssertNil(stale)
        let current = try await account.searchPage(for: XCTUnwrap(account.client)) { page }
        XCTAssertEqual(current, page)
    }

    @MainActor
    func testOldActivationCannotReplaceReopenedAccount() {
        let account = ActiveAccount()
        let first = Session(noHandle: .init())
        account.client = first
        let generation = account.generation
        XCTAssertTrue(account.matches(first, generation: generation))
        account.client = Session(noHandle: .init())
        account.client = first
        XCTAssertFalse(account.matches(first, generation: generation))
        XCTAssertTrue(account.matches(first, generation: account.generation))
    }

    func testBatchKeepsTimelineOrderAndOnlyDeletesOwnMessages() {
        var first = post("first", 12)
        first.mine = true
        first.forwardable = true
        var second = post("second", 12)
        second.filename = "notes.txt"
        let third = post("third", 13)
        let timeline = [first, second, third]
        var ids: Set<String> = [second.id, first.id, "gone"]
        let batch = MessageBatch(posts: timeline, selected: ids)
        XCTAssertEqual(batch.posts.map(\.id), ["first", "second"])
        XCTAssertEqual(batch.own, ["first"])
        XCTAssertTrue(batch.canForward)
        ids.remove(first.id)
        let retry = MessageBatch(posts: timeline, selected: ids)
        XCTAssertEqual(retry.posts.map(\.id), ["second"])
        XCTAssertTrue(retry.own.isEmpty)
        ids.insert(third.id)
        XCTAssertFalse(MessageBatch(posts: timeline, selected: ids).canForward)
    }

    func testCallReceiptRequiresVisibleInvitationAndTracksHiddenEnd() {
        let message = post("text", 100)
        var call = post("ring", 101)
        call.system = .call
        XCTAssertFalse(MessageLayout(previous: message, post: call, unread: false).continued)
        XCTAssertFalse(MessageLayout(previous: call, post: message, unread: false).continued)
        let posts = [message, call]
        XCTAssertEqual(UnreadJump(posts: posts, first: "text", badge: 1, hasOlder: false)?.count, 1)
        let activity = ChatActivity(active: true, locked: false, online: true, searching: false, covered: false)
        XCTAssertNil(activity.readTarget(posts: posts, firstUnread: "text", unread: 1, marked: false, latest: "text", visible: "ring"))
        XCTAssertNil(activity.readTarget(posts: posts, firstUnread: "text", unread: 1, marked: false, latest: "ring", visible: "text"))
        XCTAssertEqual(activity.readTarget(posts: posts, firstUnread: nil, unread: 1, marked: false, latest: "ring", visible: "ring"), "ring")
        XCTAssertEqual(activity.readTarget(posts: posts, firstUnread: nil, unread: 2, marked: false, latest: "end", visible: "ring", callEnd: "end"), "end")
        XCTAssertNil(activity.readTarget(posts: posts, firstUnread: nil, unread: 2, marked: false, latest: "new", visible: "ring", callEnd: "end"))
        XCTAssertNil(activity.readTarget(posts: [], firstUnread: nil, unread: 2, marked: false, latest: "end", visible: nil, callEnd: "end"))
    }

    func testMessageGroupsUseLocalDaysAndStrictInterval() {
        let first = post("1", 1_000)
        let next = post("2", 300_999)
        func layout(_ previous: Post?, _ current: Post, unread: Bool = false) -> MessageLayout {
            MessageLayout(previous: previous, post: current, unread: unread, calendar: calendar)
        }
        XCTAssertTrue(layout(nil, first).showDate)
        XCTAssertTrue(layout(first, next).continued)
        XCTAssertFalse(layout(first, next, unread: true).continued)
        XCTAssertFalse(layout(first, post("3", 301_000)).continued)
        XCTAssertFalse(layout(next, first).continued)
        XCTAssertFalse(layout(first, post("4", 1_100, "b")).continued)
        let midnight = layout(post("5", 82_799_999), post("6", 82_800_000))
        XCTAssertTrue(midnight.showDate)
        XCTAssertFalse(midnight.continued)
        var reply = next
        reply.replyTo = first.id
        XCTAssertFalse(layout(first, reply).continued)
        var root = first
        root.threadReplies = 1
        XCTAssertFalse(layout(root, next).continued)
        root.threadReplies = 0
        root.reactions = [Reaction(key: "👍", count: 1, mine: false)]
        XCTAssertFalse(layout(root, next).continued)
    }

    func testReadersUseOnlyThePublicPrefixForThisMessage() {
        let readers = (0..<23).map { "@r\($0):test" }
        var item = post("1", 1_000)
        item.mine = true
        item.readerCount = 20
        XCTAssertEqual(Array(item.readBy(readers)), Array(readers.prefix(20)))
        item.activityCount = 21
        XCTAssertEqual(item.wroteLater(readers, readers: readers), [readers[20]])
        item.readerCount = 0
        XCTAssertTrue(item.readBy(readers).isEmpty)
    }

    func testJumpUsesTheActualReceiptAndExcludesThreadReplies() {
        var items = (0..<5).map { post(String($0), 1_000) }
        items[2].mine = true
        items[3].threadRoot = "0"
        XCTAssertEqual(UnreadJump(posts: items, first: "1", badge: 9, hasOlder: true), .message("1", 2))
        XCTAssertEqual(UnreadJump(posts: items, first: nil, badge: 9, hasOlder: true), .earlier(9))
        XCTAssertNil(UnreadJump(posts: items, first: nil, badge: 9, hasOlder: false))
        XCTAssertNil(UnreadJump(posts: items, first: nil, badge: 0, hasOlder: true))
    }

    func testScrollFollowsOnlyAtEndAndSurvivesPrependAndRemoval() {
        let items = (0..<5).map { post(String($0), 1_000) }
        let old = Array(items[1...3])
        XCTAssertEqual(readingPosition("2", old: old, new: items, older: true), "2")
        XCTAssertEqual(readingPosition("2", old: old, new: items, older: false), "2")
        XCTAssertEqual(readingPosition("3", old: old, new: items, older: true), "3")
        XCTAssertEqual(readingPosition("3", old: old, new: items, older: false), "4")
        XCTAssertEqual(readingPosition("2", old: old, new: items.filter { $0.id != "2" }, older: false), "3")
        XCTAssertEqual(readingPosition(nil, old: [], new: items, older: false), "4")
    }

    func testViewportFollowsOnlyAPreviouslyVisibleTailDuringResize() {
        let short = ChatViewport(height: 640, atEnd: true)
        let keyboard = ChatViewport(height: 300, atEnd: false)
        let dictation = ChatViewport(height: 240, atEnd: false)
        XCTAssertTrue(keyboard.shouldFollow(from: short, dragging: false))
        XCTAssertTrue(dictation.shouldFollow(from: ChatViewport(height: 300, atEnd: true), dragging: false))
        XCTAssertFalse(keyboard.shouldFollow(from: short, dragging: true))
        XCTAssertFalse(dictation.shouldFollow(from: keyboard, dragging: false))
        XCTAssertFalse(keyboard.shouldFollow(from: ChatViewport(height: 300, atEnd: true), dragging: false))
        XCTAssertFalse(short.shouldFollow(from: dictation, dragging: false))
    }

    func testPinsRejectResponsesForDifferentRoomsAndHiddenMessages() {
        let request = PinRequest(room: "a", ids: ["blocked", "deleted", "old", "new"], missing: ["old"], blocked: ["x"])
        let result = PinnedPosts(posts: [post("old", 1), post("deleted", 2), post("new", 3), post("removed", 4)], incomplete: false)
        let local = [post("new", 5), post("blocked", 6, "x")]
        let visible = request.visible(local, response: (request, result))
        XCTAssertEqual(visible.map(\.id), ["new", "old"])
        XCTAssertEqual(visible.first?.timestamp, 5)
        var other = request
        other.room = "b"
        XCTAssertEqual(other.visible(local, response: (request, result)).map(\.id), ["new"])
        other = request
        other.missing = []
        XCTAssertEqual(other.visible(local, response: (request, result)).map(\.id), ["new"])
        XCTAssertEqual(request.visible(local, response: nil).map(\.id), ["new"])
    }

    func testSendLocksOnceAndLateCompletionOnlyClearsItsSnapshot() {
        var busy = false
        XCTAssertFalse(Draft().beginSend(&busy))
        var current = Draft(text: "Ответ", reply: "a")
        let sent = current
        XCTAssertTrue(sent.beginSend(&busy))
        XCTAssertFalse(sent.beginSend(&busy))
        busy = false
        XCTAssertTrue(sent.beginSend(&busy))
        XCTAssertEqual(current, sent)
        current.reply = "b"
        XCTAssertNotEqual(current, sent)
        current.reply = "a"
        XCTAssertNotEqual(current, sent)
        current = sent
        current.text = "Другой ответ"
        XCTAssertNotEqual(current, sent)
        current.text = "Ответ"
        XCTAssertNotEqual(current, sent)
        current = sent
        current.document = current.document.formatted(start: 0, end: 5, action: .bold, url: nil)
        XCTAssertNotEqual(current, sent)
        XCTAssertNil(sent.document.html())
    }

    func testCyrillicMentionKeepsFormattedDraftAndReply() {
        var draft = Draft(text: "Привет @АЛЁ", reply: "target")
        draft.document = draft.document.formatted(start: 0, end: 6, action: .bold, url: nil)
        XCTAssertEqual(mentionQuery(text: draft.text), "алё")
        let cursor = ComposerSelection(document: draft.document, range: NSRange(location: draft.text.utf16.count, length: 0))
        draft.text = completeMention(text: draft.text, sender: "@alyona:example.org")
        XCTAssertNil(cursor.range(in: draft.document))
        XCTAssertEqual(draft.text, "Привет @alyona:example.org ")
        let restored = Draft(text: draft.text, reply: draft.reply, html: draft.document.draftHtml())
        XCTAssertEqual(restored.reply, "target")
        XCTAssertEqual(restored.document.spans().first?.text, "Привет")
        XCTAssertEqual(restored.document.spans().first?.bold, true)
    }

    func testEmojiReplacesSelectionAtUTF16CursorAndPreservesStyles() {
        var draft = Draft(text: "🦀 До конца")
        draft.document = draft.document.formatted(start: 3, end: 5, action: .italic, url: nil)
        let next = draft.insert("👩‍💻", at: NSRange(location: 3, length: 2))
        XCTAssertEqual(draft.text, "🦀 👩‍💻 конца")
        XCTAssertEqual(draft.document.spans().first(where: { $0.italic })?.text, "👩‍💻")
        XCTAssertEqual(next.location, "🦀 👩‍💻".utf16.count)
        _ = draft.insert("🔥", at: next)
        XCTAssertEqual(draft.text, "🦀 👩‍💻🔥 конца")
        XCTAssertEqual(Set(emojiChoices()).count, emojiChoices().count)
    }

    func testSwipeReplyIgnoresVerticalAndReverseDrags() {
        XCTAssertEqual(SwipeReply.progress(CGSize(width: -54, height: 8), rtl: false), 54)
        XCTAssertEqual(SwipeReply.progress(CGSize(width: -90, height: 80), rtl: false), 0)
        XCTAssertEqual(SwipeReply.progress(CGSize(width: 64, height: 0), rtl: false), 0)
        XCTAssertEqual(SwipeReply.progress(CGSize(width: 64, height: 0), rtl: true), 64)
    }
}

extension ConversationTests {
    func testAutomaticReadNeedsVisibleCurrentDecryptedTail() {
        var hidden = post("locked", 10)
        hidden.undecrypted = true
        let posts = [hidden, post("last", 20)]
        var activity = ChatActivity(active: true, locked: false, online: true, searching: false, covered: false)
        func target(_ first: String? = "last", unread: UInt64 = 1, marked: Bool = false,
                    latest: String = "last", visible: String? = "last") -> String? {
            activity.readTarget(posts: posts, firstUnread: first, unread: unread,
                                marked: marked, latest: latest, visible: visible)
        }
        XCTAssertEqual(target(), "last")
        activity.covered = true
        XCTAssertNil(target())
        XCTAssertFalse(activity.canPublish)
        activity.covered = false
        XCTAssertEqual(target(), "last")
        XCTAssertNil(target("locked"))
        XCTAssertNil(target("outside"))
        XCTAssertNil(target(nil))
        XCTAssertNil(target(nil, unread: 0))
        XCTAssertNil(target(marked: true))
        XCTAssertNil(target(latest: "new"))
        XCTAssertNil(target(visible: nil))
        XCTAssertNil(target(visible: "locked"))
        XCTAssertEqual(activity.readTarget(posts: [posts[1]], firstUnread: nil, unread: 1,
                                           marked: false, latest: "last", visible: "last"), "last")
        for flag in [\ChatActivity.locked, \.searching, \.covered, \.online, \.active] {
            activity[keyPath: flag].toggle()
            XCTAssertNil(target())
            XCTAssertFalse(activity.canPublish)
            XCTAssertEqual(activity.canNavigate, flag == \ChatActivity.online)
            activity[keyPath: flag].toggle()
        }
        XCTAssertTrue(activity.canNavigate)
        XCTAssertTrue(activity.canPublish)
    }
}
