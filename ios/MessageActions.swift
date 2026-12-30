import SwiftUI

enum MessageAction: Hashable {
    case reply, thread, forward, copy, details, pin, unpin, select, react, moderate, mention, edit, delete, save

    static func primary(for post: Post, canPin: Bool) -> [Self] {
        var result: [Self] = [.reply]
        if post.threadRoot == nil { result.append(.thread) }
        if post.forwardable || post.filename != nil { result.append(.forward) }
        if !post.undecrypted { result.append(.copy) }
        result.append(.details)
        if canPin { result.append(post.pinned ? .unpin : .pin) }
        return result
    }

    static func additional(for post: Post) -> [Self] {
        var result: [Self] = [.select, .react]
        if post.filename != nil && !post.undecrypted { result.append(.save) }
        if !post.mine { result += [.moderate, .mention] }
        if post.editable { result.append(.edit) }
        if post.mine { result.append(.delete) }
        return result
    }

    func enabled(sending: Bool, editing: Bool) -> Bool {
        switch self {
        case .copy, .details, .moderate: true
        case .select, .mention, .edit, .reply: !sending && !editing
        default: !sending
        }
    }

    var label: (LocalizedStringKey, String) {
        switch self {
        case .reply: ("Ответить", "arrowshape.turn.up.left")
        case .thread: ("Открыть ветку", "bubble.left.and.bubble.right")
        case .forward: ("Переслать", "arrowshape.turn.up.right")
        case .copy: ("Скопировать", "square.on.square")
        case .details: ("Сведения", "info.circle")
        case .pin: ("Закрепить", "pin")
        case .unpin: ("Открепить…", "pin.slash")
        case .select: ("Выбрать", "checkmark.circle")
        case .react: ("Реакция", "face.smiling")
        case .moderate: ("Автор и модерация", "person.crop.circle")
        case .mention: ("Упомянуть", "at")
        case .edit: ("Изменить", "pencil")
        case .delete: ("Удалить…", "trash")
        case .save: ("Сохранить", "arrow.down.doc")
        }
    }
}

struct MessageActions: View {
    let post: Post
    let author: String
    let canPin: Bool
    let sending: Bool
    let editing: Bool
    let informed: Bool
    let close: () -> Void
    let choose: (MessageAction) -> Void
    let react: (String) -> Void
    @State private var confirm: String?
    @Environment(\.dynamicTypeSize) private var size
    @Environment(\.accessibilityReduceTransparency) private var opaque

    var body: some View {
        GeometryReader { bounds in
            ZStack {
                Button("Закрыть", action: close)
                    .buttonStyle(.plain).frame(maxWidth: .infinity, maxHeight: .infinity)
                    .foregroundStyle(.clear).background(opaque ? AnyShapeStyle(ChatStyle.surface) : AnyShapeStyle(.ultraThinMaterial))
                    .overlay(Color.black.opacity(0.17).allowsHitTesting(false))
                    .contentShape(Rectangle()).onTapGesture(perform: close).ignoresSafeArea()
                    .accessibilitySortPriority(-1)
                ViewThatFits(in: .vertical) {
                    panel.fixedSize(horizontal: false, vertical: true)
                    ScrollView { panel }.scrollBounceBehavior(.basedOnSize)
                }
                .frame(maxWidth: 440)
                .padding(.horizontal, 23).padding(.vertical, 8)
            }
            .frame(width: bounds.size.width, height: bounds.size.height)
        }
        .accessibilityAddTraits(.isModal)
        .accessibilityAction(.escape) { close() }
        .alert("Реакция", isPresented: Binding(get: { confirm != nil }, set: { if !$0 { confirm = nil } }),
               presenting: confirm) { key in
            Button { react(key) } label: { Text(verbatim: key) }
            Button("Отмена", role: .cancel) {}
        } message: { _ in Text("Сервер видит реакцию и ID сообщения.") }
    }

    private var panel: some View {
        VStack(alignment: post.mine ? .trailing : .leading, spacing: 10) {
            ViewThatFits(in: .horizontal) {
                reactionStrip
                ScrollView(.horizontal, showsIndicators: false) { reactionStrip }
            }
            .padding(.vertical, 5).frame(maxWidth: .infinity).background(ChatStyle.paper, in: Capsule())
            HStack(alignment: .top, spacing: 0) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: author).font(.callout.bold()).foregroundStyle(.tint).lineLimit(1)
                    Text(verbatim: post.protectedPreview).font(.callout).lineLimit(3)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Menu {
                    ForEach(MessageAction.additional(for: post), id: \.self) { action in
                        Button(role: action == .delete ? .destructive : nil) { choose(action) } label: {
                            Label(action.label.0, systemImage: action.label.1)
                        }.disabled(!action.enabled(sending: sending, editing: editing))
                    }
                } label: {
                    Label("Ещё", systemImage: "ellipsis").labelStyle(.iconOnly).frame(width: 44, height: 44)
                }
            }
            .padding(.leading, 12).padding(.vertical, 10)
            .background(ChatStyle.paper, in: RoundedRectangle(cornerRadius: 16))
            let items = MessageAction.primary(for: post, canPin: canPin)
            VStack(spacing: 0) {
                ForEach(items, id: \.self) { action in
                    if action != items.first { Divider().padding(.leading, 15) }
                    Button { choose(action) } label: {
                        HStack(spacing: 14) {
                            Image(systemName: action.label.1).font(.title3.weight(.light))
                                .foregroundStyle(.secondary).frame(width: 20)
                            Text(action.label.0).font(.callout).multilineTextAlignment(.leading)
                        }
                        .padding(.horizontal, 15).padding(.vertical, 7)
                        .frame(maxWidth: .infinity, minHeight: 48.5, alignment: .leading).contentShape(Rectangle())
                    }.disabled(!action.enabled(sending: sending, editing: editing))
                }
            }
            .buttonStyle(.plain).background(ChatStyle.paper, in: RoundedRectangle(cornerRadius: 19))
            .containerRelativeFrame(.horizontal) { width, _ in
                min(440, width - 46) * (size.isAccessibilitySize ? 1 : 0.88)
            }
        }
    }

    private var reactionStrip: some View {
        HStack(spacing: 3) {
            ForEach(["❤️", "👍", "🔥", "😂", "👏", "😍"], id: \.self) { key in
                let mine = post.reactions.contains { $0.key == key && $0.mine }
                Button {
                    if informed { react(key) } else { confirm = key }
                } label: {
                    Text(verbatim: key).font(.title2).frame(minWidth: 44, minHeight: 44)
                        .background(Color.accentColor.opacity(mine ? 0.17 : 0), in: Circle())
                }
                .accessibilityAddTraits(mine ? .isSelected : [])
                .disabled(sending)
            }
        }.fixedSize()
    }
}
