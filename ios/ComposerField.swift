import SwiftUI

extension Draft {
    mutating func insert(_ value: String, at selection: NSRange?) -> NSRange {
        var body = text
        let range = selection.flatMap { Range($0, in: body) } ?? body.endIndex..<body.endIndex
        let cursor = body[..<range.lowerBound].utf16.count + value.utf16.count
        body.replaceSubrange(range, with: value)
        document = document.updated(text: body, caret: UInt64(cursor))
        return NSRange(location: cursor, length: 0)
    }
}

struct EmojiGrid: View {
    var reactions: [Reaction] = []
    let choose: (String) -> Void

    var body: some View {
        let keys = emojiChoices()
        let extra = reactions.map(\.key).filter { !keys.contains($0) }
        ScrollView {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 44), spacing: 2)], spacing: 4) {
                ForEach(extra + keys, id: \.self) { key in
                    let mine = reactions.contains { $0.key == key && $0.mine }
                    Button { choose(key) } label: {
                        Text(verbatim: key).font(.title2).lineLimit(1)
                            .frame(width: 44, height: 44)
                            .background(Color.accentColor.opacity(mine ? 0.18 : 0), in: Circle())
                            .contentShape(Rectangle())
                    }
                    .accessibilityLabel(Text(verbatim: mine ? String(localized: "Убрать реакцию \(key)") : key))
                    .accessibilityAddTraits(mine ? .isSelected : [])
                }
            }.padding(.horizontal)
        }
    }
}

// A completion from the mention picker replaces the text outside UITextView.
struct ComposerSelection {
    let document: Document
    let range: NSRange

    func range(in current: Document) -> NSRange? {
        current === document ? range : nil
    }

    @MainActor
    func restore(in view: UITextView, for current: Document) {
        guard let range = range(in: current), NSMaxRange(range) <= view.textStorage.length,
              view.selectedRange != range else { return }
        view.selectedRange = range
    }
}

struct MentionRoom {
    let session: Session
    let room: String
    let online: Bool
}

struct ComposerField: View {
    var mentions: MentionRoom?
    var covered: Binding<Bool>?
    @State private var mentionSource: String?
    @Binding var draft: Draft
    @Binding var focused: Bool
    let placeholder: String
    @State private var selection: ComposerSelection?
    @State private var formatting = false
    @State private var formatFocused = false
    @State private var mentionAfterFormatting = false
    @State private var emoji = false
    @State private var link = false
    @State private var url = ""

    var body: some View {
        HStack(alignment: .bottom, spacing: 0) {
            ComposerEditor(document: $draft.document, selection: $selection,
                           focused: $focused, placeholder: placeholder)
                .frame(minHeight: 44)
                .overlay(alignment: .leading) {
                    if draft.text.isEmpty {
                        Text(placeholder).foregroundStyle(.secondary).padding(.leading, 10)
                            .lineLimit(1).minimumScaleFactor(0.55).allowsHitTesting(false).accessibilityHidden(true)
                    }
                }
            Button { focused = false; formatting = true } label: {
                Image(systemName: "textformat").frame(width: 44, height: 44)
            }.accessibilityLabel("Форматирование")
            Button { focused = false; emoji = true } label: {
                Image(systemName: "face.smiling").font(.title3).frame(width: 44, height: 44)
            }.accessibilityLabel("Вставить эмодзи")
        }
        .tint(.secondary)
        .background(ChatStyle.paper, in: RoundedRectangle(cornerRadius: 23))
        .overlay { RoundedRectangle(cornerRadius: 23).stroke(Color.secondary.opacity(0.18), lineWidth: 0.7) }
        .onChange(of: mentionSource != nil || formatting || mentionAfterFormatting || emoji || link) { _, presented in covered?.wrappedValue = presented }
        .onChange(of: draft.text) { _, value in
            if focused, !formatting, !emoji, mentionSource == nil, mentionQuery(text: value) == "" { showPeople() }
        }
        .fullScreenCover(isPresented: Binding(get: { mentionSource != nil }, set: { if !$0 { mentionSource = nil } }),
                         onDismiss: { focused = true }) {
            if let mentions, let mentionSource {
                MentionPicker(session: mentions.session, room: mentions.room, online: mentions.online,
                              source: mentionSource, text: $draft.text)
            }
        }
        .fullScreenCover(isPresented: $formatting, onDismiss: {
            if mentionAfterFormatting {
                mentionAfterFormatting = false
                showPeople()
            } else { focused = true }
        }) { formatPanel }
        .sheet(isPresented: $emoji, onDismiss: { focused = true }) {
            NavigationStack {
                EmojiGrid { key in
                    let range = draft.insert(key, at: selection?.range(in: draft.document))
                    selection = ComposerSelection(document: draft.document, range: range)
                }
                    .navigationTitle("Вставить эмодзи").navigationBarTitleDisplayMode(.inline)
                    .toolbar { Button("Готово") { emoji = false } }
            }.presentationDetents([.medium, .large]).presentationDragIndicator(.visible)
        }
    }

    private var formatPanel: some View {
        VStack(spacing: 0) {
            ProfileBar(title: "Форматирование") { Color.clear }
            ScrollView {
                VStack(spacing: 16) {
                    InsetCard {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Сообщение").font(.footnote).foregroundStyle(.secondary)
                            ComposerEditor(document: $draft.document, selection: $selection,
                                           focused: $formatFocused, placeholder: placeholder)
                                .frame(minHeight: 44)
                        }.padding(14)
                    }
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 78), spacing: 6)], spacing: 6) {
                        format("Жирный", "bold", .bold)
                        format("Курсив", "italic", .italic)
                        format("Зачёркнутый", "strikethrough", .strike)
                        format("Моноширинный", "chevron.left.forwardslash.chevron.right", .code)
                    }
                    InsetCard {
                        if mentions != nil {
                            Button { mentionAfterFormatting = true; formatting = false } label: {
                                ProfileRow(title: "Упомянуть", symbol: "at")
                            }
                            Divider()
                        }
                        Button { url = ""; link = true } label: { ProfileRow(title: "Ссылка…", symbol: "link") }
                            .disabled((selection?.range(in: draft.document)?.length ?? 0) == 0)
                        Divider()
                        DisclosureGroup("Ещё") {
                            LazyVGrid(columns: [GridItem(.adaptive(minimum: 92))]) {
                                format("Подчёркнутый", "underline", .underline)
                                format("Спойлер", "eye.slash", .spoiler)
                                format("Цитата", "text.quote", .quote)
                                format("Блок кода", "curlybraces", .pre)
                                format("Маркированный список", "list.bullet", .bullet)
                                format("Нумерованный список", "list.number", .ordered)
                                format("Очистить форматирование", "eraser", .clear)
                            }
                        }.padding(15)
                    }.buttonStyle(.plain)
                    Button("Готово") { formatting = false }.buttonStyle(PrimaryActionStyle())
                }.padding(.horizontal, 16)
            }.scrollDismissesKeyboard(.interactively)
        }.background(ChatStyle.surface).tint(.accentColor)
        .alert("Адрес ссылки", isPresented: $link) {
            TextField("https://", text: $url).keyboardType(.URL).textInputAutocapitalization(.never)
            Button("Сохранить") { apply(.link, url: url) }.disabled(!inspectLink(url: url).safe)
            Button("Отмена", role: .cancel) {}
        }
    }

    private func showPeople() {
        guard mentions != nil else { return }
        focused = false
        mentionSource = draft.text
    }

    private func format(_ label: LocalizedStringKey, _ icon: String, _ action: Format) -> some View {
        Button { apply(action) } label: { ShortcutLabel(title: label, symbol: icon) }
    }

    private func apply(_ action: Format, url: String? = nil) {
        let range = selection?.range(in: draft.document) ?? NSRange(location: draft.text.utf16.count, length: 0)
        draft.document = draft.document.formatted(start: UInt64(range.location), end: UInt64(NSMaxRange(range)),
                                                  action: action, url: url)
        selection = action == .bullet || action == .ordered ? nil : ComposerSelection(document: draft.document, range: range)
        formatFocused = true
    }
}

// UITextView exposes the current selection on iOS 17, including a caret inside a formatted run.
private struct ComposerEditor: UIViewRepresentable {
    @Binding var document: Document
    @Binding var selection: ComposerSelection?
    @Binding var focused: Bool
    let placeholder: String

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.backgroundColor = .clear
        view.font = .preferredFont(forTextStyle: .body)
        view.adjustsFontForContentSizeCategory = true
        view.textContainerInset = UIEdgeInsets(top: 11, left: 6, bottom: 11, right: 0)
        view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        view.delegate = context.coordinator
        view.accessibilityLabel = placeholder
        return view
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UITextView, context: Context) -> CGSize? {
        guard let width = proposal.width else { return nil }
        let height = uiView.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        let font = UIFont.preferredFont(forTextStyle: .body)
        let lines: CGFloat = context.environment.dynamicTypeSize.isAccessibilitySize ? 2 : 5
        return CGSize(width: width, height: min(height, font.lineHeight * lines + 22))
    }

    func updateUIView(_ view: UITextView, context: Context) {
        let coordinator = context.coordinator
        coordinator.parent = self
        view.isEditable = context.environment.isEnabled
        if focused != view.isFirstResponder {
            // Resigning during a SwiftUI update re-enters the hosting view's responder graph.
            DispatchQueue.main.async { [weak view, weak coordinator] in
                guard let view, view.window != nil, let coordinator,
                      coordinator.parent.focused != view.isFirstResponder else { return }
                if coordinator.parent.focused { view.becomeFirstResponder() }
                else { view.resignFirstResponder() }
            }
        }
        guard view.markedTextRange == nil else { return }
        let font = UIFont.preferredFont(forTextStyle: .body)
        if coordinator.rendered === document, coordinator.font == font {
            coordinator.updating = true
            selection?.restore(in: view, for: document)
            coordinator.updating = false
            return
        }
        coordinator.rendered = document
        coordinator.font = font
        coordinator.updating = true
        defer { coordinator.updating = false }
        let body = document.text()
        if view.text != body { view.text = body }
        var location = 0
        view.textStorage.beginEditing()
        for span in document.spans() {
            let length = span.text.utf16.count
            view.textStorage.setAttributes(span.composerStyle(font), range: NSRange(location: location, length: length))
            location += length
        }
        view.textStorage.endEditing()
        if let selection, selection.range(in: document) != nil {
            selection.restore(in: view, for: document)
        } else {
            view.selectedRange = NSRange(location: location, length: 0)
        }
        if view.isFirstResponder { view.scrollRangeToVisible(view.selectedRange) }
    }

    final class Coordinator: NSObject, UITextViewDelegate {
        var parent: ComposerEditor
        var rendered: Document?
        var font: UIFont?
        var updating = false

        init(_ parent: ComposerEditor) { self.parent = parent }

        func textViewDidChange(_ view: UITextView) {
            guard !updating else { return }
            let next = parent.document.updated(text: view.text, caret: UInt64(NSMaxRange(view.selectedRange)))
            parent.selection = ComposerSelection(document: next, range: view.selectedRange)
            parent.document = next
        }

        func textViewDidChangeSelection(_ view: UITextView) {
            if !updating, view.isFirstResponder, let rendered, rendered.text() == view.text {
                parent.selection = ComposerSelection(document: rendered, range: view.selectedRange)
            }
        }

        func textViewDidBeginEditing(_ view: UITextView) { if !parent.focused { parent.focused = true } }
        func textViewDidEndEditing(_ view: UITextView) { if parent.focused { parent.focused = false } }
    }
}

private extension TextSpan {
    func composerStyle(_ base: UIFont) -> [NSAttributedString.Key: Any] {
        var font = code || pre ? UIFont.monospacedSystemFont(ofSize: base.pointSize, weight: .regular) : base
        var traits = font.fontDescriptor.symbolicTraits
        if bold { traits.insert(.traitBold) }
        if italic { traits.insert(.traitItalic) }
        if let descriptor = font.fontDescriptor.withSymbolicTraits(traits) {
            font = UIFont(descriptor: descriptor, size: base.pointSize)
        }
        let color: UIColor = link != nil ? .link : (quote ? .secondaryLabel : .label)
        var style: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
        if underline || link != nil { style[.underlineStyle] = NSUnderlineStyle.single.rawValue }
        if strike { style[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
        if spoiler { style[.backgroundColor] = UIColor.systemGray3 }
        return style
    }
}
