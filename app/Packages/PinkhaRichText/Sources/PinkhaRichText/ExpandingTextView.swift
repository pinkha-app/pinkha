import UIKit
import PinkhaFFI

// ── Menu button with present/close hooks ──────────────────────────────────────

/// `UIButton` subclass that intercepts `contextMenuInteraction(_:willEndFor:)` on
/// the internal `UIContextMenuInteraction` installed by `showsMenuAsPrimaryAction = true`.
/// Lets us know when the menu closes — including when dismissed by tapping outside —
/// a case where `textViewDidChangeSelection` does not fire.
final class MenuButton: UIButton {
    var onMenuWillEnd: (() -> Void)?

    public override func contextMenuInteraction(
        _ interaction: UIContextMenuInteraction,
        willEndFor configuration: UIContextMenuConfiguration,
        animator: (any UIContextMenuInteractionAnimating)?
    ) {
        super.contextMenuInteraction(interaction, willEndFor: configuration, animator: animator)
        onMenuWillEnd?()
    }
}

// ── Auto-expanding UITextView ─────────────────────────────────────────────────

/// `UITextView` subclass that resizes vertically and intercepts hardware keyboard shortcuts
/// for Shift+Enter, bold/italic/underline toggles, and inter-block navigation.
public final class ExpandingTextView: UITextView {
    /// Built when the keyboard asks for it: a leaf being read has hundreds of
    /// these views, and none needs the glass and the menus of the bar.
    var makeKeyboardBar: (() -> UIView?)?
    private var keyboardBar: UIView?

    public override var inputAccessoryView: UIView? {
        get {
            if keyboardBar == nil, isEditable, window != nil { keyboardBar = makeKeyboardBar?() }
            return keyboardBar
        }
        set { keyboardBar = newValue }
    }

    var onShiftEnter: (() -> Void)?
    var onToggleBold: (() -> Void)?
    var onToggleItalic: (() -> Void)?
    var onToggleUnderline: (() -> Void)?
    var onNavigatePrevious: (() -> Void)?
    var onNavigateNext: (() -> Void)?
    var onStopNavigationRepeat: (() -> Void)?
    /// Offered every key first; `true` when an open menu took it.
    var onMenuKey: ((UIKeyboardHIDUsage) -> Bool)?

    public override var keyCommands: [UIKeyCommand]? {
        let cmd = UIKeyCommand(input: "\r", modifierFlags: .shift, action: #selector(handleShiftEnter))
        // Target is iOS 26, so the iOS 15+ availability guard around
        // `wantsPriorityOverSystemBehavior` is dead code — set it directly.
        cmd.wantsPriorityOverSystemBehavior = true
        return [cmd]
    }

    /// Offered a pasted text first; `true` when it was taken.
    var onPasteText: ((String) -> Bool)?
    /// The Tab key; `true` when it means something here.
    var onTab: (() -> Bool)?

    /// The runs of a copied text, and what takes them back.
    var runsToCopy: ((NSAttributedString) -> [InlineTextFfi])?
    var onPasteRuns: (([InlineTextFfi]) -> Bool)?

    public override func copy(_ sender: Any?) {
        if !copyFormulas() { super.copy(sender) }
    }

    public override func cut(_ sender: Any?) {
        guard copyFormulas(), let selection = selectedTextRange else { return super.cut(sender) }
        replace(selection, withText: "")
    }

    /// A selection with formulas: their source for other apps, the runs for
    /// this one. UIKit would copy pictures. `false` when it holds none.
    private func copyFormulas() -> Bool {
        let selected = attributedText.attributedSubstring(from: selectedRange)
        let source = selected.sourceText
        guard source != selected.string, let runs = runsToCopy?(selected) else { return false }
        return RunsPasteboard.copy(runs, source: source)
    }

    /// VoiceOver reads the formulas in words, and says what is an aside.
    public override var accessibilityValue: String? {
        get {
            guard let text = attributedText, let runsToCopy else { return super.accessibilityValue }
            let spoken = spokenText(runsToCopy(text))
            return spoken == text.string ? super.accessibilityValue : spoken
        }
        set { super.accessibilityValue = newValue }
    }

    /// Offered the pasteboard before any text in it; `true` when it was taken.
    var onPasteBlocks: ((UIPasteboard) -> Bool)?
    /// Whether `onPasteBlocks` means something here.
    var takesBlocks: () -> Bool = { false }

    /// UIKit offers Paste for text alone.
    public override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(paste(_:)), isEditable, takesBlocks(), BlocksPasteboard.holdsBlocksOrFile() {
            return true
        }
        return super.canPerformAction(action, withSender: sender)
    }

    public override func paste(_ sender: Any?) {
        if onPasteBlocks?(.general) == true { return }
        if let data = UIPasteboard.general.data(forPasteboardType: RunsPasteboard.type),
           let runs = try? JSONDecoder().decode([InlineTextFfi].self, from: data),
           onPasteRuns?(runs) == true { return }
        // Over a selection, a paste replaces words: it stays in the line.
        if selectedRange.length == 0, let onPasteText,
           let text = UIPasteboard.general.string, onPasteText(text) { return }
        super.paste(sender)
    }

    /// Run once, when the view first reaches the screen.
    var onEnterWindow: (() -> Void)?

    public override func didMoveToWindow() {
        super.didMoveToWindow()
        guard window != nil, let action = onEnterWindow else { return }
        onEnterWindow = nil
        action()
    }

    /// Nothing typed or pasted is rewritten: a curly quote or a corrected
    /// word breaks code.
    func takeTextLiterally() {
        allowsEditingTextAttributes = false
        autocorrectionType = .no
        autocapitalizationType = .none
        spellCheckingType = .no
        smartQuotesType = .no
        smartDashesType = .no
        smartInsertDeleteType = .no
    }

    @objc private func handleShiftEnter() { onShiftEnter?() }

    public override func toggleBoldface(_ sender: Any?) { onToggleBold?() }
    public override func toggleItalics(_ sender: Any?) { onToggleItalic?() }
    public override func toggleUnderline(_ sender: Any?) { onToggleUnderline?() }

    public override var intrinsicContentSize: CGSize {
        let w = bounds.width > 0 ? bounds.width : (window?.screen.bounds.width ?? 390)
        let h = sizeThatFits(CGSize(width: w, height: .greatestFiniteMagnitude)).height
        return CGSize(width: UIView.noIntrinsicMetric, height: max(h, font?.lineHeight ?? 20))
    }

    public override func layoutSubviews() {
        super.layoutSubviews()
        invalidateIntrinsicContentSize()
    }

    public override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let unhandled = handleArrows(presses)
        if !unhandled.isEmpty { super.pressesBegan(unhandled, with: event) }
    }

    public override func pressesChanged(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let unhandled = handleArrows(presses)
        if !unhandled.isEmpty { super.pressesChanged(unhandled, with: event) }
    }

    /// Handles arrow keys for inter-block navigation. Returns unhandled presses.
    @discardableResult
    private func handleArrows(_ presses: Set<UIPress>) -> Set<UIPress> {
        var unhandled = Set<UIPress>()
        for press in presses {
            guard let key = press.key else { unhandled.insert(press); continue }
            if onMenuKey?(key.keyCode) == true { continue }
            switch key.keyCode {
            case .keyboardTab where key.modifierFlags.isEmpty && onTab?() == true:
                break
            case .keyboardLeftArrow where selectedRange.location == 0 && selectedRange.length == 0:
                onNavigatePrevious?()
            case .keyboardRightArrow where selectedRange.location == (text as NSString).length && selectedRange.length == 0:
                onNavigateNext?()
            case .keyboardUpArrow where isOnFirstLine():
                onNavigatePrevious?()
            case .keyboardDownArrow where isOnLastLine():
                onNavigateNext?()
            default:
                unhandled.insert(press)
            }
        }
        return unhandled
    }

    public override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        for press in presses {
            switch press.key?.keyCode {
            case .keyboardLeftArrow, .keyboardRightArrow, .keyboardUpArrow, .keyboardDownArrow:
                onStopNavigationRepeat?()
            default: break
            }
        }
        super.pressesEnded(presses, with: event)
    }

    /// Returns `true` if the cursor is on the first visual line of the text view.
    private func isOnFirstLine() -> Bool {
        guard !text.isEmpty, let pos = selectedTextRange?.start else { return true }
        let caret = caretRect(for: pos)
        let first = caretRect(for: beginningOfDocument)
        return abs(caret.minY - first.minY) < 2
    }

    /// Returns `true` if the cursor is on the last visual line of the text view.
    private func isOnLastLine() -> Bool {
        guard !text.isEmpty, let pos = selectedTextRange?.start else { return true }
        let caret = caretRect(for: pos)
        let last  = caretRect(for: endOfDocument)
        return abs(caret.minY - last.minY) < 2
    }
}

/// Styled text on the pasteboard: the runs for this app, their source for the
/// others.
public enum RunsPasteboard {
    static let type = "com.gloiiire.pinkha.runs"

    @discardableResult
    public static func copy(_ runs: [InlineTextFfi], source: String, to pasteboard: UIPasteboard = .general) -> Bool {
        guard let data = try? JSONEncoder().encode(runs) else { return false }
        let copied = NSItemProvider(object: source as NSString)
        copied.registerDataRepresentation(forTypeIdentifier: type, visibility: .ownProcess) { take in
            take(data, nil)
            return nil
        }
        pasteboard.itemProviders = [copied]
        return true
    }
}
