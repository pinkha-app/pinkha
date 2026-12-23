import Foundation
import PinkhaFFI

// ── Slash menu: what `/` opens, filters and removes ──────────────────────────
//
// Pure rules, tested without a text view. The coordinator applies them
// (`RichTextEditorCoordinator+Slash.swift`), the leaf supplies the entries.

/// One entry of the menu `/` opens.
public struct SlashCommand: Equatable, Sendable {
    public let id: String
    /// Shown on the chip, already localised.
    public let title: String
    public let symbol: String
    /// Names the entry answers to, whatever the app's language.
    public let keywords: [String]

    public init(id: String, title: String, symbol: String, keywords: [String]) {
        self.id = id
        self.title = title
        self.symbol = symbol
        self.keywords = keywords
    }
}

/// A chosen entry and the block's text around it.
public struct SlashPick {
    public let command: SlashCommand
    /// The block with its `/query`, given back by undo.
    public let typed: [InlineTextFfi]
    /// The block without it.
    public let remaining: [InlineTextFfi]
    /// Where the caret goes in `remaining` (UTF-16).
    public let caret: Int
}

/// Whether the edit that led to `text` typed a `/` that opens the menu: at the
/// start of the block or after a space. Never inside a word or a URL.
func slashOpensMenu(previous: String, text: String, caret: Int) -> Bool {
    let now = text as NSString
    guard now.length == (previous as NSString).length + 1,
          caret > 0, caret <= now.length,
          now.substring(with: NSRange(location: caret - 1, length: 1)) == "/" else { return false }
    return caret == 1 || isBlank(now, at: caret - 2)
}

/// What is typed between the `/` at `start` and the caret. `nil` once the
/// caret has left the token, the `/` is gone, or a space directly follows it.
func slashQuery(in text: String, start: Int, caret: Int) -> String? {
    let ns = text as NSString
    guard caret > start, caret <= ns.length,
          ns.substring(with: NSRange(location: start, length: 1)) == "/" else { return nil }
    let query = ns.substring(with: NSRange(location: start + 1, length: caret - start - 1))
    guard query.first?.isWhitespace != true, !query.contains(where: \.isNewline) else { return nil }
    return query
}

/// What choosing an entry removes: the `/query`, and the space before it when
/// nothing would be left for that space to separate.
func slashTokenRange(in text: String, start: Int, caret: Int) -> NSRange {
    let ns = text as NSString
    let endsAWord = caret == ns.length || isBlank(ns, at: caret)
    let from = start > 0 && endsAWord && isBlank(ns, at: start - 1) ? start - 1 : start
    return NSRange(location: from, length: caret - from)
}

private func isBlank(_ text: NSString, at index: Int) -> Bool {
    text.substring(with: NSRange(location: index, length: 1))
        .rangeOfCharacter(from: .whitespacesAndNewlines) != nil
}

/// The entries `query` names, best first: those with a name starting with it,
/// then those with a later word starting with it ("puces" → « Liste à puces »).
/// Case, accents, spaces and hyphens do not count.
func matchingSlashCommands(_ commands: [SlashCommand], query: String) -> [SlashCommand] {
    let wanted = words(of: query).joined()
    guard !wanted.isEmpty else { return query.isEmpty ? commands : [] }
    var byStart: [SlashCommand] = []
    var byWord: [SlashCommand] = []
    for command in commands {
        let names = ([command.title] + command.keywords).map(words(of:))
        if names.contains(where: { $0.joined().hasPrefix(wanted) }) {
            byStart.append(command)
        } else if names.contains(where: { name in
            name.indices.contains { name[$0...].joined().hasPrefix(wanted) }
        }) {
            byWord.append(command)
        }
    }
    return byStart + byWord
}

private func words(of name: String) -> [String] {
    name.folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: nil)
        .split { !$0.isLetter && !$0.isNumber }
        .map(String.init)
}
