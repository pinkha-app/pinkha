import SwiftUI
import PinkhaCore
import PinkhaFFI
import PinkhaRichText
import PinkhaDesignSystem

// ── Auto-focus shared extension ───────────────────────────────────────────────

public extension View {
    /// Triggers focus and optionally positions the cursor at `autoFocusOffset` when
    /// `autoFocusId` matches `blockId`. Works both on `.onAppear` and on subsequent
    /// `onChange` updates (e.g. after reinsertion via undo).
    ///
    /// `isBeingReplaced` is asked before claiming the focus from `onChange`: a
    /// block changing type swaps its row, and the outgoing one can hear the
    /// request first. It would take it and leave, closing the keyboard.
    func autoFocusIfNeeded(blockId: String,
                              autoFocusId: Binding<String?>,
                              autoFocusOffset: Binding<Int?>,
                              cursorAt: Binding<Int?>,
                              focused: Binding<Bool>,
                              isBeingReplaced: @escaping () -> Bool = { false }) -> some View {
        self
            .onAppear {
                guard autoFocusId.wrappedValue == blockId else { return }
                autoFocusId.wrappedValue = nil
                let off = autoFocusOffset.wrappedValue
                autoFocusOffset.wrappedValue = nil
                DispatchQueue.main.async { cursorAt.wrappedValue = off; focused.wrappedValue = true }
            }
            .onChange(of: autoFocusId.wrappedValue) { _, newId in
                guard newId == blockId, !isBeingReplaced() else { return }
                autoFocusId.wrappedValue = nil
                let off = autoFocusOffset.wrappedValue
                autoFocusOffset.wrappedValue = nil
                DispatchQueue.main.async { cursorAt.wrappedValue = off; focused.wrappedValue = true }
            }
    }
}

// ── Block callbacks ──────────────────────────────────────────────────────────
// Groups the closures shared by all block types to avoid repeating them
// in every RowView and in BlockRowView.

/// Callback bundle passed from the leaf view to each block row.
public struct BlockCallbacks {
    public var onSave: () -> Void
    public var onSaveSpans: ([InlineTextFfi]) -> Void
    public var onDelete: () -> Void
    public var onNewBlock: ([InlineTextFfi]) -> Void
    /// Backspace at the start of a non-empty block, with its spans.
    /// Returns whether the block was removed (merged away).
    public var onMerge: (([InlineTextFfi]) -> Bool)? = nil
    public var onNavigatePrevious: (() -> Void)? = nil
    public var onNavigateNext: (() -> Void)? = nil
    public var onStopNavigationRepeat: (() -> Void)? = nil
    public var onFocus: (() -> Void)? = nil
    // Atomic mutations with undo: routed via the VM (toggleBlockDone, etc.)
    // so the inverse is registered on the undo stack.
    public var onToggleDone: (() -> Void)? = nil
    public var onChangeIcon: ((String) -> Void)? = nil
    public var onConvertContent: ((BlockContentFfi) -> Void)? = nil
    /// "Change to" in the block's menu. Rust decides what the block keeps.
    public var onChangeKind: ((BlockKindFfi) -> Void)? = nil
    /// A conversion triggered by typing in the block (markdown shortcut,
    /// auto-embed): unlike `onConvertContent`, the caret must survive it.
    public var onConvertTyped: ((TypedConversion) -> Void)? = nil
    /// The number a numbered item starts its list at; `nil` goes on with the
    /// list before it.
    public var onSetTaskState: ((String) -> Void)? = nil
    public var onSetListStart: ((UInt32?) -> Void)? = nil
    /// A cell of a table being typed in, with the whole table.
    public var onSaveTable: ((TableFfi) -> Void)? = nil
    public var onEndUndoStep: (() -> Void)? = nil
    /// From a mark to its note, and from a note to its first mark.
    public var onOpenFootnote: ((String) -> Void)? = nil
    public var onOpenFootnoteMark: ((String) -> Void)? = nil
    public var onTypeFootnoteMark: ((String) -> Void)? = nil
    /// The source of a formula, in its sheet.
    public var onEditFormula: ((FormulaEdit) -> Void)? = nil
    /// A tag: the leaves behind it, and those to offer after `#`.
    public var onOpenTag: ((String) -> Void)? = nil
    public var onTagLookup: (() -> [String])? = nil
    /// A callout that folds: whether it is, and what a tap on its arrow does.
    public var isFolded = false
    public var onToggleFold: (() -> Void)? = nil
    /// A paste in the block. `true` when it became blocks of its own.
    public var onPasteText: ((String) -> Bool)? = nil
    /// The same, before its text: blocks of Pinkha, a picture, a PDF.
    public var onPasteBlocks: ((UIPasteboard) -> Bool)? = nil
    /// Puts the block, and what is nested in it, on the pasteboard.
    public var onCopy: (() -> Void)? = nil
    /// The block last written in: a table shows its tools there only.
    public var isActive = false
    /// For a row that keeps receiving touches on a locked leaf.
    public var isReadOnly = false
    /// Ends an undo step on the text as typed, before an inline shortcut
    /// (`` `code` ``) changes it.
    public var onSettleTyping: (([InlineTextFfi]) -> Void)? = nil
    /// True for the row replacing the one being typed in.
    public var takesKeyboardOnEntry = false
    /// An entry picked in the `/` menu. `nil` disables the menu.
    public var onSlashCommand: ((SlashPick) -> Void)? = nil
    // Undo/redo exposed in the keyboard pill. Live closures — the Coordinator
    // calls them in textViewDidChange/textViewDidChangeSelection + updateUIView,
    // covering typing, undo, redo and selection changes.
    public var onUndo: (() -> Void)? = nil
    public var onRedo: (() -> Void)? = nil
    public var canUndoProvider: (() -> Bool)? = nil
    public var canRedoProvider: (() -> Bool)? = nil
    /// Wired to FFI `indent_block` / `outdent_block` via the VM. `nil` keeps
    /// the toolbar button visible but inert — the FFI call will still throw
    /// `InvalidOperation` if the block can't move (first in level / at root).
    public var onIndent: (() -> Void)? = nil
    public var onOutdent: (() -> Void)? = nil
    /// Block-level colour pipeline: provider reads the current value so the
    /// toolbar's ¶ button can highlight the active colour, and the closure
    /// applies a new one (nil = clear back to default) via the VM.
    public var onSetBlockColor: ((String?) -> Void)? = nil
    /// Block-level *background* colour (Craft highlight). Same shape
    /// as `onSetBlockColor` — the closure persists via the VM, the
    /// row reads the current value off the block and paints the band.
    public var onSetBlockBackgroundColor: ((String?) -> Void)? = nil
    /// Resolved writing direction for this block (per-block override
    /// or leaf default, fallback to system locale). `"ltr"` or
    /// `"rtl"` ; `nil` leaves it to the OS.
    public var effectiveTextDirection: String? = nil
    /// Setter for the per-block writing direction. `nil` = inherit
    /// from the leaf. Routes through the VM → FFI.
    public var onSetBlockTextDirection: ((String?) -> Void)? = nil
    /// Returns the list of leaves available for `@`-mentions —
    /// shown as an action sheet when the user types `@` at the
    /// start of a word. `nil` disables the feature.
    public var onMentionLookup: (() -> [MentionCandidate])? = nil
    /// Deep-clones the block (FFI side regenerates every UUID) and
    /// inserts the copy right after the original. The VM focuses the
    /// new block once the reload settles.
    public var onDuplicate: (() -> Void)? = nil
    /// Accent color the row should paint its accented affordances with
    /// (todo checkmark, etc.). Resolved at the LeafView level so a
    /// per-doc accent overrides the global setting; the default falls
    /// back to the SwiftUI env tint when no LeafView is in the
    /// chain (preview / other contexts).
    public var accentColor: Color = .accentColor
    /// Resolved Books-style theme foreground colour. `nil` keeps the
    /// system `.label` fallback. Plumbed all the way down to the
    /// `RichTextEditor` so every span without a more specific colour
    /// inherits the right body-text colour for the active theme.
    public var themeForegroundColor: Color? = nil
    /// Forced keyboard appearance for the per-doc theme. UIKit's
    /// keyboard window doesn't pick up the doc-window
    /// `overrideUserInterfaceStyle`, so we set this directly on the
    /// textView.
    public var keyboardAppearance: UIKeyboardAppearance = .default
    /// Called when an inline `pinkha://leaf/{uuid}` link is tapped — the
    /// parent navigates to that leaf. Set by `LeafView` and read by
    /// `RichTextEditor`.
    public var onOpenInternalLeaf: ((String) -> Void)? = nil
    /// A link to a leaf, or to a place in one, was tapped (`leafLink(url:)`).
    public var onOpenLeafLink: ((String) -> Void)? = nil
    /// Copies a link to this heading.
    public var onLinkToHeading: (() -> Void)? = nil
    /// What the place a link names holds, to show it.
    var loadSection: ((String) -> LeafSection)? = nil
    /// Resolves a child-page block to a display title + optional icon. Used
    /// by `ChildLeafRowView` to surface the embedded page's name without
    /// loading the entire child leaf. Returns `nil` for a deleted or
    /// missing child leaf.
    public var resolveChildLeaf: ((String) -> (title: String, icon: String?)?)? = nil
}

// ── Shared text editor for all blocks ────────────────────────────────────────
// Single wiring of RichTextEditor + auto-focus + focus change detection. Each RowView
// only provides the placeholder, font, decorations and block-specific options.

/// Wraps `RichTextEditor` with auto-focus logic and focus change tracking.
public struct BlockTextEditor: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    public let placeholder: String
    public var placeholderTakesTextLayout = false
    public let baseFont: UIFont
    public var extraAttrs: [NSAttributedString.Key: Any]? = nil
    /// False when the text only belongs to the block (an image's caption):
    /// typing in it must never change the block's type.
    public var convertible: Bool = true
    public var isCode: Bool = false
    public let cb: BlockCallbacks
    public var onFocusChange: ((Bool) -> Void)? = nil
    @State private var focused = false
    @State private var cursorAt: Int?
    /// The kind of row this editor was built for.
    @State private var rowKind: BlockRowKind?

    private var takesKeyboard: Bool { cb.takesKeyboardOnEntry && autoFocusId == block.id }

    public var body: some View {
        RichTextEditor(
            spans: $block.spans,
            isFocused: $focused,
            placeholder: placeholder,
            placeholderTakesTextLayout: placeholderTakesTextLayout,
            baseFont: baseFont,
            extraAttrs: extraAttrs,
            focusCursorAt: takesKeyboard ? autoFocusOffset : cursorAt,
            onSave: cb.onSave,
            onSaveSpans: cb.onSaveSpans,
            onNewBlock: cb.onNewBlock,
            onDeleteBloc: cb.onDelete,
            onMergeAvecPrecedent: cb.onMerge,
            onConvert: convertible ? cb.onConvertTyped : nil,
            isCode: isCode,
            isProse: isCode && !block.content.isCode,
            onPasteText: convertible ? cb.onPasteText : nil,
            onPasteBlocks: convertible && !isCode ? cb.onPasteBlocks : nil,
            onOpenFootnote: cb.onOpenFootnote,
            onTypeFootnoteMark: isCode ? nil : cb.onTypeFootnoteMark,
            onEditFormula: isCode ? nil : cb.onEditFormula,
            onOpenTag: cb.onOpenTag,
            onTagLookup: isCode ? nil : cb.onTagLookup,
            onSettleTyping: isCode ? nil : cb.onSettleTyping,
            slashCommands: convertible && cb.onSlashCommand != nil ? NewBlockType.slashCommands : [],
            onSlashCommand: cb.onSlashCommand,
            takesKeyboardOnEntry: takesKeyboard,
            onNavigatePrevious: cb.onNavigatePrevious,
            onNavigateNext: cb.onNavigateNext,
            onStopNavigationRepeat: cb.onStopNavigationRepeat,
            onUndo: cb.onUndo,
            onRedo: cb.onRedo,
            canUndoProvider: cb.canUndoProvider,
            canRedoProvider: cb.canRedoProvider,
            onIndent: cb.onIndent,
            onOutdent: cb.onOutdent,
            blockColor: block.color,
            accentColor: UIColor(cb.accentColor),
            onSetBlockColor: cb.onSetBlockColor,
            blockBackgroundColor: block.backgroundColor,
            onSetBlockBackgroundColor: cb.onSetBlockBackgroundColor,
            textDirection: block.content.isCode ? "ltr" : cb.effectiveTextDirection,
            themeForegroundColor: cb.themeForegroundColor.map(UIColor.init),
            keyboardAppearance: cb.keyboardAppearance,
            onMentionLookup: isCode ? nil : cb.onMentionLookup,
            onOpenLeafLink: cb.onOpenLeafLink)
        .autoFocusIfNeeded(blockId: block.id, autoFocusId: $autoFocusId,
                              autoFocusOffset: $autoFocusOffset, cursorAt: $cursorAt, focused: $focused,
                              isBeingReplaced: { rowKind.map { $0 != BlockRowKind(block.content) } ?? false })
        .onAppear { rowKind = BlockRowKind(block.content) }
        .onChange(of: focused) { _, f in
            if f { cb.onFocus?() }
            onFocusChange?(f)
        }
    }
}

// ── Block content factory ─────────────────────────────────────────────────────

/// Builds a `BlockContentFfi` for the given `NewBlockType`, carrying
/// over the supplied spans (inline text + styles), so a `/` command keeps
/// what is written around it. `.divider` ignores the spans by definition.
func blockContent(for type: NewBlockType,
                  preserving spans: [InlineTextFfi]) -> BlockContentFfi {
    switch type {
    case .text:     return .text(spans)
    case .title1:   return .heading(level: 1, text: spans)
    case .title2:   return .heading(level: 2, text: spans)
    case .title3:   return .heading(level: 3, text: spans)
    case .title4:   return .heading(level: 4, text: spans)
    case .title5:   return .heading(level: 5, text: spans)
    case .title6:   return .heading(level: 6, text: spans)
    case .quote:    return .quote(icon: "", text: spans)
    case .callout:  return .quote(icon: "💡", text: spans)
    case .titledCallout: return .callout(kind: "note", title: spans, fold: .fixed)
    case .todo:     return .todo(done: false, text: spans)
    case .bulleted: return .bulletedListItem(spans)
    case .numbered: return .numberedListItem(spans)
    case .code:     return .code(language: "", text: spans.sourceText)
    case .formula:  return .math(tex: formulaFromTyped(source: spans.sourceText))
    case .diagram:
        let source = spans.sourceText
        return .code(language: "mermaid", text: source.isEmpty ? firstDiagram : source)
    case .comment:  return .comment(text: spans.sourceText)
    case .table:
        var table = TableFfi.blank()
        table[0, 0] = spans
        return .table(table)
    // Same as an image: `addFootnote` puts it at the end of the leaf.
    case .footnote: return .text(spans)
    case .divider:  return .divider
    // `applySlashCommand` never comes here with these two: an image needs a
    // file. Keep the text if it is ever reached.
    case .leaf, .image, .pdf, .video: return .text(spans)
    // Same: a verse needs a passage, chosen in its own sheet.
    case .verse:    return .text(spans)
    }
}

/// What a new diagram starts from: something to see, and to change.
let firstDiagram = """
    flowchart TD
        A[Idea] --> B{Good?}
        B -->|Yes| C[Do it]
        B -->|No| A
    """

/// The URL a block is made of, which an `.embed` card can stand for: a link
/// that covers all of its text, or a bare URL. `nil` when the card would
/// replace anything else — a sentence around the link, a captioned picture.
func extractEmbedURL(from block: EditableBlock) -> String? {
    // An address in code is an example, not a page to show.
    guard block.content.canChangeKind, !block.content.isCode, !block.content.isComment,
          !block.spans.contains(where: \.isQuotedAddress) else { return nil }
    let words = block.spans.filter { !$0.content.allSatisfy(\.isWhitespace) }
    let links = Set(words.map(\.linkURL))
    if links.count == 1, let link = links.first, let url = link {
        // A place can be shown where it is named; a leaf has its own card.
        if let leaf = leafLink(url: url) { return leaf.place == nil ? nil : url }
        return url.hasPrefix("pinkha://") ? nil : url
    }
    let plain = block.spans.map(\.content).joined()
        .trimmingCharacters(in: .whitespacesAndNewlines)
    guard !plain.isEmpty,
          let detector = try? NSDataDetector(
              types: NSTextCheckingResult.CheckingType.link.rawValue),
          let match = detector.firstMatch(
              in: plain,
              range: NSRange(plain.startIndex..<plain.endIndex, in: plain)),
          match.range.location == 0,
          match.range.length == (plain as NSString).length,
          let url = match.url
    else { return nil }
    return url.absoluteString
}

private extension InlineTextFfi {
    var linkURL: String? {
        for case .link(let url) in styles where !url.isEmpty { return url }
        return nil
    }
}

// ── Block row dispatcher ──────────────────────────────────────────────────────

/// Which editable row `BlockRowView` builds. A block going from one to another
/// gets a new view; within one (heading 1 to 2) it keeps the same.
enum BlockRowKind: Equatable {
    case text, heading, quote, callout, calloutBox, todo, bulleted, numbered, code, formula, comment, table, footnote, other

    init(_ content: BlockContentFfi) {
        switch content {
        case .text:               self = .text
        case .heading:            self = .heading
        case .quote(let icon, _): self = icon.isEmpty ? .quote : .callout
        case .callout:            self = .calloutBox
        case .todo:               self = .todo
        case .bulletedListItem:   self = .bulleted
        case .numberedListItem:   self = .numbered
        case .code:               self = .code
        case .math:               self = .formula
        case .comment:            self = .comment
        case .table:              self = .table
        case .footnote:           self = .footnote
        default:                  self = .other
        }
    }
}

/// Routes each block to its dedicated row view based on the content type.
public struct BlockRowView: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    var ordinal: Int? = nil
    public let cb: BlockCallbacks
    /// Glosses the reader opened in a verse block. Held here because the
    /// block's menu closes them all.
    @State private var openGlosses: Set<GlossKey> = []
    var offersMenu = true
    @State private var isAskingListStart = false
    @State private var typedListStart = ""

    public var body: some View {
        Group {
            switch block.content {
            case .text:
                TextRowView(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset, cb: cb)
            case .heading(let level, _):
                HeadingRowView(block: $block, level: level, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset, cb: cb)
            case .quote(let icon, _):
                if icon.isEmpty {
                    QuoteRowView(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset, cb: cb)
                } else {
                    CalloutRowView(block: $block, icon: icon, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset, cb: cb)
                }
            case .callout(let kind, _, let fold):
                CalloutBoxRowView(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                                  kind: kind, fold: fold, cb: cb)
            case .todo:
                TodoRowView(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset, cb: cb)
            case .divider:
                // `Divider()` orients itself based on its parent stack
                // — the surrounding HStack would render it as a vertical
                // line. Use an explicit horizontal hairline matching the
                // iOS native separator colour + standard 1 pt thickness.
                Rectangle()
                    .fill(Color.pinkhaSeparator)
                    .frame(height: 1)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 12)
            case .bulletedListItem:
                BulletedListItemRowView(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset, cb: cb)
            case .numberedListItem:
                NumberedListItemRowView(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                                        ordinal: ordinal ?? 1, cb: cb)
            case .code(let language, _):
                CodeRowView(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                            language: language, cb: cb)
            case .math(let tex):
                FormulaRowView(blockId: block.id, tex: tex, blockColor: block.color, autoFocusId: $autoFocusId, cb: cb)
            case .comment:
                CommentRowView(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset, cb: cb)
            case .table(let table):
                TableRowView(blockId: block.id, table: table, blockColor: block.color,
                             autoFocusId: $autoFocusId, cb: cb)
            case .footnote(let label, _):
                FootnoteRowView(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                                label: label, cb: cb)
            case .leaf(let id):
                ChildLeafRowView(childLeafId: id, cb: cb)
            case .embed(let url):
                EmbedRowView(url: url, cb: cb)
            case .image(let file, _, let width):
                ImageRowView(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                             file: file, width: width, cb: cb)
            case .pdf(let pdf):
                PDFRowView(pdf: pdf)
            case .video(let file, let width):
                VideoRowView(file: file, width: width)
            case .verse(let reference, let passage):
                VerseRowView(reference: reference, passage: passage, openGlosses: $openGlosses)
            case .raw(let markdown):
                RawBlockRowView(markdown: markdown, cb: cb)
            case .unknown(let json):
                UnknownBlockRowView(variantName: json.variantName)
            case .book, .breadcrumb:
                EmptyView()
            }
        }
        // Block-level background highlight band — Craft / Notion
        // style. Opacity 0.15 keeps it readable in both schemes and
        // avoids fighting with the per-span / per-block foreground.
        // Negative horizontal padding extends the band slightly past
        // the row content so the highlight reads as "the whole line"
        // rather than "just the text".
        .background(
            RoundedRectangle(cornerRadius: 6, style: .continuous)
                .fill(block.backgroundColor.map {
                    Color(uiColor: uiColorFromName($0)).opacity(0.15)
                } ?? .clear)
                .padding(.horizontal, -8)
        )
        .contextMenu { if offersMenu { menu } }
        .alert("Start the list at", isPresented: $isAskingListStart) {
            TextField("Number", text: $typedListStart).keyboardType(.numberPad)
            Button("Cancel", role: .cancel) {}
            Button("Apply") {
                if let start = UInt32(typedListStart), start <= 999_999_999 { cb.onSetListStart?(start) }
            }
        }
    }

    @ViewBuilder
    private var menu: some View {
        kindMenu
        // "Convert to embed" — appears when the block is one URL and
        // nothing else (`extractEmbedURL`). Swaps the text block for an
        // `.embed` block that renders as a rich preview card.
        if let urlForEmbed = extractEmbedURL(from: block) {
            Button {
                cb.onConvertContent?(.embed(url: urlForEmbed))
            } label: {
                Label {
                    Text("Convert to embed")
                } icon: {
                    Image(uiImage: Self.neutralIcon("rectangle.on.rectangle"))
                }
            }
        }
        if let onDuplicate = cb.onDuplicate {
            Button {
                Haptic.tap()
                onDuplicate()
            } label: {
                Label {
                    Text("Duplicate")
                } icon: {
                    Image(uiImage: Self.neutralIcon("plus.square.on.square"))
                }
            }
        }
        if let onCopy = cb.onCopy {
            Button(action: onCopy) {
                Label {
                    Text("Copy")
                } icon: {
                    Image(uiImage: Self.neutralIcon("doc.on.doc"))
                }
            }
        }
        // "Change to" — the same Rust action as the selection bar's. Offered
        // only where it does something: a picture, a passage, a link or a
        // source has no text another type could hold.
        if block.content.canChangeKind, let onChangeKind = cb.onChangeKind {
            Menu {
                ForEach(NewBlockType.convertible) { type in
                    Button {
                        if let kind = type.blockKind { onChangeKind(kind) }
                    } label: {
                        Label {
                            Text(type.displayName)
                        } icon: {
                            Image(uiImage: Self.neutralIcon(type.icone))
                        }
                    }
                }
            } label: {
                Label {
                    Text("Change to")
                } icon: {
                    Image(uiImage: Self.neutralIcon("arrow.triangle.2.circlepath"))
                }
            }
        }
        // "Color" — paints the whole block in one of the palette
        // colors. Inline color styles on individual spans always
        // win, so this only repaints text that has no per-span
        // color of its own (matches the Rust render contract).
        // Rendered as a `Picker(.inline)` rather than plain
        // Buttons — that's the only Menu construct iOS 26
        // actually colours the icons inside (verified pattern
        // from `LibraryView` sort menu).
        if let onSetColor = cb.onSetBlockColor {
            Menu {
                // Plain Buttons + UIImage circles : iOS 26 strips
                // `foregroundStyle` from icon Images inside both
                // Menus and inline Pickers (only the *selected*
                // row of an inline Picker keeps the tint). A
                // pre-rendered UIImage with the color burned into
                // the pixels survives the strip — the renderer
                // treats it as opaque content, not a tintable
                // template.
                Button {
                    onSetColor(nil)
                } label: {
                    Label {
                        Text("Default")
                    } icon: {
                        Image(uiImage: Self.neutralIcon("circle.dashed"))
                    }
                }
                ForEach(BlockColorOption.palette) { option in
                    Button {
                        onSetColor(option.name)
                    } label: {
                        Label {
                            Text(option.displayName)
                        } icon: {
                            Image(uiImage: option.swatchImage)
                        }
                    }
                }
            } label: {
                Label {
                    Text("Color")
                } icon: {
                    Image(uiImage: Self.neutralIcon("paintpalette"))
                }
            }
        }
        // "Text direction" — per-block override of the leaf's
        // default writing direction. `Default` clears so the block
        // inherits; LTR / RTL force a specific direction.
        if let onSetDir = cb.onSetBlockTextDirection {
            Menu {
                Button {
                    onSetDir(nil)
                } label: {
                    Label {
                        Text("Default")
                    } icon: {
                        Image(uiImage: Self.neutralIcon("circle.dashed"))
                    }
                }
                Button {
                    onSetDir("ltr")
                } label: {
                    Label {
                        Text("Left to right")
                    } icon: {
                        Image(uiImage: Self.neutralIcon("text.alignleft"))
                    }
                }
                Button {
                    onSetDir("rtl")
                } label: {
                    Label {
                        Text("Right to left")
                    } icon: {
                        Image(uiImage: Self.neutralIcon("text.alignright"))
                    }
                }
            } label: {
                Label {
                    Text("Text direction")
                } icon: {
                    Image(uiImage: Self.neutralIcon("text.justify"))
                }
            }
        }
        // "Background" — soft tinted band painted behind the
        // whole block (Craft / Notion highlight). Mirror of the
        // Color picker right above, persisted via a separate FFI.
        if let onSetBg = cb.onSetBlockBackgroundColor {
            Menu {
                Button {
                    onSetBg(nil)
                } label: {
                    Label {
                        Text("Default")
                    } icon: {
                        Image(uiImage: Self.neutralIcon("circle.dashed"))
                    }
                }
                ForEach(BlockColorOption.palette) { option in
                    Button {
                        onSetBg(option.name)
                    } label: {
                        Label {
                            Text(option.displayName)
                        } icon: {
                            Image(uiImage: option.swatchImage)
                        }
                    }
                }
            } label: {
                Label {
                    Text("Background")
                } icon: {
                    Image(uiImage: Self.neutralIcon("highlighter"))
                }
            }
        }
        Divider()
        // Destructive role colours the text red on its own.
        // The icon, however, gets re-tinted to the menu's default
        // even with `role: .destructive` in iOS 26 — same root
        // cause as the colour swatches above. A pre-tinted UIImage
        // with `.alwaysOriginal` rendering survives the strip.
        Button(role: .destructive, action: cb.onDelete) {
            Label {
                Text("Delete block")
            } icon: {
                Image(uiImage: Self.trashIcon)
            }
        }
    }

    private func sizeSection(_ width: ImageWidthFfi, choose: @escaping (ImageWidthFfi) -> Void) -> some View {
        Section("Image size") {
            ForEach(ImageWidthFfi.steps, id: \.self) { step in
                Button {
                    choose(step)
                } label: {
                    Label {
                        Text(step.label)
                    } icon: {
                        Image(uiImage: Self.neutralIcon(step == width ? "checkmark" : step.systemImage))
                    }
                }
            }
        }
    }

    /// The entries only an image or a verse has, above the common ones.
    @ViewBuilder
    private var kindMenu: some View {
        if case .video(let file, let width) = block.content, let onConvert = cb.onConvertContent {
            sizeSection(width) { onConvert(.video(file: file, width: $0)) }
        }
        if case .image(let file, _, let width) = block.content, let onConvert = cb.onConvertContent {
            sizeSection(width) { onConvert(.image(file: file, caption: block.spans, width: $0)) }
            if block.spans.isEmpty {
                Button {
                    autoFocusId = block.id
                } label: {
                    Label {
                        Text("Add a caption")
                    } icon: {
                        Image(uiImage: Self.neutralIcon("text.below.photo"))
                    }
                }
            }
            Divider()
        }
        if case .heading = block.content, let onLink = cb.onLinkToHeading {
            Button {
                Haptic.tap()
                onLink()
            } label: {
                Label {
                    Text("Copy link to heading")
                } icon: {
                    Image(uiImage: Self.neutralIcon("link"))
                }
            }
        }
        if block.content.isTodo, let onSet = cb.onSetTaskState {
            Section("Task") {
                ForEach(TaskState.allCases, id: \.self) { state in
                    Button { onSet(state.rawValue) } label: {
                        Label {
                            Text(state.label)
                        } icon: {
                            Image(uiImage: Self.neutralIcon(state.rawValue == block.taskState ? "checkmark" : state.symbol))
                        }
                    }
                }
            }
        }
        if case .numberedListItem = block.content, cb.onSetListStart != nil {
            Button {
                typedListStart = "\(ordinal ?? 1)"
                isAskingListStart = true
            } label: {
                Label {
                    Text("Start the list at…")
                } icon: {
                    Image(uiImage: Self.neutralIcon("textformat.123"))
                }
            }
            if block.listStart != nil {
                Button {
                    cb.onSetListStart?(nil)
                } label: {
                    Label {
                        Text("Number automatically")
                    } icon: {
                        Image(uiImage: Self.neutralIcon("list.number"))
                    }
                }
            }
            Divider()
        }
        if case .table = block.content {
            Button {
                UIPasteboard.general.string = try? block.content.markdown()
                Haptic.success()
            } label: {
                Label {
                    Text("Copy table")
                } icon: {
                    Image(uiImage: Self.neutralIcon("doc.on.doc"))
                }
            }
            Divider()
        }
        if !openGlosses.isEmpty {
            Button {
                withAnimation(VerseRowView.glossAnimation) { openGlosses.removeAll() }
            } label: {
                Label {
                    Text("Collapse all comments")
                } icon: {
                    Image(uiImage: Self.neutralIcon("rectangle.compress.vertical"))
                }
            }
            Divider()
        }
    }

    /// Red trash glyph baked into a UIImage so the menu renderer treats
    /// it as opaque content (rather than a template it re-tints). Built
    /// once and reused — `UIImage(systemName:)` returns a configurable
    /// template, the `.applyingSymbolConfiguration` + `.withTintColor`
    /// + `.alwaysOriginal` chain renders it into a concrete red bitmap.
    private static let trashIcon: UIImage = {
        let config = UIImage.SymbolConfiguration(pointSize: 17, weight: .regular)
        let base = UIImage(systemName: "trash", withConfiguration: config)
            ?? UIImage()
        return base.withTintColor(.systemRed, renderingMode: .alwaysOriginal)
    }()

    /// SF Symbol rendered as a neutral `.label`-colored UIImage so the
    /// menu can't re-tint it to the env accent (per-doc accent
    /// otherwise paints every Duplicate / Change-to / Color trigger
    /// in the doc's color, which fights the "menu chrome stays
    /// neutral" rule we follow elsewhere). Same `.alwaysOriginal`
    /// trick as `trashIcon` and the color swatches. Cached so the
    /// menu doesn't reallocate UIImages on every open.
    private static var neutralIconCache: [String: UIImage] = [:]
    static func neutralIcon(_ name: String) -> UIImage {
        if let cached = neutralIconCache[name] { return cached }
        let config = UIImage.SymbolConfiguration(pointSize: 17, weight: .regular)
        let base = UIImage(systemName: name, withConfiguration: config) ?? UIImage()
        let tinted = base.withTintColor(.label, renderingMode: .alwaysOriginal)
        neutralIconCache[name] = tinted
        return tinted
    }
}

// ── Palette options for the block-color context menu ──────────────────────────
//
// The Rust side stores a color *name* (e.g. `"red"`); the rendering side
// already maps names to `UIColor` via `uiColorFromName(_:)`. This struct
// surfaces the same palette to SwiftUI as a stable, identifiable list
// the menu can iterate over.

/// `@unchecked` is required by `displayName` : `LocalizedStringKey` is not
/// `Sendable` even on iOS 26. The struct is fully immutable (all lets,
/// value-type members) so the conformance is safe in practice.
public struct BlockColorOption: Identifiable, @unchecked Sendable {
    public let id: String
    public let name: String
    public let displayName: LocalizedStringKey
    public let uiColor: UIColor

    /// Pre-rendered filled circle with the color baked into pixels.
    /// Cached at first access — the menu re-renders on every open and
    /// reallocating 10 UIImages each time would show up in the
    /// AttributeGraph trace.
    public var swatchImage: UIImage {
        BlockColorOption.swatchCache[id] ?? Self.buildSwatch(for: self)
    }

    nonisolated(unsafe) private static var swatchCache: [String: UIImage] = [:]

    private static func buildSwatch(for option: BlockColorOption) -> UIImage {
        let size: CGFloat = 18
        let img = UIGraphicsImageRenderer(size: CGSize(width: size, height: size))
            .image { _ in
                option.uiColor.setFill()
                UIBezierPath(ovalIn: CGRect(x: 0, y: 0, width: size, height: size)).fill()
            }
            // `.alwaysOriginal` flags the image as opaque content the
            // menu rendering pipeline must not re-tint to its accent.
            .withRenderingMode(.alwaysOriginal)
        swatchCache[option.id] = img
        return img
    }

    /// Palette derived from the DS `PinkhaAccentPalette` — single source
    /// of truth so adding an accent in the DS surfaces in the block-color
    /// picker automatically. The `displayName: LocalizedStringKey` wrap
    /// keeps SwiftUI's localisation lookup intact.
    static let palette: [BlockColorOption] = PinkhaAccentPalette.all.map { accent in
        BlockColorOption(
            id: accent.name,
            name: accent.name,
            displayName: LocalizedStringKey(accent.displayNameKey),
            uiColor: accent.uiColor
        )
    }
}

// ── Text ──────────────────────────────────────────────────────────────────────

private struct TextRowView: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    public let cb: BlockCallbacks
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography

    public var body: some View {
        let size = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
        BlockTextEditor(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                       placeholder: String(localized: "Write here…"),
                       baseFont: typography.resolvedFont(theme: theme, size: size),
                       extraAttrs: typography.attributedAttributes(baseFontSize: size).nilIfEmpty,
                       cb: cb)
    }
}

private extension Dictionary where Key == NSAttributedString.Key, Value == Any {
    /// Returns `nil` when empty so callers don't pass an empty
    /// attributes dict to `BlockTextEditor` (which expects `nil`
    /// to mean "no extras" and treats `[:]` as a marker to override).
    var nilIfEmpty: [NSAttributedString.Key: Any]? { isEmpty ? nil : self }
}

// ── Heading ───────────────────────────────────────────────────────────────────

/// How a heading of each level looks. The levels are told apart by their size
/// first, then by weight and by the space above; never by a paler colour.
enum HeadingFace {
    /// The leaf's own title, above every heading.
    static let title = 0

    /// The title at the reader's own scale of 1. It does not follow the system
    /// text size, which would make a title fill the screen.
    private static let titleSize: CGFloat = 32

    /// The least each level grows over the next, for a body so large that it
    /// would otherwise catch up with the title.
    private static let smallestStep: CGFloat = 1.06

    /// `body` is the size of the text around before `scale`, the reader's own.
    /// The last level has the body's size, and the others climb to the title
    /// in equal steps.
    static func size(level: Int, body: CGFloat, scale: CGFloat) -> CGFloat {
        let step = max(pow(titleSize / body, 1.0 / 6), smallestStep)
        return body * scale * pow(step, CGFloat(6 - min(max(level, title), 6)))
    }

    static func weight(level: Int) -> UIFont.Weight { level < 4 ? .bold : .semibold }

    static func spaceAbove(level: Int) -> CGFloat {
        switch level {
        case ...1: return 24
        case 2:    return 20
        case 3:    return 16
        default:   return 12
        }
    }
}

private struct HeadingRowView: View {
    @Binding var block: EditableBlock
    public let level: Int
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    public let cb: BlockCallbacks
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography

    private var uiFont: UIFont {
        let body = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize
        let effectiveSize = HeadingFace.size(level: level, body: body, scale: fontScale)
        let baseWeight = HeadingFace.weight(level: level)
        // Headings stay bold/semibold regardless of the body's bold
        // toggle ; the toggle only nudges them when the user wants
        // EVERYTHING heavy, so we OR-in `.bold`. We then route through
        // `typography.resolvedFont` so the user's custom font family
        // (Personnaliser → Police picker) wins over the theme's font.
        let heavier = typography.bold && baseWeight.rawValue < UIFont.Weight.bold.rawValue
            ? UIFont.Weight.bold : baseWeight
        var typo = typography
        typo.bold = (heavier == .bold)
        let resolved = typo.resolvedFont(theme: theme, size: effectiveSize)
        // resolvedFont uses .bold or .regular ; a semibold-only heading
        // takes its family's face nearest semibold.
        return heavier == .bold ? resolved : resolved.withWeight(heavier)
    }

    public var body: some View {
        BlockTextEditor(block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                       placeholder: "Heading…", baseFont: uiFont,
                       extraAttrs: typography.attributedAttributes(baseFontSize: uiFont.pointSize).nilIfEmpty,
                       cb: cb)
            .padding(.top, HeadingFace.spaceAbove(level: level))
            .padding(.bottom, 4)
    }
}

// QuoteRowView, CalloutRowView and TodoRowView are in BlockRowsExtra.swift.

// ── Bulleted list item ─────────────────────────────────────────────────────────

private struct BulletedListItemRowView: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    public let cb: BlockCallbacks
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography

    public var body: some View {
        let baseSize = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
        HStack(alignment: .top, spacing: 10) {
            Text("•")
                .font(theme.font(size: baseSize))
                .foregroundStyle(.secondary)
                .padding(.top, 8)
            BlockTextEditor(
                block: $block,
                autoFocusId: $autoFocusId,
                autoFocusOffset: $autoFocusOffset,
                placeholder: "List item…",
                baseFont: typography.resolvedFont(theme: theme, size: baseSize),
                extraAttrs: typography.attributedAttributes(baseFontSize: baseSize).nilIfEmpty,
                cb: cb)
        }
        .padding(.vertical, 2)
    }
}

// ── Numbered list item ─────────────────────────────────────────────────────────

private struct NumberedListItemRowView: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    let ordinal: Int
    public let cb: BlockCallbacks
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography

    public var body: some View {
        let baseSize = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
        HStack(alignment: .top, spacing: 10) {
            Text(verbatim: "\(ordinal).")
                .font(theme.font(size: baseSize).monospacedDigit())
                .foregroundStyle(.secondary)
                .fixedSize()
                .padding(.top, 8)
            BlockTextEditor(
                block: $block,
                autoFocusId: $autoFocusId,
                autoFocusOffset: $autoFocusOffset,
                placeholder: "List item…",
                baseFont: typography.resolvedFont(theme: theme, size: baseSize),
                extraAttrs: typography.attributedAttributes(baseFontSize: baseSize).nilIfEmpty,
                cb: cb)
        }
        .padding(.vertical, 2)
    }
}

// ── Child page row ────────────────────────────────────────────────────────────

/// Inline reference to a child pinkha leaf — mirrors Notion's child_page
/// block. Tapping the row pushes the child leaf onto the surrounding
/// `NavigationStack` via the parent's `onOpenInternalLeaf` callback.
public struct ChildLeafRowView: View {
    public let childLeafId: String
    public let cb: BlockCallbacks

    @State private var resolved: (title: String, icon: String?)? = nil

    public var body: some View {
        HStack(spacing: 12) {
            // Icon slot sized like the home-view row to anchor the eye —
            // emoji when the child has one, generic doc glyph otherwise.
            ZStack {
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(.secondary.opacity(0.10))
                    .frame(width: 30, height: 30)
                if let icon = resolved?.icon, !icon.isEmpty {
                    IconView(icon: icon, textStyle: .title3)
                } else {
                    Image(systemName: "doc.text")
                        .font(.pinkha(.callout).weight(.medium))
                        .foregroundStyle(.secondary)
                }
            }
            Group {
                if let r = resolved, !r.title.isEmpty { Text(r.title) }
                else { Text("Untitled") }
            }
                .font(.pinkha(.body).weight(.medium))
                .foregroundStyle(.primary)
                .lineLimit(1)
            Spacer(minLength: 8)
            Image(systemName: "chevron.right")
                .font(.pinkha(.footnote).weight(.semibold))
                .foregroundStyle(.tertiary)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        // Card surface — same quaternary-fill recipe as the inset-grouped
        // rows in the home view. Replaces the previous underlined-link
        // look with a self-contained block the eye reads as a target.
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(.quaternary.opacity(0.5))
        )
        .padding(.vertical, 2)
        .contentShape(Rectangle())
        // High-priority gesture wins over any inherited .disabled or
        // gesture recogniser higher up the view tree (the locked doc's
        // .disabled wrapper, the row's selection tap, etc.) — page-
        // reference blocks are pure navigation targets and should fire
        // their tap regardless of editing state.
        .highPriorityGesture(TapGesture().onEnded { cb.onOpenInternalLeaf?(childLeafId) })
        .onAppear { resolved = cb.resolveChildLeaf?(childLeafId) }
    }
}
