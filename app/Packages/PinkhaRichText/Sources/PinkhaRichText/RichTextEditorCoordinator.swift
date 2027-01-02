import UIKit
import SwiftUI
import PinkhaFFI
import PinkhaCore

// ── Coordinator RichTextEditor ────────────────────────────────────────────────

/// Coordinator for `RichTextEditor`: UITextView delegate + pill toolbar manager.
/// Defined at module level to allow extensions in separate files.
public final class RichTextEditorCoordinator: NSObject, UITextViewDelegate {

    var parent: RichTextEditor
    weak var tv: ExpandingTextView?
    var isEditing = false
    var isDeleting = false
    /// Vrai entre le moment ou l'utilisateur demande la fermeture du clavier
    /// et le moment ou l'etat SwiftUI a rattrape cette intention.
    ///
    /// La descente du clavier change la zone sure du bas, donc la liste se
    /// remet en page, donc `updateUIView` repasse sur la rangee — avec un
    /// `isFocused` encore a `true`, puisque le binding n'est ecrit qu'ensuite
    /// par `textViewDidEndEditing`. Le reconciliateur y voyait « focalise mais
    /// pas premier repondant » et reprogrammait le focus : le clavier
    /// remontait aussitot.
    ///
    /// Ce drapeau bloque UNIQUEMENT la reprogrammation. Ne pas corriger ce
    /// bug en touchant au corps de la tache : elle pose aussi `selectedRange`,
    /// et l'en empecher fait atterrir le curseur n'importe ou — les taps
    /// deviennent des selections de mots et la correction arriere emporte des
    /// lignes entieres. Teste, constate, reverti.
    var refocusSuppressed = false
    /// The text as the model last had it, during an edit. Ending the edit
    /// saves only what differs: a row being replaced (an undo turns a list item
    /// back into text) would otherwise write its old text over the new one.
    var storedSpans: [InlineTextFfi]?
    /// The text view took the keyboard before `isFocused` could say so
    /// (`takesKeyboardOnEntry`): a refresh in between must not take it back.
    var awaitsFocusBinding = false
    var shiftEnterTyped = false
    var lastSelection = NSRange(location: 0, length: 0)
    // Active typing color without a selection: UIKit resets typingAttributes
    // after each character (and opening a menu may resign first responder),
    // so we re-inject the color just before each insertion.
    var pendingColor: String? = nil
    var pendingHighlight: HighlightColor? = nil
    var pendingAside: Aside? = nil
    var toolbarActionInProgress = false
    var selectionGeneration = 0
    weak var btnTextStyle: UIButton?
    weak var btnColor: UIButton?
    weak var btnBlockColor: UIButton?
    /// Twin of `btnBlockColor` for the block-level *background* color
    /// (Craft / Notion highlight). Lives right next to ¶ in the
    /// keyboard pill; the SwiftUI parent pushes its current value via
    /// `updateUIView` so the swatch / active highlight stays fresh.
    weak var btnBlockBg: UIButton?
    weak var btnPaste: UIButton?
    /// Pushed by the SwiftUI parent on every `updateUIView` —
    /// `setSymbolActive(...)` reads it to paint "active" toolbar
    /// icons in the per-doc accent (or the global one when no
    /// override is set). `nil` falls back to `UIColor(named: "Accent")`.
    var currentAccentColor: UIColor?
    weak var btnUndo: UIButton?
    weak var btnRedo: UIButton?
    var lastCanUndo: Bool?
    var lastCanRedo: Bool?
    /// Spans already synced with the text view — allows skipping the `spansToAttributed`
    /// recomputation during SwiftUI re-renders where this block's spans have not changed.
    var lastSyncedSpans: [InlineTextFfi]?
    /// Rendering inputs that can change without any edit to the stored spans.
    var lastSyncedBaseFont: UIFont?
    var lastSyncedExtraAttrs: NSDictionary = [:]
    /// Mirror of `parent.blockColor` at last `updateUIView` recompute. Lets us
    /// detect "spans unchanged but block colour changed" — without this guard
    /// the user has to leave and re-enter the leaf for the new block colour to
    /// render, because the spans-equality check skips the `spansToAttributed`
    /// rebuild.
    var lastSyncedBlockColor: String?
    /// Mirror of `parent.blockBackgroundColor` for the same
    /// re-render-gating reason. Without this guard,
    /// `updateBlockBackgroundColorButton` rebuilds a fresh UIImage
    /// every `updateUIView`, multiplied across every row, multiplied
    /// across every scroll frame.
    var lastSyncedBlockBackgroundColor: String?
    /// Mirror of `parent.textDirection`. Touching `tv.textAlignment`
    /// or `tv.semanticContentAttribute` triggers a full layout pass
    /// on the UITextView — way too expensive to do on every row on
    /// every render. The guard makes it a no-op when nothing changed.
    var lastSyncedTextDirection: String?
    /// Mirror of `parent.themeForegroundColor`. When the user flips the
    /// Books-style theme, the spans need to be re-rendered with the
    /// new default foreground — but the spans-equality short-circuit
    /// would otherwise skip the rebuild.
    var lastSyncedThemeForeground: UIColor?
    /// Mirror of `parent.isEnabled` (lock state). When the user locks the
    /// page, empty blocks should hide their placeholder — but the spans-
    /// equality short-circuit otherwise prevents the recompute, leaving the
    /// stale placeholder visible until the user scrolls or closes the leaf.
    /// Tracked here so `updateUIView` can force the refresh on flip.
    var lastSyncedIsEnabled: Bool?
    // The pill toolbar — animated to alpha 0 when a dropdown menu opens
    // (Notes.app style: the toolbar fades while the menu is visible).
    weak var toolbarPill: UIView?
    /// Floating chips for `@`-mentions and `/` commands. Created on first
    /// trigger, kept around (hidden) for subsequent triggers.
    weak var suggestionBar: SuggestionBar?
    var slashSession: SlashSession?
    /// The text as the last edit or sync left it: what an edit is compared
    /// with, to tell a shortcut being completed from text already there.
    var knownText = ""
    /// Anchors the live mention session. `start` is the offset of
    /// the `@` character, the query is everything typed after it.
    /// `nil` when no mention is in progress.
    struct MentionSession {
        let start: Int
        var queryLength: Int
        var candidates: [MentionCandidate]
        /// `@` for a leaf, `#` for a tag.
        var trigger = "@"
    }
    var mentionSession: MentionSession?
    var toolbarHidden = false
    // Guard window: for ~700 ms after a menu opens, ignore spurious
    // `textViewDidChangeSelection` events UIKit emits during presentation
    // (otherwise the pill flickers or never hides).
    var menuPresentingUntil: Date?

    /// Dernier état connu du presse-papiers.
    ///
    /// `UIPasteboard.general.hasStrings` traverse une frontière de processus :
    /// c'est le démon du presse-papiers qui répond, pas un champ en mémoire.
    /// Il était interrogé depuis `updateToolbar`, donc **à chaque frappe et
    /// à chaque changement de sélection**, plus une fois par mise à jour de
    /// vue SwiftUI. Sur un appareil réel, ces allers-retours s'additionnent
    /// sur le thread principal, exactement là où l'éditeur doit rester
    /// fluide.
    ///
    /// L'état ne change qu'à deux moments : quand le presse-papiers change
    /// (notification), et quand l'app revient au premier plan — une copie
    /// faite dans une autre app pendant qu'on était en arrière-plan
    /// n'émet pas de notification.
    private var pasteboardHasContent = RichTextEditorCoordinator.somethingToPaste()

    init(parent: RichTextEditor) {
        self.parent = parent
        super.init()
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(pasteboardChanged),
            name: UIPasteboard.changedNotification,
            object: nil)
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(pasteboardChanged),
            name: UIApplication.didBecomeActiveNotification,
            object: nil)
    }

    @objc func pasteboardChanged() {
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.pasteboardHasContent = Self.somethingToPaste()
            self.updatePasteButton()
        }
    }

    private static func somethingToPaste() -> Bool {
        UIPasteboard.general.hasStrings || BlocksPasteboard.holdsBlocksOrFile()
    }

    /// Lecture sans traverser la frontière de processus.
    var cachedPasteboardHasContent: Bool { pasteboardHasContent }

    func placeholder() -> NSAttributedString {
        guard parent.isEnabled else { return NSAttributedString(string: "") }
        let layout = parent.placeholderTakesTextLayout ? parent.extraAttrs ?? [:] : [:]
        return NSAttributedString(string: parent.placeholder,
                                  attributes: layout.merging([.foregroundColor: UIColor.tertiaryLabel,
                                                              .font: parent.baseFont]) { _, own in own })
    }

    // ── UITextViewDelegate ────────────────────────────────────────────────────

    public func textViewDidBeginEditing(_ tv: UITextView) {
        isEditing = true
        // L'utilisateur revient dans un bloc : l'intention de fermeture est
        // caduque.
        refocusSuppressed = false
        if awaitsFocusBinding {
            // Inside a SwiftUI update, where a state write is dropped.
            DispatchQueue.main.async { [weak self] in self?.parent.isFocused = true }
        } else {
            parent.isFocused = true
        }
        rememberSelection(tv.selectedRange, length: tv.attributedText.length)
        // Default foreground: block-level colour when set, otherwise the
        // standard label colour. This is what newly typed text inherits.
        // Without this, typing in a coloured block would produce white text
        // because UIKit would use the bare `UIColor.label` default.
        let defaultForeground: UIColor = parent.blockColor.map(uiColorFromName) ?? .label
        // Clear the placeholder when editing begins.
        if tv.textColor == .tertiaryLabel {
            tv.attributedText = NSAttributedString(string: "", attributes: [
                .font: parent.baseFont,
                .foregroundColor: defaultForeground
            ])
        }
        tv.typingAttributes = [.font: parent.baseFont, .foregroundColor: defaultForeground]
        tv.typingAttributes.merge(parent.extraAttrs ?? [:]) { _, new in new }
        knownText = tv.text ?? ""
        storedSpans = spans(of: tv.attributedText)
        updateToolbar()
    }

    /// Gives this block the keyboard from outside the update pass, the caret at
    /// `offset`: for `takesKeyboardOnEntry`, and for the double tap that opens
    /// a locked leaf. False when the view would not take it.
    ///
    /// `isFocused` only follows later. Until it does, `updateUIView` must not
    /// take the keyboard back — on the Mac it did, then gave it again with the
    /// caret where the row last had it.
    @discardableResult
    public func takeKeyboard(at offset: Int? = nil) -> Bool {
        guard let tv else { return false }
        awaitsFocusBinding = true
        guard tv.becomeFirstResponder() else {
            // The usual path (`isFocused`) will do it.
            awaitsFocusBinding = false
            return false
        }
        let end = tv.textStorage.length
        tv.selectedRange = NSRange(location: min(offset ?? parent.focusCursorAt ?? end, end), length: 0)
        return true
    }

    public func textViewDidChangeSelection(_ tv: UITextView) {
        let selection = normalizedSelection(tv.selectedRange, length: tv.attributedText.length)
        if selection.length > 0 {
            rememberSelection(selection, length: tv.attributedText.length)
        } else {
            cleanRememberedIfStillEmpty(tv)
        }
        closeSlashMenuIfCaretLeft(tv)
        updateToolbar()
        updateUndoRedoButtons()
        // If the user closed a menu (tap in text → selection changed),
        // restore the pill in case it is still hidden.
        // Skip during the guard window to avoid cancelling the requested hide.
        if let until = menuPresentingUntil, Date() < until { return }
        menuPresentingUntil = nil
        setToolbarHidden(false)
    }

    public func textView(_ tv: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
        if slashMenuConsumes(text, replacing: range) { return false }
        // Backspace on an empty block → delete the block
        if text.isEmpty, range == NSRange(location: 0, length: 0), tv.text.isEmpty, parent.onDeleteBloc != nil {
            isDeleting = true
            DispatchQueue.main.async { [weak self] in self?.parent.onDeleteBloc?() }
            return false
        }
        // Backspace at the start of a non-empty block → merge with the previous block
        if text.isEmpty, range == NSRange(location: 0, length: 0), !tv.text.isEmpty,
           parent.onMergeAvecPrecedent != nil {
            isDeleting = true
            let currentSpans = spans(of: tv.attributedText)
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                let removed = self.parent.onMergeAvecPrecedent?(currentSpans) ?? false
                // When the block stays (the merge was refused), it is still
                // being edited: leaving the flag up would skip the save on
                // the next end of editing.
                if !removed { self.isDeleting = false }
            }
            return false
        }
        if parent.isCode, text == "\n" { return typedReturnInCode(tv, replacing: range) }
        if let onReturn = parent.onReturn, text == "\n", !shiftEnterTyped {
            onReturn()
            return false
        }
        // Enter key
        if text == "\n" {
            if shiftEnterTyped {
                // Shift+Enter: let the line break insert normally
                shiftEnterTyped = false
                return true
            }
            // Normal Enter: split the block and create a new one.
            // Preserve the attributes (color, bold…) of the portion after the cursor.
            let afterStart = range.location + range.length
            let attrBefore = tv.attributedText.attributedSubstring(
                from: NSRange(location: 0, length: range.location))
            let attrAfter = tv.attributedText.attributedSubstring(
                from: NSRange(location: afterStart, length: tv.attributedText.length - afterStart))
            let afterSpans = spans(of: attrAfter)
            tv.attributedText = attrBefore.string.isEmpty
                ? NSAttributedString(string: "", attributes: [.font: parent.baseFont, .foregroundColor: UIColor.label])
                : attrBefore
            tv.selectedRange = NSRange(location: attrBefore.length, length: 0)
            save(spans(of: attrBefore))
            parent.onNewBlock?(afterSpans)
            return false
        }
        // Typing color: UIKit resets typingAttributes after each character,
        // so we re-inject the color just before the insertion.
        if !text.isEmpty, text != "\n", let nom = pendingColor {
            tv.typingAttributes[.foregroundColor] = uiColorFromName(nom)
            tv.typingAttributes[.pinkhaColor]     = nom
        }
        if !text.isEmpty, text != "\n", let pendingHighlight {
            tv.typingAttributes = withHighlight(tv.typingAttributes, pendingHighlight)
        }
        if !text.isEmpty, text != "\n", let pendingAside {
            tv.typingAttributes = withAside(tv.typingAttributes, pendingAside)
        }
        return true
    }

    /// Return in a code block is a line of code. After two empty lines at the
    /// end it leaves the block instead, taking them with it — one empty line
    /// separates two functions, so it cannot mean "done". In an empty block it
    /// leaves at once. Returns whether the line is inserted.
    private func typedReturnInCode(_ tv: UITextView, replacing range: NSRange) -> Bool {
        let text = (tv.text ?? "") as NSString
        let emptyLines = "\n\n"
        let leaves = text.length == 0 || text.hasSuffix(emptyLines)
        guard !shiftEnterTyped, leaves, range == NSRange(location: text.length, length: 0) else {
            shiftEnterTyped = false
            return true
        }
        if text.length > 0 {
            let trailing = NSRange(location: text.length - 2, length: 2)
            tv.textStorage.deleteCharacters(in: trailing)
            knownText = tv.text ?? ""
            save(spans(of: tv.attributedText))
        }
        parent.onNewBlock?([])
        return false
    }

    public func textViewDidEndEditing(_ tv: UITextView) {
        isEditing = false
        parent.isFocused = false
        endSlashSession()
        guard !isDeleting else { return }
        // If the UITextView is being detached from the view hierarchy (a
        // structural mutation like indent/outdent shrank the parent's array
        // and SwiftUI is in the middle of removing this view), the indexed
        // bindings into `vm.blocks` are stale — reading or writing them
        // crashes with "Index out of range". Skip the persistence and
        // placeholder restore in that case; the new view that replaces this
        // one will render the correct content from the fresh array.
        guard tv.window != nil else { return }
        let current = spans(of: tv.attributedText)
        if current != storedSpans { save(current) }
        // Use the UITextView's own state instead of reading `parent.spans` —
        // the latter accesses an indexed Binding that may also be stale even
        // when the window check above let us through (e.g. SwiftUI between
        // renders).
        if tv.attributedText.string.isEmpty { tv.attributedText = placeholder() }
        // Losing focus invalidates any in-flight `@…` token: its recorded
        // offsets point into text we may have just replaced with the
        // placeholder, and the bar would otherwise stay on screen ready to
        // commit against a stale range.
        endMentionSession()
    }

    /// Intercepts taps / long-press-then-open on links inside the editor.
    /// Returns `false` to suppress UIKit's default behaviour (opening the
    /// URL externally) when the scheme is `pinkha://` — we hand the path off
    /// to the SwiftUI parent, which navigates to the matching leaf.
    ///
    /// `UITextItemInteraction` was soft-deprecated in iOS 17 in favour of
    /// `textView(_:primaryActionFor:)` returning a `UIAction`, but the new
    /// API doesn't carry the URL inline and forces a different routing
    /// shape. Migration tracked separately ; for now we accept the
    /// deprecation warning and keep the legacy delegate path which still
    /// fires correctly on iOS 26.
    @available(iOS, introduced: 10.0, deprecated: 17.0,
               message: "Kept until we migrate to UITextItem.Link APIs")
    public func textView(_ tv: UITextView,
                  shouldInteractWith url: URL,
                  in characterRange: NSRange,
                  interaction: UITextItemInteraction) -> Bool {
        guard interaction == .invokeDefaultAction else { return true }
        if leafLink(url: url.absoluteString) != nil {
            parent.onOpenLeafLink?(url.absoluteString)
            return false
        }
        if let label = FootnoteLink.label(of: url) {
            parent.onOpenFootnote?(label)
            return false
        }
        if let name = TagLink.name(of: url) {
            parent.onOpenTag?(name)
            return false
        }
        return true
    }

    /// Disable the system long-press menu on links inside the
    /// `UITextView`. Tap is already routed through
    /// `shouldInteractWith` above, so iOS's "Copy link / Open / Share"
    /// menu adds nothing — and on iOS 26.5 its internal range
    /// enumeration crashes with `NSRangeException` on certain attributed
    /// strings (Sentry APPLE-IOS-9). Returning `nil` here skips the
    /// menu altogether.
    public func textView(_ textView: UITextView,
                  menuConfigurationFor textItem: UITextItem,
                  defaultMenu: UIMenu) -> UITextItem.MenuConfiguration? {
        return nil
    }

    /// Handles taps on inline text items. On iOS 17+ this is the
    /// only path that fires inside an *editable* UITextView — the
    /// older `shouldInteractWith` delegate is silent. We route:
    ///   - a link to a leaf, or to a place in one → parent's `onOpenLeafLink`
    ///   - a passage of the ONT Bible → its app, when it is installed
    ///   - any other URL → `UIApplication.shared.open` (Safari)
    /// Non-link text items (data detectors, etc.) keep their
    /// default action.
    public func textView(_ textView: UITextView,
                  primaryActionFor textItem: UITextItem,
                  defaultAction: UIAction) -> UIAction? {
        if case .textAttachment(let attachment) = textItem.content, attachment is FormulaAttachment {
            let range = textItem.range
            return UIAction { [weak self] _ in self?.editFormula(in: range) }
        }
        if case .link(let url) = textItem.content {
            if leafLink(url: url.absoluteString) != nil {
                return UIAction { [weak self] _ in
                    self?.parent.onOpenLeafLink?(url.absoluteString)
                }
            }
            if let label = FootnoteLink.label(of: url) {
                return UIAction { [weak self] _ in self?.parent.onOpenFootnote?(label) }
            }
            if let name = TagLink.name(of: url) {
                return UIAction { [weak self] _ in self?.parent.onOpenTag?(name) }
            }
            return UIAction { _ in
                OntBible.open(url) { UIApplication.shared.open(url) }
            }
        }
        return defaultAction
    }

    public func textViewDidChange(_ tv: UITextView) {
        let text = tv.text ?? ""
        let previousText = knownText
        knownText = text
        // A typed space must widen like the others, and a letter typed after
        // a space must not inherit its width. Attribute-only: the selection
        // stays, and no change notification follows. Not during a composition
        // (marked text): touching the storage would disturb the IME.
        if tv.markedTextRange == nil {
            applyWordSpacing(parent.extraAttrs ?? [:], to: tv.textStorage)
            if !parent.isCode {
                markMonospacedRuns(in: tv.textStorage)
                rejoinPictures(in: tv.textStorage)
                tv.textStorage.decorateTags()
            }
        }

        // Extract styled spans up front so the shortcut path can keep
        // bold/italic on the trailing content (e.g. `# **Hello**` →
        // H1 with the bold preserved).
        var currentSpans = spans(of: tv.attributedText)
        if let convert = parent.onConvert, tv.markedTextRange == nil,
           let shortcut = typedMarkdownShortcut(from: previousText, to: text, spans: currentSpans) {
            endSlashSession()
            let caret = max(0, tv.selectedRange.location - shortcut.prefixLength)
            removeTypedCharacters(NSRange(location: 0, length: shortcut.prefixLength), from: tv, caret: caret)
            convert(TypedConversion(typed: shortcut.typed, content: shortcut.content, caret: caret))
            return
        }

        // URL auto-detect : the moment the user types a separator
        // (space or newline) right after something that parses as a
        // URL, retroactively wrap the preceding word in a `.link`
        // attribute. Inline rewrite keeps the typing flow uninterrupted
        // — no popups, no extra keystrokes — and round-trips back to
        // `InlineStyle::Link(String)` via `attributedToSpans`.
        if convertTypedInlineCode(tv, previousText: previousText) || convertTypedLink(tv, previousText: previousText)
            || convertTypedFootnoteMark(tv, previousText: previousText)
            || convertTypedHighlight(tv, previousText: previousText)
            || convertTypedAside(tv, previousText: previousText)
            || convertTypedFormula(tv, previousText: previousText)
            || linkifyWordEndingAtCursor(tv) {
            currentSpans = spans(of: tv.attributedText)
        }

        // Auto-embed : if the block now contains *only* one URL (and
        // nothing else, save for surrounding whitespace), promote it
        // to a `.embed` block. Routes through the same `onConvert`
        // path the long-press "Convert to embed" menu uses, so the
        // resulting block-content rewrite is undoable. Skipping any
        // block that has an external `pinkha://` link — those are
        // typed via the `@`-mention picker and we want them to stay
        // inline.
        if let convert = parent.onConvert, let url = soleURLForAutoEmbed(in: currentSpans) {
            Haptic.soft()
            removeTypedCharacters(NSRange(location: 0, length: tv.textStorage.length), from: tv, caret: 0)
            convert(TypedConversion(typed: currentSpans, content: .embed(url: url), caret: 0))
            return
        }

        // `@`-mention trigger : the user just typed `@` at the start
        // of the editor or right after whitespace. Show a chooser
        // populated by the parent's `onMentionLookup`. The picked
        // doc replaces the `@` with a `pinkha://leaf/{id}` link
        // carrying the doc's title.
        offerMentionIfTriggered(tv)
        updateSlashMenu(in: tv, previousText: previousText)

        // save() = update parent.spans + call onSaveSpans → vm.saveBlock → capture the burst anchor for undo.
        // Called on every keystroke so that canUndo is true from the first character.
        save(currentSpans)
        if tv.selectedRange.length == 0 { clearRememberedSelection() }
        tv.invalidateIntrinsicContentSize()
        updateUndoRedoButtons()
    }

    /// Scans the word immediately preceding the cursor when the
    /// character just typed was a whitespace separator (space /
    /// newline / tab), promotes it to a hyperlink if `NSDataDetector`
    /// recognises it as a URL, and returns `true` if it actually
    /// applied a link (so the caller re-extracts spans).
    @discardableResult
    private func linkifyWordEndingAtCursor(_ tv: UITextView) -> Bool {
        guard !parent.isCode else { return false }
        let ns = tv.attributedText.string as NSString
        let cursor = tv.selectedRange.location
        // Cursor must be right after a separator character.
        guard cursor > 0, cursor <= ns.length else { return false }
        let separators: CharacterSet = .whitespacesAndNewlines
        let prevScalar = ns.substring(with: NSRange(location: cursor - 1, length: 1)).unicodeScalars.first
        guard let s = prevScalar, separators.contains(s) else { return false }
        // Walk backwards over non-separator chars to find the word
        // start. Stop on another separator or the leaf start.
        var start = cursor - 1
        while start > 0 {
            let ch = ns.substring(with: NSRange(location: start - 1, length: 1))
            if let scalar = ch.unicodeScalars.first, separators.contains(scalar) { break }
            start -= 1
        }
        let wordRange = NSRange(location: start, length: cursor - 1 - start)
        guard wordRange.length >= 4 else { return false } // shortest sensible URL : a.b/
        // Skip if the word already carries a `.link` attribute (user
        // typed inside an existing link or pasted one we already
        // styled). Avoids re-stomping on attributes.
        if tv.attributedText.attribute(.link, at: wordRange.location,
                                       effectiveRange: nil) != nil {
            return false
        }
        // An address quoted as code is an example, not a link.
        if attributesAreCode(tv.attributedText.attributes(at: wordRange.location, effectiveRange: nil),
                             baseFont: parent.baseFont) {
            return false
        }
        let candidate = ns.substring(with: wordRange)
        guard let url = resolveURL(candidate) else { return false }
        let m = NSMutableAttributedString(attributedString: tv.attributedText)
        m.addAttribute(.link, value: url, range: wordRange)
        tv.textStorage.beginEditing()
        tv.textStorage.setAttributedString(m)
        tv.textStorage.endEditing()
        // The text length is unchanged, so restoring the cursor to its
        // pre-edit location keeps the typing flow intact.
        tv.selectedRange = NSRange(location: cursor, length: 0)
        return true
    }

    /// Top-level entry: starts a mention session when `@` is typed,
    /// otherwise updates / closes an in-progress one based on the
    /// text the user added or removed after the `@`.
    private func offerMentionIfTriggered(_ tv: UITextView) {
        guard parent.onMentionLookup != nil || parent.onTagLookup != nil else { return }
        if let session = mentionSession {
            updateMentionSession(session, in: tv)
        } else {
            startMentionSessionIfNeeded(in: tv)
        }
    }

    /// Detects the `@` at-start-of-word pattern and, if matched,
    /// installs / shows the floating chip bar above the keyboard
    /// pill and seeds it with every candidate (unfiltered).
    private func startMentionSessionIfNeeded(in tv: UITextView) {
        let ns = tv.attributedText.string as NSString
        let cursor = tv.selectedRange.location
        guard cursor > 0, cursor <= ns.length else { return }
        let prev = ns.substring(with: NSRange(location: cursor - 1, length: 1))
        guard prev == "@" || prev == "#" else { return }
        if cursor >= 2 {
            let before = ns.substring(with: NSRange(location: cursor - 2, length: 1))
            if let scalar = before.unicodeScalars.first,
               !CharacterSet.whitespacesAndNewlines.contains(scalar) {
                return
            }
        }
        let candidates = prev == "@" ? parent.onMentionLookup?() ?? []
            : (parent.onTagLookup?() ?? []).map { MentionCandidate(id: $0, title: $0) }
        guard !candidates.isEmpty else { return }
        mentionSession = MentionSession(
            start: cursor - 1, queryLength: 0, candidates: candidates, trigger: prev,
        )
        showMentions(candidates)
    }

    /// Mirrors the user's editing on top of the session: extends the
    /// query when they type more letters, shrinks it when they
    /// backspace, and tears the session down when they step outside
    /// the `@…` token (typing whitespace, moving the cursor away, or
    /// deleting the `@` itself).
    private func updateMentionSession(_ session: MentionSession, in tv: UITextView) {
        let ns = tv.attributedText.string as NSString
        let cursor = tv.selectedRange.location
        // Cursor must stay strictly after the `@`. If it moves to or
        // before the anchor, the session is over.
        guard cursor > session.start, session.start < ns.length else {
            endMentionSession()
            return
        }
        // The character at the anchor must still be `@`.
        let atChar = ns.substring(with: NSRange(location: session.start, length: 1))
        guard atChar == session.trigger else { endMentionSession(); return }
        let queryLength = cursor - session.start - 1
        // Whitespace inside the query closes the session (and leaves
        // the typed text in place — no replacement).
        let queryRange = NSRange(location: session.start + 1, length: queryLength)
        let query = ns.substring(with: queryRange)
        if query.rangeOfCharacter(from: .whitespacesAndNewlines) != nil {
            endMentionSession()
            return
        }
        let filtered = session.candidates.filter {
            query.isEmpty
                || $0.title.range(of: query, options: .caseInsensitive) != nil
        }
        // Update state + UI. Empty filter = no chips, but we keep the
        // session alive so backspacing back to a matching prefix
        // brings the bar back.
        mentionSession = MentionSession(
            start: session.start,
            queryLength: queryLength,
            candidates: session.candidates,
            trigger: session.trigger,
        )
        showMentions(filtered)
    }

    /// At most 20 chips. None matching leaves the bar empty rather than
    /// closed: deleting a letter brings the chips back.
    private func showMentions(_ candidates: [MentionCandidate]) {
        let shown = Array(candidates.prefix(20))
        showSuggestionBar(
            shown.map { .init(title: $0.title, symbol: mentionSession?.trigger == "#" ? "number" : "doc.text") },
            highlighted: nil,
            onPick: { [weak self] index in
                guard shown.indices.contains(index) else { return }
                self?.commitMention(shown[index])
            },
            onDismiss: { [weak self] in self?.endMentionSession() })
    }

    /// Installs (or reveals) the floating bar above the keyboard
    /// pill. The bar is a subview of the input-accessory container
    /// (same view that hosts the pill), positioned with a negative
    /// `y` so it draws above the container's bounds — relies on
    /// `container.clipsToBounds = false`, set in `makeToolbar()`.
    /// Living in the same window as the pill avoids the cross-
    /// window conversion mess we hit earlier (the keyboard's
    /// `UITextEffectsWindow` is opaque to the app window).
    func showSuggestionBar(_ chips: [SuggestionBar.Chip], highlighted: Int?,
                           onPick: @escaping (Int) -> Void, onDismiss: @escaping () -> Void) {
        guard let pill = toolbarPill, let container = pill.superview else { return }
        let bar: SuggestionBar
        if let existing = suggestionBar {
            bar = existing
        } else {
            bar = SuggestionBar()
            bar.translatesAutoresizingMaskIntoConstraints = true
            bar.isHidden = true
            container.addSubview(bar)
            suggestionBar = bar
        }
        bar.onPick = onPick
        bar.onDismiss = onDismiss
        // Just above the pill, which sits in the container with a small margin.
        let gap: CGFloat = 4
        bar.frame = CGRect(
            x: 0,
            y: pill.frame.minY - SuggestionBar.height - gap,
            width: container.bounds.width,
            height: SuggestionBar.height)
        bar.setChips(chips, highlighted: highlighted)
        container.bringSubviewToFront(bar)
        guard bar.isHidden || bar.alpha < 1 else { return }
        bar.isHidden = false
        UIView.animate(withDuration: 0.15) { bar.alpha = 1 }
    }

    func hideSuggestionBar() {
        guard let bar = suggestionBar, !bar.isHidden else { return }
        UIView.animate(withDuration: 0.15) {
            bar.alpha = 0
        } completion: { [weak self] _ in
            // Shown again before the fade ended.
            guard self?.mentionSession == nil, self?.slashSession?.isOpen != true else { return }
            bar.isHidden = true
        }
    }

    /// Replaces the `@…` token by the candidate's title styled as a
    /// `pinkha://leaf/{id}` link, then closes the session.
    private func commitMention(_ candidate: MentionCandidate) {
        guard let tv, let session = mentionSession else { return }
        // The session records where the `@…` token sits, but it is only
        // refreshed from `textViewDidChange` — which does *not* fire when
        // the text is replaced programmatically (an undo pushing new text
        // through `updateUIView`, or the placeholder swap on end-editing).
        // The bar can therefore still be on screen holding offsets into
        // text that no longer exists, and `replaceCharacters` on an
        // out-of-bounds range raises an uncatchable `NSRangeException`.
        let storageLength = (tv.attributedText.string as NSString).length
        let start = min(session.start, storageLength)
        let replaceRange = NSRange(
            location: start,
            length: min(1 + session.queryLength, storageLength - start)
        )
        if session.trigger == "#" {
            commitTag(candidate.title, in: replaceRange, of: tv)
            return
        }
        // `URL(string:)` only fails on a malformed string; the candidate
        // id is a UUID we just minted, so the primary path always works.
        // The fallback is paranoia — if it ever did fail we abort the
        // commit instead of force-unwrapping a second URL.
        guard let url = URL(string: "pinkha://leaf/\(candidate.id)") else {
            return
        }
        let m = NSMutableAttributedString(attributedString: tv.attributedText)
        let replacement = NSMutableAttributedString(
            string: candidate.title,
            attributes: [
                .font: parent.baseFont,
                .foregroundColor: UIColor.label,
                .link: url,
            ],
        )
        m.replaceCharacters(in: replaceRange, with: replacement)
        tv.textStorage.beginEditing()
        tv.textStorage.setAttributedString(m)
        tv.textStorage.endEditing()
        knownText = tv.text ?? ""
        let newCursor = replaceRange.location
            + (candidate.title as NSString).length
        tv.selectedRange = NSRange(location: newCursor, length: 0)
        save(spans(of: tv.attributedText))
        updateToolbar()
        endMentionSession()
        _ = tv.becomeFirstResponder()
    }

    /// The tag, and the blank that ends it: writing goes on after it.
    private func commitTag(_ name: String, in range: NSRange, of tv: UITextView) {
        var attrs = tv.typingAttributes
        attrs[.link] = nil
        tv.textStorage.replaceCharacters(in: range, with: NSAttributedString(string: "#\(name) ", attributes: attrs))
        tv.textStorage.decorateTags()
        knownText = tv.text ?? ""
        tv.selectedRange = NSRange(location: range.location + (name as NSString).length + 2, length: 0)
        tv.typingAttributes = attrs
        save(spans(of: tv.attributedText))
        endMentionSession()
        _ = tv.becomeFirstResponder()
    }

    /// Tears down the active session and hides the bar.
    func endMentionSession() {
        guard mentionSession != nil else { return }
        mentionSession = nil
        hideSuggestionBar()
    }

    /// Returns the URL when the block's spans collapse to a single
    /// external link — the plain text is exactly the URL and the
    /// `.link` style points to it. `nil` for anything else (mixed
    /// text + URL, `pinkha://` internal links, multiple links).
    /// Used by `textViewDidChange` to flip the block to a `.embed`
    /// card without an explicit user gesture.
    private func soleURLForAutoEmbed(in spans: [InlineTextFfi]) -> String? {
        // Reject `pinkha://` links — those are internal mentions and
        // should stay inline.
        let plain = spans.map(\.content).joined()
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard !plain.isEmpty, !spans.contains(where: \.isQuotedAddress),
              !plain.hasPrefix("pinkha://"),
              let parsed = URL(string: plain),
              parsed.scheme == "http" || parsed.scheme == "https",
              parsed.host?.isEmpty == false
        else { return nil }
        // Also require the URL to round-trip via `NSDataDetector` —
        // it's stricter than `URL(string:)` and matches our
        // `linkifyWordEndingAtCursor` heuristic, so the user only
        // ever sees an auto-embed when they typed something we
        // already styled as a hyperlink.
        let detector = try? NSDataDetector(
            types: NSTextCheckingResult.CheckingType.link.rawValue)
        let range = NSRange(plain.startIndex..<plain.endIndex, in: plain)
        guard let match = detector?.firstMatch(in: plain, range: range),
              match.range == range
        else { return nil }
        return parsed.absoluteString
    }

    /// Returns a URL if the candidate string is a real link.
    /// `NSDataDetector` is the same engine UIKit uses for Live Text
    /// and Mail's autolinking, so the heuristic matches user
    /// expectations for what "looks like a URL." A bare `foo.com`
    /// (no scheme) gets `https://` prepended when accepted.
    private func resolveURL(_ candidate: String) -> URL? {
        let trimmed = candidate.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let detector = try? NSDataDetector(
            types: NSTextCheckingResult.CheckingType.link.rawValue,
        )
        let range = NSRange(location: 0, length: (trimmed as NSString).length)
        guard let match = detector?.firstMatch(in: trimmed, range: range),
              match.range == range,
              let url = match.url
        else { return nil }
        return url
    }

    // ── Inline code ──────────────────────────────────────────────────────────

    /// Gives letters typed inside code or source text the mark of the run they
    /// are in: UIKit types with the run's font but drops custom attributes.
    /// Monospaced text pasted from another app becomes code the same way.
    private func markMonospacedRuns(in storage: NSTextStorage) {
        var unmarked: [NSRange] = []
        storage.enumerateAttributes(in: NSRange(location: 0, length: storage.length)) { attrs, range, _ in
            if attrs[.pinkhaCode] == nil, attributesAreCode(attrs, baseFont: parent.baseFont) {
                unmarked.append(range)
            }
        }
        for range in unmarked {
            let neighbour = range.location > 0 ? range.location - 1 : NSMaxRange(range)
            let isSource = neighbour < storage.length
                && storage.attribute(.pinkhaRaw, at: neighbour, effectiveRange: nil) != nil
            if isSource {
                storage.addAttribute(.pinkhaRaw, value: true, range: range)
            } else {
                storage.setAttributes(withCode(storage.attributes(at: range.location, effectiveRange: nil), on: true),
                                      range: range)
            }
        }
    }

    /// The same loss, inside the description of a picture: letters typed in
    /// the middle of it still belong to it.
    private func rejoinPictures(in storage: NSTextStorage) {
        var strays: [(range: NSRange, attributes: [NSAttributedString.Key: Any])] = []
        storage.enumerateAttribute(.pinkhaImage, in: NSRange(location: 0, length: storage.length)) { image, range, _ in
            guard image == nil, range.location > 0, NSMaxRange(range) < storage.length else { return }
            let before = storage.attributes(at: range.location - 1, effectiveRange: nil)
            let after = storage.attribute(.pinkhaImage, at: NSMaxRange(range), effectiveRange: nil) as? String
            // Typed text took the picture's link; other text between two
            // copies of one picture did not.
            let link = storage.attribute(.link, at: range.location, effectiveRange: nil) as? URL
            if let picture = before[.pinkhaImage] as? String, picture == after, link != nil {
                strays.append((range, before))
            }
        }
        for stray in strays { storage.setAttributes(stray.attributes, range: stray.range) }
    }

    /// Turns what `)` has just closed, `[text](url)` or `![text](url)`, into a
    /// link or a picture. Same undo as inline code.
    private func convertTypedLink(_ tv: UITextView, previousText: String) -> Bool {
        guard let settle = parent.onSettleTyping, tv.markedTextRange == nil,
              let typed = typedMarkdownLink(previous: previousText, current: tv.text ?? "",
                                            caret: tv.selectedRange.location) else { return false }
        settle(spans(of: tv.attributedText))
        let label = tv.attributedText.attributedSubstring(from: typed.label)
        let styled = attributedToSpans(label, police: parent.baseFont).map {
            InlineTextFfi(content: $0.content, styles: $0.styles + [typed.isImage ? .image(typed.url) : .link(typed.url)])
        }
        let outside = tv.typingAttributes
        let replacement = spansToAttributed(styled, police: parent.baseFont, blockColor: parent.blockColor,
                                            themeForeground: parent.themeForegroundColor)
        tv.textStorage.replaceCharacters(in: typed.whole, with: replacement)
        knownText = tv.text ?? ""
        tv.selectedRange = NSRange(location: typed.whole.location + replacement.length, length: 0)
        tv.typingAttributes = outside
        return true
    }

    /// Turns `[^1]`, its bracket just typed, into the mark of a footnote.
    private func convertTypedFootnoteMark(_ tv: UITextView, previousText: String) -> Bool {
        guard let settle = parent.onSettleTyping, let onMark = parent.onTypeFootnoteMark, tv.markedTextRange == nil,
              let typed = typedFootnoteMark(previous: previousText, current: tv.text ?? "",
                                            caret: tv.selectedRange.location) else { return false }
        settle(spans(of: tv.attributedText))
        let foreground = parent.blockColor.map(uiColorFromName) ?? parent.themeForegroundColor ?? .label
        let mark = NSAttributedString(string: typed.label, attributes: footnoteMarkAttributes(
            typed.label, base: parent.baseFont, foreground: foreground))
        let outside = tv.typingAttributes
        tv.textStorage.replaceCharacters(in: typed.whole, with: mark)
        knownText = tv.text ?? ""
        tv.selectedRange = NSRange(location: typed.whole.location + mark.length, length: 0)
        tv.typingAttributes = outside
        onMark(typed.label)
        return true
    }

    /// Turns `` `text` `` into inline code when its closing backtick has just
    /// been typed. Undo first gives the backticks back. Typing goes on outside
    /// the code. Returns whether it did.
    private func convertTypedInlineCode(_ tv: UITextView, previousText: String) -> Bool {
        guard let settle = parent.onSettleTyping, tv.markedTextRange == nil,
              let fenced = typedInlineCodeRange(previous: previousText, current: tv.text ?? "",
                                                caret: tv.selectedRange.location) else { return false }
        let content = NSRange(location: fenced.location + 1, length: fenced.length - 2)
        let code = NSMutableAttributedString(attributedString: tv.attributedText.attributedSubstring(from: content))
        let isSource = entireRange(in: code, range: NSRange(location: 0, length: code.length)) { $0[.pinkhaRaw] != nil }
        guard !isSource else { return false }
        settle(spans(of: tv.attributedText))
        code.enumerateAttributes(in: NSRange(location: 0, length: code.length)) { attrs, range, _ in
            code.setAttributes(withCode(attrs, on: true), range: range)
        }
        let outside = withCode(tv.typingAttributes, on: false)
        tv.textStorage.replaceCharacters(in: fenced, with: code)
        knownText = tv.text ?? ""
        tv.selectedRange = NSRange(location: fenced.location + code.length, length: 0)
        // After the selection: moving it makes UIKit adopt the style before
        // the caret, and the next letter would be code too.
        tv.typingAttributes = outside
        return true
    }

    /// Turns `==text==`, or `==🟢text==`, into a highlight when its last sign
    /// has been typed. Same undo as inline code.
    private func convertTypedHighlight(_ tv: UITextView, previousText: String) -> Bool {
        guard let settle = parent.onSettleTyping, tv.markedTextRange == nil,
              let typed = typedHighlight(previous: previousText, current: tv.text ?? "",
                                         caret: tv.selectedRange.location) else { return false }
        settle(spans(of: tv.attributedText))
        let text = NSMutableAttributedString(attributedString: tv.attributedText.attributedSubstring(from: typed.content))
        text.enumerateAttributes(in: NSRange(location: 0, length: text.length)) { attrs, range, _ in
            text.setAttributes(withHighlight(attrs, typed.color), range: range)
        }
        let outside = withHighlight(tv.typingAttributes, nil)
        tv.textStorage.replaceCharacters(in: typed.whole, with: text)
        knownText = tv.text ?? ""
        tv.selectedRange = NSRange(location: typed.whole.location + text.length, length: 0)
        tv.typingAttributes = outside
        return true
    }

    // ── Save ──────────────────────────────────────────────────────────────────

    /// The text view's content as the model stores it.
    func spans(of text: NSAttributedString) -> [InlineTextFfi] {
        guard parent.isCode else { return attributedToSpans(text, police: parent.baseFont) }
        // A code block has no styles, whatever was pasted in it.
        return text.string.isEmpty ? [] : [InlineTextFfi(content: text.string, styles: [])]
    }

    func save(_ spans: [InlineTextFfi]) {
        storedSpans = spans
        // When `onSaveSpans` is wired (block editors), prefer the ID-safe
        // callback path: the VM looks up the block by ID, updates its `spans`,
        // and the observation re-renders the editor. Writing
        // `parent.spans = spans` directly would crash with "Index out of
        // range" after a structural mutation (indent/outdent/delete) because
        // the binding still points at a stale array index — `textViewDidEndEditing`
        // can fire AFTER the array has shrunk.
        //
        // When `onSaveSpans` is nil (title editor, anything bound to a
        // non-array @State), the binding write is the only way for the parent
        // to learn about the new spans.
        if let onSaveSpans = parent.onSaveSpans {
            onSaveSpans(spans)
        } else {
            parent.spans = spans
            parent.onSave?()
        }
    }
}
