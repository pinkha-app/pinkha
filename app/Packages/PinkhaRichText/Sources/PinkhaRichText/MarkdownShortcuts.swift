import Foundation
import PinkhaFFI

// ── Markdown shortcuts ────────────────────────────────────────────────────────

/// Every shortcut that opens a block, longest first where one starts another
/// (`### ` before `# `). README and CLAUDE.md list the same ones.
private let prefixShortcuts: [(prefix: String, build: @Sendable ([InlineTextFfi]) -> BlockContentFfi)] = [
    ("###### ", { .heading(level: 6, text: $0) }),
    ("##### ", { .heading(level: 5, text: $0) }),
    ("#### ", { .heading(level: 4, text: $0) }),
    ("### ", { .heading(level: 3, text: $0) }),
    ("## ",  { .heading(level: 2, text: $0) }),
    ("# ",   { .heading(level: 1, text: $0) }),
    ("> ",   { .quote(icon: "", text: $0) }),
    ("!! ",  { .quote(icon: "💡", text: $0) }),
    ("[ ] ", { .todo(done: false, text: $0) }),
    ("[] ",  { .todo(done: false, text: $0) }),
    ("- ",   { .bulletedListItem($0) }),
    ("* ",   { .bulletedListItem($0) }),
    // Only 1: the number shown is the item's place in its list, so "3. "
    // could turn into "1." under the user's eyes.
    ("1. ",  { .numberedListItem($0) }),
    ("1) ",  { .numberedListItem($0) }),
    ("```",  { .code(language: "", text: $0.map(\.content).joined()) }),
]

private let dividerShortcut = "---"
private let formulaShortcut = "$$"

/// Three hyphens and nothing else, as typed or as iOS smart punctuation
/// rewrites them while they are typed: `--` becomes `—` before the third.
private func isDividerShortcut(_ text: String) -> Bool {
    let hyphensPerDash: [Character: Int] = ["-": 1, "–": 2, "—": 2]
    guard text.count <= dividerShortcut.count else { return false }
    var hyphens = 0
    for character in text {
        guard let count = hyphensPerDash[character] else { return false }
        hyphens += count
    }
    return hyphens == dividerShortcut.count
}

/// The shortcut `text` starts with. A no-break space counts as a space: some
/// keyboards insert one after punctuation.
private func shortcutPrefix(of text: String) -> String? {
    if isDividerShortcut(text) { return dividerShortcut }
    if text == formulaShortcut { return formulaShortcut }
    let longest = 7
    let head = String(text.prefix(longest).map { "\u{00A0}\u{202F}".contains($0) ? " " : $0 })
    return prefixShortcuts.first { head.hasPrefix($0.prefix) }?.prefix
}

/// Where `` `text` `` sits when going from `previous` to `current` typed its
/// closing backtick, backticks included (UTF-16). `nil` for anything else:
/// a paste, an empty pair, a run of several backticks, a pair across lines.
func typedInlineCodeRange(previous: String, current: String, caret: Int) -> NSRange? {
    let text = current as NSString
    let backtick: unichar = 0x60, newline: unichar = 0x0A
    let close = caret - 1
    guard close >= 2, close < text.length, text.character(at: close) == backtick,
          text.replacingCharacters(in: NSRange(location: close, length: 1), with: "") == previous
    else { return nil }
    var open = close - 1
    while open >= 0, text.character(at: open) != backtick {
        if text.character(at: open) == newline { return nil }
        open -= 1
    }
    guard open >= 0, open == 0 || text.character(at: open - 1) != backtick else { return nil }
    let content = text.substring(with: NSRange(location: open + 1, length: close - open - 1))
    guard !content.allSatisfy(\.isWhitespace) else { return nil }
    return NSRange(location: open, length: close - open + 1)
}

/// The highlight that going from `previous` to `current` closed by typing its
/// last `=`.
func typedHighlight(
    previous: String, current: String, caret: Int
) -> (whole: NSRange, content: NSRange, color: HighlightColor)? {
    let text = current as NSString
    let close = caret - 1
    guard close > 3, close < text.length, text.character(at: close) == 0x3D,
          text.replacingCharacters(in: NSRange(location: close, length: 1), with: "") == previous,
          let pattern = try? NSRegularExpression(pattern: #"(?<!=)==([^\s=](?:[^=\n]*[^\s=])?)==$"#),
          let match = pattern.firstMatch(in: text.substring(to: caret), range: NSRange(location: 0, length: caret))
    else { return nil }
    let content = match.range(at: 1)
    let words = text.substring(with: content)
    guard let first = words.first, words.count > 1, let color = HighlightColor(emoji: first) else {
        return (match.range, content, .usual)
    }
    let skipped = String(first).utf16.count
    let rest = NSRange(location: content.location + skipped, length: content.length - skipped)
    return (match.range, rest, color)
}

/// The formula that going from `previous` to `current` closed by typing its
/// last `$`. The rule of the files (`inline_parse.rs`): no blank inside
/// either dollar, and no digit after, so that `$5 and $10` stays money.
func typedFormula(previous: String, current: String, caret: Int) -> (whole: NSRange, tex: String)? {
    let text = current as NSString
    let close = caret - 1
    guard close > 1, close < text.length, text.character(at: close) == 0x24,
          text.replacingCharacters(in: NSRange(location: close, length: 1), with: "") == previous,
          caret == text.length || !(0x30...0x39).contains(text.character(at: caret)),
          let pattern = try? NSRegularExpression(
            pattern: #"(?<![\\$])(\$\$?)(?!\s)((?:\\.|[^\\$\n\x{FFFC}])+)(?<!\s)\1$"#),
          let match = pattern.firstMatch(in: text.substring(to: caret), range: NSRange(location: 0, length: caret))
    else { return nil }
    return (match.range, text.substring(with: match.range(at: 2)))
}

/// The mark `[^label]` that going from `previous` to `current` closed by
/// typing `]`.
func typedFootnoteMark(previous: String, current: String, caret: Int) -> (whole: NSRange, label: String)? {
    let text = current as NSString
    let close = caret - 1
    guard close > 2, close < text.length, text.character(at: close) == 0x5D,
          text.replacingCharacters(in: NSRange(location: close, length: 1), with: "") == previous,
          let pattern = try? NSRegularExpression(pattern: #"\[\^([^\s\[\]]+)\]$"#),
          let match = pattern.firstMatch(in: text.substring(to: caret), range: NSRange(location: 0, length: caret))
    else { return nil }
    return (match.range, text.substring(with: match.range(at: 1)))
}

/// `[text](url)` or `![text](url)`, as typed (UTF-16 ranges).
struct TypedMarkdownLink: Equatable {
    let whole: NSRange
    let label: NSRange
    let url: String
    let isImage: Bool
}

/// The link or picture going from `previous` to `current` closed by typing
/// `)`. The label is not empty and holds no bracket, the address no blank:
/// anything richer is pasted, not typed.
func typedMarkdownLink(previous: String, current: String, caret: Int) -> TypedMarkdownLink? {
    let text = current as NSString
    let close = caret - 1
    guard close > 3, close < text.length, text.character(at: close) == 0x29,
          text.replacingCharacters(in: NSRange(location: close, length: 1), with: "") == previous,
          let pattern = try? NSRegularExpression(pattern: #"(!?)\[([^\[\]\n]+)\]\(([^\s()]+)\)$"#),
          let match = pattern.firstMatch(in: text.substring(to: caret), range: NSRange(location: 0, length: caret)),
          let url = URL(string: text.substring(with: match.range(at: 3)))
    else { return nil }
    return TypedMarkdownLink(whole: match.range, label: match.range(at: 2),
                             url: url.absoluteString, isImage: match.range(at: 1).length > 0)
}

public extension InlineTextFfi {
    /// An address shown as code, or that is a picture's: never a page to embed.
    var isQuotedAddress: Bool {
        styles.contains { style in
            switch style {
            case .code, .image: return true
            default:            return false
            }
        }
    }
}

/// Converts a markdown shortcut found at the START of `text` into its
/// `BlockContentFfi` equivalent. Whatever follows the prefix is kept, with its
/// inline styles, so `# **Hello**` becomes an H1 with the bold preserved.
///
/// `---` and `$$` are the exceptions: they only match as the whole text, and
/// produce a `.divider` and an empty `.math`.
///
/// Pure function — independently testable without a UI layer.
public func markdownShortcut(for text: String, spans: [InlineTextFfi]) -> BlockContentFfi? {
    guard let prefix = shortcutPrefix(of: text) else { return nil }
    if prefix == formulaShortcut { return .math(tex: "") }
    guard let shortcut = prefixShortcuts.first(where: { $0.prefix == prefix }) else { return .divider }
    return shortcut.build(stripLeadingChars(prefix.count, from: spans))
}

/// Same, for unstyled text.
public func markdownShortcut(for text: String) -> BlockContentFfi? {
    markdownShortcut(for: text, spans: [InlineTextFfi(content: text, styles: [])])
}

/// A shortcut the last edit has just completed.
public struct TypedMarkdownShortcut {
    public let content: BlockContentFfi
    /// Characters the conversion removes from the start of the block. All of
    /// them are in the BMP, so this is a UTF-16 length too.
    public let prefixLength: Int
    /// The block as the user typed it, given back by undo.
    public let typed: [InlineTextFfi]
}

/// The shortcut completed by going from `previous` to `current`.
///
/// `nil` when `previous` already started with the same one: undoing a
/// conversion gives the literal characters back, and the next letter typed
/// after them must not convert the block again.
public func typedMarkdownShortcut(from previous: String, to current: String,
                                  spans: [InlineTextFfi]) -> TypedMarkdownShortcut? {
    if let callout = typedCallout(in: current), typedCallout(in: previous) == nil {
        return TypedMarkdownShortcut(
            content: .callout(kind: callout.kind, title: stripLeadingChars(callout.length, from: spans),
                              fold: callout.fold),
            prefixLength: callout.length, typed: spans)
    }
    guard let prefix = shortcutPrefix(of: current),
          prefix != shortcutPrefix(of: previous),
          let content = markdownShortcut(for: current, spans: spans) else { return nil }
    let isDivider = prefix == dividerShortcut
    return TypedMarkdownShortcut(
        content: content,
        prefixLength: isDivider ? current.count : prefix.count,
        typed: isDivider ? [InlineTextFfi(content: dividerShortcut, styles: [])] : spans)
}

/// `[!warning] ` at the start of a text, `+` or `-` before the blank when the
/// callout folds: as it follows `> ` in a file, and alone too.
private func typedCallout(in text: String) -> (kind: String, fold: CalloutFoldFfi, length: Int)? {
    guard let match = text.firstMatch(of: /^\[!([^\]\s]+)\]([+-]?)[ \u{A0}\u{202F}]/) else { return nil }
    let fold: CalloutFoldFfi = switch match.2 {
    case "+": .open
    case "-": .closed
    default:  .fixed
    }
    return (String(match.1), fold, match.0.count)
}

/// Drops the first `count` characters from a span sequence while
/// preserving the styles of any partially-cut span. Unicode-safe
/// (uses `String.Index` arithmetic, not byte offsets).
public func stripLeadingChars(_ count: Int,
                       from spans: [InlineTextFfi]) -> [InlineTextFfi] {
    var remaining = count
    var result: [InlineTextFfi] = []
    for span in spans {
        if remaining <= 0 {
            result.append(span)
            continue
        }
        let spanLen = span.content.count
        if spanLen <= remaining {
            remaining -= spanLen
            continue
        }
        let cutIdx = span.content.index(span.content.startIndex, offsetBy: remaining)
        let rest = String(span.content[cutIdx...])
        result.append(InlineTextFfi(content: rest, styles: span.styles))
        remaining = 0
    }
    return result
}
