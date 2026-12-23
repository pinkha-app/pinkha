import UIKit
import SwiftUI
import PinkhaFFI

/// Text that is beside the text: a comment, which only the editor shows, or a
/// note, which a reader gets at the bottom of the page.
enum Aside: CaseIterable {
    case comment, note

    static func of(_ attrs: [NSAttributedString.Key: Any]) -> Aside? {
        if attrs[.underlineStyle] as? Int == commentUnderline { return .comment }
        return attrs[.pinkhaNote] != nil || attrs[.backgroundColor] as? UIColor == noteBand ? .note : nil
    }

    /// The mark of a comment: UIKit keeps it on what is typed next, and drops
    /// attributes of our own.
    static let commentUnderline = NSUnderlineStyle.single.rawValue | NSUnderlineStyle.patternDash.rawValue

    /// How strong the ink of a comment is, against the text's. Dimmed enough
    /// to be told apart, and still far above the least a text needs
    /// (`AsideTests` holds it to 4.5 on every theme).
    static let commentStrength: CGFloat = 0.75

    /// Behind a note. Marks the run too, as a highlight's band does.
    static let noteBand = UIColor { UIColor(white: $0.userInterfaceStyle == .dark ? 1 : 0, alpha: 0.22) }

    /// The attributes of a comment, which has no style of its own.
    static func comment(_ attrs: [NSAttributedString.Key: Any], font: UIFont, ink: UIColor) -> [NSAttributedString.Key: Any] {
        var changed = plain(attrs, font: font, ink: ink)
        changed[.foregroundColor] = ink.withAlphaComponent(commentStrength)
        changed[.underlineStyle] = commentUnderline
        return changed
    }

    /// The same run without any style; what the block gives all of its text
    /// (spacing, direction) stays.
    static func plain(_ attrs: [NSAttributedString.Key: Any], font: UIFont, ink: UIColor) -> [NSAttributedString.Key: Any] {
        var changed = attrs
        let styles: [NSAttributedString.Key] = [
            .pinkhaBold, .pinkhaItalic, .pinkhaObliqueness, .pinkhaColor, .pinkhaCode, .pinkhaRaw, .pinkhaImage,
            .pinkhaTitle, .pinkhaFootnote, .pinkhaNote, .pinkhaUnknownStyles, .underlineStyle, .strikethroughStyle,
            .backgroundColor, .link, .baselineOffset, .attachment,
        ]
        styles.forEach { changed[$0] = nil }
        changed[.font] = font
        changed[.foregroundColor] = ink
        return changed
    }
}

/// The aside that going from `previous` to `current` closed: `%%comment%%` by
/// its last sign, `^[note]` by its bracket.
func typedAside(previous: String, current: String, caret: Int) -> (whole: NSRange, content: NSRange, aside: Aside)? {
    let text = current as NSString
    let close = caret - 1
    guard close > 2, close < text.length,
          text.replacingCharacters(in: NSRange(location: close, length: 1), with: "") == previous else { return nil }
    let written = text.substring(to: caret)
    let forms: [(String, Aside)] = [(#"(?<!%)%%([^%\n]*[^%\s][^%\n]*)%%$"#, .comment), (#"\^\[([^\[\]\n]*[^\[\]\s][^\[\]\n]*)\]$"#, .note)]
    for (pattern, aside) in forms {
        guard let expression = try? NSRegularExpression(pattern: pattern),
              let match = expression.firstMatch(in: written, range: NSRange(location: 0, length: caret)) else { continue }
        return (match.range, match.range(at: 1), aside)
    }
    return nil
}

extension RichTextEditorCoordinator {
    @objc func toggleComment() { applyStyle(.comment) }
    @objc func toggleNote()    { applyStyle(.note) }

    var plainInk: UIColor { parent.blockColor.map(uiColorFromName) ?? parent.themeForegroundColor ?? .label }

    /// The attributes of a run once it is an aside, or no longer one.
    func withAside(_ attrs: [NSAttributedString.Key: Any], _ aside: Aside?) -> [NSAttributedString.Key: Any] {
        if aside == .comment { return Aside.comment(attrs, font: parent.baseFont, ink: plainInk) }
        var changed = Aside.of(attrs) == .comment ? Aside.plain(attrs, font: parent.baseFont, ink: plainInk) : attrs
        let isNote = aside == .note
        changed[.pinkhaNote] = isNote ? true : nil
        if HighlightColor.of(changed) == nil, !attributesAreCode(changed, baseFont: parent.baseFont) {
            changed[.backgroundColor] = isNote ? Aside.noteBand : nil
        }
        return changed
    }

    /// `text` as an aside, or no longer one. A comment is what is written,
    /// formulas included.
    func asAside(_ text: NSAttributedString, _ aside: Aside?) -> NSAttributedString {
        if aside == .comment, text.length > 0 {
            return NSAttributedString(string: text.sourceText,
                                      attributes: withAside(text.attributes(at: 0, effectiveRange: nil), .comment))
        }
        let changed = NSMutableAttributedString(attributedString: text)
        text.enumerateAttributes(in: NSRange(location: 0, length: text.length)) { attrs, range, _ in
            changed.setAttributes(withAside(attrs, aside), range: range)
        }
        return changed
    }

    /// Turns what was just closed into an aside. Same undo as inline code.
    func convertTypedAside(_ tv: UITextView, previousText: String) -> Bool {
        guard let settle = parent.onSettleTyping, tv.markedTextRange == nil,
              let typed = typedAside(previous: previousText, current: tv.text ?? "",
                                     caret: tv.selectedRange.location) else { return false }
        settle(spans(of: tv.attributedText))
        let text = asAside(tv.attributedText.attributedSubstring(from: typed.content), typed.aside)
        let outside = withAside(tv.typingAttributes, nil)
        tv.textStorage.replaceCharacters(in: typed.whole, with: text)
        knownText = tv.text ?? ""
        tv.selectedRange = NSRange(location: typed.whole.location + text.length, length: 0)
        tv.typingAttributes = outside
        return true
    }
}

/// See `Aside.commentStrength`.
public let commentInkStrength = Aside.commentStrength
