import SwiftUI
import UIKit
import PinkhaFFI
import PinkhaCore

// ── RichTextEditor ────────────────────────────────────────────────────────────

/// `UIViewRepresentable` wrapping `ExpandingTextView` with full rich text editing:
/// bold/italic/underline/strikethrough/color/link via a glass pill toolbar,
/// markdown shortcuts, Shift+Enter line breaks, and undo/redo integration.
/// One row in the `@`-mention picker — a leaf the user can
/// reference by name. The picker shows `title` and on tap inserts
/// a `pinkha://leaf/{id}` link with `title` as the visible text.
public struct MentionCandidate {
    public let id: String
    public let title: String
    public init(id: String, title: String) {
        self.id = id
        self.title = title
    }
}

/// A block changing type because of what was just typed in it.
public struct TypedConversion {
    /// The block as typed (`- `, `# title`, a URL), given back by undo.
    public let typed: [InlineTextFfi]
    public let content: BlockContentFfi
    /// Where the caret goes in the converted text (UTF-16).
    public let caret: Int

    public init(typed: [InlineTextFfi], content: BlockContentFfi, caret: Int) {
        self.typed = typed
        self.content = content
        self.caret = caret
    }
}

public struct RichTextEditor: UIViewRepresentable {
    public typealias Coordinator = RichTextEditorCoordinator

    @Binding var spans: [InlineTextFfi]
    @Binding var isFocused: Bool
    @Environment(\.isEnabled) var isEnabled
    /// Optional so a read-only host (the customize sheet's preview, a test)
    /// need not provide it: it only tints a cursor such a host never shows.
    @Environment(AppSettings.self) var settings: AppSettings?
    @Environment(\.readerTypography) private var typography
    @Environment(\.readerFontScale) private var readerFontScale
    var placeholder: String = ""
    /// Lays the placeholder out like written text (`extraAttrs`), for a block
    /// that must not change height with its first character.
    var placeholderTakesTextLayout = false
    var baseFont: UIFont = .preferredFont(forTextStyle: .body)
    var extraAttrs: [NSAttributedString.Key: Any]? = nil
    var focusCursorAt: Int? = nil
    var onSave: (() -> Void)?
    var onSaveSpans: (([InlineTextFfi]) -> Void)? = nil
    var onNewBlock: (([InlineTextFfi]) -> Void)?
    var onDeleteBloc: (() -> Void)?
    var onMergeAvecPrecedent: (([InlineTextFfi]) -> Bool)?
    /// `nil` where the text is not a block of its own (title, caption):
    /// markdown shortcuts then stay literal.
    var onConvert: ((TypedConversion) -> Void)?
    /// The text is a code block's: monospaced by its base font, with no
    /// style, no shortcut, and Return as an ordinary character.
    var isCode = false
    /// With `isCode`: the text has no styles, and is words the keyboard helps
    /// to write all the same.
    var isProse = false
    /// The text is one cell of a table: Return hands over to this instead of
    /// splitting the block.
    var onReturn: (() -> Void)? = nil
    /// Set in a cell, by its column. `nil` follows `textDirection`.
    var alignment: NSTextAlignment? = nil
    /// Offered what is pasted, before the text view takes it. `true` when it
    /// became blocks of its own.
    var onPasteText: ((String) -> Bool)? = nil
    /// Offered the pasteboard before its text: blocks, a picture, a PDF.
    var onPasteBlocks: ((UIPasteboard) -> Bool)? = nil
    /// A tap on the mark of a footnote, by its label.
    var onOpenFootnote: ((String) -> Void)? = nil
    /// A mark was just typed. `nil` where a note cannot be marked (a title).
    var onTypeFootnoteMark: ((String) -> Void)? = nil
    /// A formula to edit in a sheet: tapped, or asked for in the style menu.
    var onEditFormula: ((FormulaEdit) -> Void)? = nil
    /// A tap on a tag, by its name; and the tags to offer once `#` is typed.
    var onOpenTag: ((String) -> Void)? = nil
    var onTagLookup: (() -> [String])? = nil
    /// Ends an undo step on the text as typed, before a shortcut changes it.
    /// `nil` where the text cannot hold inline styles (a title): inline
    /// shortcuts then stay literal.
    var onSettleTyping: (([InlineTextFfi]) -> Void)? = nil
    /// Entries of the menu `/` opens. Empty: `/` is an ordinary character.
    var slashCommands: [SlashCommand] = []
    var onSlashCommand: ((SlashPick) -> Void)? = nil
    /// Takes the keyboard the moment the view is on screen, instead of two
    /// run-loop turns later through `isFocused`. For a row replacing the one
    /// being typed in: in between, nobody holds the keyboard and letters are
    /// lost.
    var takesKeyboardOnEntry = false
    var onNavigatePrevious: (() -> Void)? = nil
    var onNavigateNext: (() -> Void)? = nil
    var onStopNavigationRepeat: (() -> Void)? = nil
    // Undo/redo wired to the VM's UndoManager, exposed in the keyboard pill.
    // `*Provider` = live closures that read the current VM state (not a snapshot
    // captured at body time). Called by the Coordinator in updateUIView,
    // textViewDidChange and textViewDidChangeSelection — covers typing, undo/redo
    // and selection changes.
    var onUndo: (() -> Void)? = nil
    var onRedo: (() -> Void)? = nil
    var canUndoProvider: (() -> Bool)? = nil
    var canRedoProvider: (() -> Bool)? = nil
    /// Indent / outdent the *current block* (whichever owns this editor view).
    /// The LeafView owns the block identity, so it wires the closure to
    /// call the right FFI on the right block. `nil` = button disabled.
    var onIndent: (() -> Void)? = nil
    var onOutdent: (() -> Void)? = nil
    /// Block-level text color name (matches the Rust `Block.color` field).
    /// `spansToAttributed` uses it as the default foreground when a span has
    /// no inline `.color(...)` override — implements the "inline wins over
    /// block" priority rule from the domain.
    var blockColor: String? = nil
    /// Accent color used by the keyboard pill's "active" icon tint
    /// (paste when clipboard has strings, etc.). Caller resolves it
    /// — typically a per-doc override via `LeafView.effectiveAccentColor`,
    /// falling back to the app-wide accent. `nil` keeps the legacy
    /// `UIColor(named: "Accent") ?? .tintColor` path.
    var accentColor: UIColor? = nil
    /// Called when the user picks a colour from the ¶ menu (or "None" to
    /// clear). Goes through the VM which calls the FFI `set_block_color`.
    var onSetBlockColor: ((String?) -> Void)? = nil
    /// Block-level *background* color name (Craft / Notion highlight).
    /// Mirrors `blockColor` — passed down so the keyboard pill's
    /// background-color button can highlight the active swatch.
    var blockBackgroundColor: String? = nil
    /// Background-color setter — same shape as `onSetBlockColor`,
    /// routes through the VM to FFI `set_block_background_color`.
    var onSetBlockBackgroundColor: ((String?) -> Void)? = nil
    /// Resolved writing direction for this block (`"ltr"` / `"rtl"`),
    /// already combined from per-block override + leaf default
    /// at the call site. `nil` leaves UIKit's default `.natural`
    /// alignment, which honours the system locale.
    var textDirection: String? = nil
    /// Books-style theme foreground colour passed down so the spans
    /// inherit the right default (papier = black, calme/attention =
    /// dark brown, tranquille = off-white, …). `nil` keeps the
    /// system `.label` fallback.
    var themeForegroundColor: UIColor? = nil
    /// Forced keyboard appearance — `.dark` for dark themes,
    /// `.light` for light themes, `.default` to follow the window's
    /// trait collection. Setting this explicitly is what fixes the
    /// disconnect between the doc background and the on-screen
    /// keyboard when a per-doc theme overrides the global one (the
    /// keyboard lives in its own window and doesn't pick up the
    /// app-window `overrideUserInterfaceStyle` we just set).
    var keyboardAppearance: UIKeyboardAppearance = .default
    /// Provides the candidate leaves for the `@`-mention picker.
    /// Called when the user types `@` at the start of a word — the
    /// coordinator shows the returned list as a chooser; tapping
    /// an entry replaces the `@…` token with a `pinkha://leaf/{id}`
    /// link styled with the leaf's title. `nil` disables the
    /// feature (e.g. title editor, where mentions don't make sense).
    var onMentionLookup: (() -> [MentionCandidate])? = nil
    /// Called when the user taps a `pinkha://leaf/{uuid}` link in the
    /// editor — the value is the destination leaf UUID. The parent
    /// view (LeafView) navigates to that leaf instead of opening
    /// the URL in Safari. Notion mentions rewritten at import time
    /// (`feat: 2-pass Notion mention rewrite`) are the main producer of
    /// these URLs.
    var onOpenLeafLink: ((String) -> Void)? = nil

    public init(
        spans: Binding<[InlineTextFfi]>,
        isFocused: Binding<Bool>,
        placeholder: String = "",
        placeholderTakesTextLayout: Bool = false,
        baseFont: UIFont = .preferredFont(forTextStyle: .body),
        extraAttrs: [NSAttributedString.Key: Any]? = nil,
        focusCursorAt: Int? = nil,
        onSave: (() -> Void)? = nil,
        onSaveSpans: (([InlineTextFfi]) -> Void)? = nil,
        onNewBlock: (([InlineTextFfi]) -> Void)? = nil,
        onDeleteBloc: (() -> Void)? = nil,
        onMergeAvecPrecedent: (([InlineTextFfi]) -> Bool)? = nil,
        onConvert: ((TypedConversion) -> Void)? = nil,
        isCode: Bool = false,
        isProse: Bool = false,
        onReturn: (() -> Void)? = nil,
        alignment: NSTextAlignment? = nil,
        onPasteText: ((String) -> Bool)? = nil,
        onPasteBlocks: ((UIPasteboard) -> Bool)? = nil,
        onOpenFootnote: ((String) -> Void)? = nil,
        onTypeFootnoteMark: ((String) -> Void)? = nil,
        onEditFormula: ((FormulaEdit) -> Void)? = nil,
        onOpenTag: ((String) -> Void)? = nil,
        onTagLookup: (() -> [String])? = nil,
        onSettleTyping: (([InlineTextFfi]) -> Void)? = nil,
        slashCommands: [SlashCommand] = [],
        onSlashCommand: ((SlashPick) -> Void)? = nil,
        takesKeyboardOnEntry: Bool = false,
        onNavigatePrevious: (() -> Void)? = nil,
        onNavigateNext: (() -> Void)? = nil,
        onStopNavigationRepeat: (() -> Void)? = nil,
        onUndo: (() -> Void)? = nil,
        onRedo: (() -> Void)? = nil,
        canUndoProvider: (() -> Bool)? = nil,
        canRedoProvider: (() -> Bool)? = nil,
        onIndent: (() -> Void)? = nil,
        onOutdent: (() -> Void)? = nil,
        blockColor: String? = nil,
        accentColor: UIColor? = nil,
        onSetBlockColor: ((String?) -> Void)? = nil,
        blockBackgroundColor: String? = nil,
        onSetBlockBackgroundColor: ((String?) -> Void)? = nil,
        textDirection: String? = nil,
        themeForegroundColor: UIColor? = nil,
        keyboardAppearance: UIKeyboardAppearance = .default,
        onMentionLookup: (() -> [MentionCandidate])? = nil,
        onOpenLeafLink: ((String) -> Void)? = nil
    ) {
        self._spans = spans
        self._isFocused = isFocused
        self.placeholder = placeholder
        self.placeholderTakesTextLayout = placeholderTakesTextLayout
        self.baseFont = baseFont
        self.extraAttrs = extraAttrs
        self.focusCursorAt = focusCursorAt
        self.onSave = onSave
        self.onSaveSpans = onSaveSpans
        self.onNewBlock = onNewBlock
        self.onDeleteBloc = onDeleteBloc
        self.onMergeAvecPrecedent = onMergeAvecPrecedent
        self.onConvert = onConvert
        self.isCode = isCode
        self.isProse = isProse
        self.onReturn = onReturn
        self.alignment = alignment
        self.onPasteText = onPasteText
        self.onPasteBlocks = onPasteBlocks
        self.onOpenFootnote = onOpenFootnote
        self.onTypeFootnoteMark = onTypeFootnoteMark
        self.onEditFormula = onEditFormula
        self.onOpenTag = onOpenTag
        self.onTagLookup = onTagLookup
        self.onSettleTyping = onSettleTyping
        self.slashCommands = slashCommands
        self.onSlashCommand = onSlashCommand
        self.takesKeyboardOnEntry = takesKeyboardOnEntry
        self.onNavigatePrevious = onNavigatePrevious
        self.onNavigateNext = onNavigateNext
        self.onStopNavigationRepeat = onStopNavigationRepeat
        self.onUndo = onUndo
        self.onRedo = onRedo
        self.canUndoProvider = canUndoProvider
        self.canRedoProvider = canRedoProvider
        self.onIndent = onIndent
        self.onOutdent = onOutdent
        self.blockColor = blockColor
        self.accentColor = accentColor
        self.onSetBlockColor = onSetBlockColor
        self.blockBackgroundColor = blockBackgroundColor
        self.onSetBlockBackgroundColor = onSetBlockBackgroundColor
        self.textDirection = textDirection
        self.themeForegroundColor = themeForegroundColor
        self.keyboardAppearance = keyboardAppearance
        self.onMentionLookup = onMentionLookup
        self.onOpenLeafLink = onOpenLeafLink
    }

    public func makeUIView(context: Context) -> ExpandingTextView {
        let tv = ExpandingTextView()
        tv.delegate = context.coordinator
        tv.backgroundColor = .clear
        tv.font = baseFont
        tv.textColor = .label
        tv.tintColor = resolvedSelectionTint(settings)
        tv.isEditable = isEnabled
        tv.isSelectable = isEnabled
        tv.typingAttributes = [.font: baseFont, .foregroundColor: UIColor.label]
        tv.allowsEditingTextAttributes = true
        if isCode, !isProse { tv.takeTextLiterally() }
        tv.isScrollEnabled = false
        tv.textContainer.lineFragmentPadding = 0
        tv.textContainerInset = paragraphInsets
        context.coordinator.tv = tv
        let coord = context.coordinator
        tv.makeKeyboardBar = { [weak coord] in coord?.makeToolbarInTime() }
        tv.onShiftEnter = { [weak coord] in
            coord?.shiftEnterTyped = true
            coord?.tv?.insertText("\n")
            coord?.shiftEnterTyped = false
        }
        tv.onToggleBold      = { [weak coord] in coord?.toggleBold() }
        tv.onToggleItalic    = { [weak coord] in coord?.toggleItalic() }
        tv.onToggleUnderline = { [weak coord] in coord?.toggleUnderline() }
        tv.onNavigatePrevious  = { [weak coord] in coord?.parent.onNavigatePrevious?() }
        tv.onNavigateNext      = { [weak coord] in coord?.parent.onNavigateNext?() }
        tv.onPasteText = { [weak coord] in coord?.parent.onPasteText?($0) ?? false }
        tv.onPasteBlocks = { [weak coord] in coord?.parent.onPasteBlocks?($0) ?? false }
        tv.takesBlocks = { [weak coord] in coord?.parent.onPasteBlocks != nil }
        tv.runsToCopy = { [weak coord] in coord?.spans(of: $0) ?? [] }
        tv.onPasteRuns = { [weak coord] in coord?.pasteRuns($0) ?? false }
        tv.onTab = { [weak coord] in coord?.parent.onReturn?() != nil }
        tv.onMenuKey = { [weak coord] key in coord?.slashMenuHandles(key) ?? false }
        tv.onStopNavigationRepeat = { [weak coord] in coord?.parent.onStopNavigationRepeat?() }
        if takesKeyboardOnEntry {
            tv.onEnterWindow = { [weak coord] in coord?.takeKeyboard() }
        }
        if spans.isEmpty { tv.attributedText = context.coordinator.placeholder() }
        else { tv.attributedText = withExtras(spansToAttributed(spans, police: baseFont, blockColor: blockColor, themeForeground: themeForegroundColor)) }
        return tv
    }

    /// Half the PARAGRAPH SPACING gap above the text, half below: two
    /// neighbouring blocks then sit exactly one gap apart. Sized on the body
    /// text, so it grows with the text-size slider.
    var paragraphInsets: UIEdgeInsets {
        Self.paragraphInsets(typography: typography, fontScale: readerFontScale)
    }

    public static func paragraphInsets(typography: ReaderTypographyOverrides,
                                       fontScale: Double) -> UIEdgeInsets {
        let body = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * CGFloat(fontScale)
        let half = typography.paragraphGap(baseFontSize: body) / 2
        return UIEdgeInsets(top: half, left: 0, bottom: half, right: 0)
    }

    public func updateUIView(_ tv: ExpandingTextView, context: Context) {
        let insets = paragraphInsets
        if tv.textContainerInset != insets {
            tv.textContainerInset = insets
            tv.invalidateIntrinsicContentSize()
        }
        let coord = context.coordinator
        coord.parent = self
        // Gate every setter behind an equality check : SwiftUI calls
        // `updateUIView` for ALL rows on every parent re-render, even
        // when the row's own props are unchanged. Unconditionally
        // touching `tintColor` / `textAlignment` / `semanticContent…`
        // / pushing a new accent → UIImage rebuild forces a layout
        // pass per row per frame and is the dominant source of
        // scroll jank in the editor (verified by an audit). The
        // checks themselves are nanoseconds; the avoided work is ms.
        if coord.lastSyncedBlockColor != blockColor {
            coord.updateBlockColorButton(blockColor)
        }
        if coord.lastSyncedBlockBackgroundColor != blockBackgroundColor {
            coord.updateBlockBackgroundColorButton(blockBackgroundColor)
            coord.lastSyncedBlockBackgroundColor = blockBackgroundColor
        }
        if coord.lastSyncedTextDirection != textDirection {
            switch textDirection {
            case "rtl":
                tv.textAlignment = .right
                tv.semanticContentAttribute = .forceRightToLeft
            case "ltr":
                tv.textAlignment = .left
                tv.semanticContentAttribute = .forceLeftToRight
            default:
                tv.textAlignment = .natural
                tv.semanticContentAttribute = .unspecified
            }
            coord.lastSyncedTextDirection = textDirection
        }
        if let alignment, tv.textAlignment != alignment { tv.textAlignment = alignment }
        if coord.currentAccentColor != accentColor {
            coord.currentAccentColor = accentColor
            coord.updatePasteButton()
        }
        let tint = resolvedSelectionTint(settings)
        if tv.tintColor != tint { tv.tintColor = tint }
        // Pin link colour to the theme foreground (or `.label`) instead
        // of letting UIKit derive it from `tintColor` — which can drift
        // to white / black depending on selection-tint settings and
        // leave links invisible against the doc background (e.g. a
        // YouTube URL going black on a dark doc). The link attributes
        // are merged with each `.link` attribute on the spans.
        let linkColor: UIColor = themeForegroundColor ?? .label
        let linkAttrs: [NSAttributedString.Key: Any] = [
            .foregroundColor: linkColor,
            .underlineStyle: NSUnderlineStyle.single.rawValue,
        ]
        if (tv.linkTextAttributes?[.foregroundColor] as? UIColor) != linkColor {
            tv.linkTextAttributes = linkAttrs
        }
        if tv.isEditable != isEnabled { tv.isEditable = isEnabled }
        if tv.isSelectable != isEnabled { tv.isSelectable = isEnabled }
        if tv.keyboardAppearance != keyboardAppearance {
            tv.keyboardAppearance = keyboardAppearance
            // The text view needs to be told the input view changed
            // so iOS re-renders the keyboard with the new appearance
            // while it's already on screen — otherwise the swap only
            // takes effect the *next* time the keyboard is shown.
            if tv.isFirstResponder { tv.reloadInputViews() }
        }
        // Hard iOS limitation — the keyboard host window lives in
        // another process (`UIRemoteKeyboardWindow`) and only takes
        // `.light` / `.dark` via `keyboardAppearance`. Tinting the
        // accessory container in the doc theme worked visually but
        // hid scrolling text behind the opaque strip, which was
        // worse than the seam. Native apps (Notion, Craft, Bear)
        // accept the seam too. Confirmed in Apple forum #707262.
        // Undo / redo button visuals already have an internal cache
        // (see `RichTextEditorCoordinator.lastCanUndo`) — leave the
        // call here so the buttons stay live during edits.
        coord.updateUndoRedoButtons()
        if !isEnabled && tv.isFirstResponder {
            tv.resignFirstResponder()
            DispatchQueue.main.async { isFocused = false }
        }

        synchronizeText(tv, coordinator: coord, isEnabled: isEnabled)

        if isFocused { coord.awaitsFocusBinding = false }
        if isFocused && !tv.isFirstResponder && !coord.refocusSuppressed {
            let pos = focusCursorAt
            DispatchQueue.main.async {
                // Another block may have taken the keyboard since.
                guard isFocused else { return }
                _ = tv.becomeFirstResponder()
                // UTF-16: an emoji is one character and two units, so a
                // character count would stop short of the end.
                let end = tv.textStorage.length
                let loc = pos.map { min($0, end) } ?? end
                tv.selectedRange = NSRange(location: loc, length: 0)
            }
        } else if !isFocused && tv.isFirstResponder && !coord.awaitsFocusBinding {
            tv.resignFirstResponder()
        }
        // L'etat SwiftUI a rattrape l'intention : le drapeau a fait son
        // office, on le baisse pour que le prochain focus programmatique
        // (nouveau bloc, reinsertion par annulation) passe normalement.
        if !isFocused { coord.refocusSuppressed = false }
    }

    /// Refreshes the rendered text independently of focus and toolbar handling.
    /// A typography change must invalidate the cache even when prose is unchanged.
    func synchronizeText(_ tv: ExpandingTextView, coordinator coord: Coordinator,
                         isEnabled: Bool) {
        coord.parent = self
        let extras = extraAttrs ?? [:]
        let typographyChanged = coord.lastSyncedBaseFont != baseFont
            || !coord.lastSyncedExtraAttrs.isEqual(to: extras)
        // Skip recomputation when spans have not changed: SwiftUI re-renders
        // the whole ForEach on every keystroke (typically for a single block); no need
        // to rebuild NSAttributedString for the N-1 other unchanged blocks.
        // We also recompute when `blockColor` flips — else the user would
        // have to leave the leaf and come back to see the new colour, because
        // the spans-equality check would skip the `spansToAttributed` rebuild.
        if coord.lastSyncedSpans != spans
            || coord.lastSyncedBlockColor != blockColor
            || coord.lastSyncedIsEnabled != isEnabled
            || coord.lastSyncedThemeForeground != themeForegroundColor
            || typographyChanged {
            // Do not reassign tv.font during editing: UITextView.font reapplies
            // the font to ALL the text and would erase per-character bold/italic.
            let editingText: NSAttributedString = spans.isEmpty
                ? NSAttributedString(string: "",
                                      attributes: [.font: baseFont,
                                                   .foregroundColor: themeForegroundColor ?? UIColor.label])
                : withExtras(spansToAttributed(spans, police: baseFont, blockColor: blockColor, themeForeground: themeForegroundColor))
            if !coord.isEditing {
                tv.font = baseFont
                tv.attributedText = spans.isEmpty ? coord.placeholder() : editingText
            } else if tv.attributedText.sourceText != editingText.sourceText
                        || coord.lastSyncedBlockColor != blockColor
                        || coord.lastSyncedThemeForeground != themeForegroundColor
                        || typographyChanged {
                // Preserve the cursor position when only attributes changed;
                // jump to the end on a string-level edit (undo/redo).
                var savedTyping = tv.typingAttributes
                // When the block colour just flipped AND the user has no
                // pending inline colour active, update the default foreground
                // in `typingAttributes` so the *next* keystroke inherits the
                // new block colour instead of staying on the previous value
                // (typically UIColor.label = white in dark mode).
                if coord.lastSyncedBlockColor != blockColor && coord.pendingColor == nil
                    && savedTyping[.pinkhaColor] == nil {
                    savedTyping[.foregroundColor] = blockColor.map(uiColorFromName) ?? UIColor.label
                }
                if typographyChanged {
                    // Keep explicit inline styles while replacing inherited
                    // reader formatting, including when customization is reset.
                    savedTyping[.font] = fontWithTraits(
                        baseFont,
                        bold: savedTyping[.pinkhaBold] as? Bool == true,
                        italic: savedTyping[.pinkhaItalic] as? Bool == true)
                    for key in coord.lastSyncedExtraAttrs.allKeys {
                        if let key = key as? NSAttributedString.Key {
                            savedTyping.removeValue(forKey: key)
                        }
                    }
                    savedTyping.merge(extras) { _, new in new }
                }
                let savedSelection = tv.selectedRange
                let stringChanged = tv.attributedText.sourceText != editingText.sourceText
                tv.attributedText = editingText
                tv.selectedRange = stringChanged
                    ? NSRange(location: editingText.length, length: 0)
                    : savedSelection
                tv.typingAttributes = savedTyping
                coord.storedSpans = coord.spans(of: tv.attributedText)
                if stringChanged {
                    coord.knownText = tv.text ?? ""
                    coord.endSlashSession()
                }
            }
            coord.lastSyncedSpans = spans
            coord.lastSyncedBlockColor = blockColor
            coord.lastSyncedIsEnabled = isEnabled
            coord.lastSyncedThemeForeground = themeForegroundColor
            coord.lastSyncedBaseFont = baseFont
            coord.lastSyncedExtraAttrs = NSDictionary(dictionary: extras, copyItems: true)
            tv.invalidateIntrinsicContentSize()
        }
    }

    /// Overlays `extraAttrs` (e.g. strikethrough for todo) on top of the span-derived attributes.
    func withExtras(_ attr: NSAttributedString) -> NSAttributedString {
        guard let extras = extraAttrs, !extras.isEmpty else { return attr }
        let m = NSMutableAttributedString(attributedString: attr)
        m.addAttributes(extras, range: NSRange(location: 0, length: m.length))
        applyWordSpacing(extras, to: m)
        return m
    }

    public func makeCoordinator() -> RichTextEditorCoordinator { RichTextEditorCoordinator(parent: self) }
}
