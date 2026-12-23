import UIKit
import PinkhaCore
import PinkhaFFI

// ── Extension Slash ───────────────────────────────────────────────────────────

/// A `/` command being typed. `matches` is empty while nothing answers to the
/// query: the bar is then hidden, and deleting a letter can bring it back.
struct SlashSession {
    let start: Int
    var queryLength = 0
    var matches: [SlashCommand]
    var highlighted = 0

    var isOpen: Bool { !matches.isEmpty }
}

extension RichTextEditorCoordinator {

    /// Opens, filters or closes the menu after an edit.
    func updateSlashMenu(in tv: UITextView, previousText: String) {
        guard !parent.slashCommands.isEmpty, tv.markedTextRange == nil else { return }
        let text = tv.text ?? ""
        let caret = tv.selectedRange.location

        let start: Int
        if let session = slashSession {
            start = session.start
        } else if slashOpensMenu(previous: previousText, text: text, caret: caret) {
            start = caret - 1
        } else {
            return
        }
        guard let query = slashQuery(in: text, start: start, caret: caret) else {
            endSlashSession()
            return
        }
        let matches = matchingSlashCommands(parent.slashCommands, query: query)
        // A space belongs to a name ("to do") only while a name matches.
        if matches.isEmpty, query.contains(" ") {
            endSlashSession()
            return
        }
        let session = SlashSession(start: start, queryLength: (query as NSString).length, matches: matches)
        slashSession = session
        showSlashMatches(session)
    }

    /// The keys that drive the open menu instead of the text: Return picks,
    /// Tab moves on. Also refuses an autocorrection of the query that would
    /// name nothing ("cita" → "cité"). `true` when the edit is consumed.
    func slashMenuConsumes(_ text: String, replacing range: NSRange) -> Bool {
        guard let session = slashSession, session.isOpen else { return false }
        switch text {
        case "\n" where !shiftEnterTyped:
            commitSlashCommand(at: session.highlighted)
            return true
        case "\t":
            moveSlashHighlight(by: 1)
            return true
        default:
            let queryStart = session.start + 1
            guard range.length > 0, (text as NSString).length > 1,
                  range.location >= queryStart,
                  NSMaxRange(range) <= queryStart + session.queryLength else { return false }
            return matchingSlashCommands(parent.slashCommands, query: text).isEmpty
        }
    }

    /// Hardware keys. `true` when the menu took the key.
    func slashMenuHandles(_ key: UIKeyboardHIDUsage) -> Bool {
        guard slashSession?.isOpen == true else { return false }
        switch key {
        case .keyboardRightArrow, .keyboardDownArrow: moveSlashHighlight(by: 1)
        case .keyboardLeftArrow, .keyboardUpArrow:    moveSlashHighlight(by: -1)
        case .keyboardEscape:                         endSlashSession()
        default:                                      return false
        }
        return true
    }

    /// Closes the menu when the caret leaves the token without an edit. During
    /// an edit UIKit moves the caret first: `textViewDidChange` decides then.
    func closeSlashMenuIfCaretLeft(_ tv: UITextView) {
        guard let session = slashSession, tv.text == knownText else { return }
        let end = session.start + 1 + session.queryLength
        if tv.selectedRange != NSRange(location: end, length: 0) { endSlashSession() }
    }

    func endSlashSession() {
        guard slashSession != nil else { return }
        slashSession = nil
        hideSuggestionBar()
    }

    private func moveSlashHighlight(by step: Int) {
        guard var session = slashSession, session.isOpen else { return }
        let count = session.matches.count
        session.highlighted = (session.highlighted + step + count) % count
        slashSession = session
        showSlashMatches(session)
    }

    private func showSlashMatches(_ session: SlashSession) {
        guard session.isOpen else {
            hideSuggestionBar()
            return
        }
        showSuggestionBar(
            session.matches.map { .init(title: $0.title, symbol: $0.symbol) },
            highlighted: session.highlighted,
            onPick: { [weak self] in self?.commitSlashCommand(at: $0) },
            onDismiss: { [weak self] in self?.endSlashSession() })
    }

    private func commitSlashCommand(at index: Int) {
        guard let tv, let session = slashSession, session.matches.indices.contains(index) else { return }
        let text = tv.text ?? ""
        let caret = tv.selectedRange.location
        // The text may have been replaced under the open menu (an undo).
        guard slashQuery(in: text, start: session.start, caret: caret) != nil else {
            endSlashSession()
            return
        }
        Haptic.tap()
        let typed = attributedToSpans(tv.attributedText, police: parent.baseFont)
        let token = slashTokenRange(in: text, start: session.start, caret: caret)
        endSlashSession()
        removeTypedCharacters(token, from: tv, caret: token.location)
        parent.onSlashCommand?(SlashPick(
            command: session.matches[index],
            typed: typed,
            remaining: attributedToSpans(tv.attributedText, police: parent.baseFont),
            caret: token.location))
    }

    /// Takes the characters a conversion consumed out of the text view itself.
    /// The model is converted right after; a text view still showing them would
    /// save them back over the converted block when it loses focus.
    func removeTypedCharacters(_ range: NSRange, from tv: UITextView, caret: Int) {
        tv.textStorage.replaceCharacters(in: range, with: "")
        knownText = tv.text ?? ""
        storedSpans = attributedToSpans(tv.attributedText, police: parent.baseFont)
        tv.selectedRange = NSRange(location: min(caret, tv.textStorage.length), length: 0)
        tv.invalidateIntrinsicContentSize()
    }
}
