import SwiftUI
import UIKit
import PinkhaFFI

// ── Conversion Span ↔ NSAttributedString ─────────────────────────────────────

/// Converts an array of `InlineTextFfi` spans into an `NSAttributedString` using `police` as the base font.
///
/// Default foreground precedence : inline `.color(...)` on the span
/// (set inside the loop) wins over `blockColor`, which wins over
/// `themeForeground`, which wins over the system `.label`. Inline
/// color is *not* persisted as `.pinkhaColor` on spans that only
/// inherit a higher tier, so removing the inline color naturally
/// falls back to whichever default applies at the next render.
public func spansToAttributed(
    _ spans: [InlineTextFfi],
    police: UIFont,
    blockColor: String? = nil,
    themeForeground: UIColor? = nil
) -> NSAttributedString {
    guard !spans.isEmpty else { return NSAttributedString() }
    let defaultForeground: UIColor = blockColor.map(uiColorFromName)
        ?? themeForeground
        ?? .label
    let result = NSMutableAttributedString()
    for span in spans {
        if let label = span.footnoteLabel {
            result.append(NSAttributedString(
                string: span.content,
                attributes: footnoteMarkAttributes(label, base: police, foreground: defaultForeground)))
            continue
        }
        if span.styles.contains(.comment) {
            result.append(NSAttributedString(string: span.content,
                                             attributes: Aside.comment([:], font: police, ink: defaultForeground)))
            continue
        }
        var isBold   = false
        var isItalic = false
        var isRaw    = false
        var isCode   = false
        var isFormula = false
        var isNote = false
        var highlight: HighlightColor?
        var unknownStyles: [JSONValueFfi] = []
        var attrs: [NSAttributedString.Key: Any] = [.foregroundColor: defaultForeground]
        for style in span.styles {
            switch style {
            case .bold:              isBold = true
            case .italic:            isItalic = true
            case .underline:         attrs[.underlineStyle]      = NSUnderlineStyle.single.rawValue
            case .strikethrough:     attrs[.strikethroughStyle]  = NSUnderlineStyle.single.rawValue
            case .color(let nom):    attrs[.foregroundColor] = uiColorFromName(nom); attrs[.pinkhaColor] = nom
            case .link(let url):     if let u = URL(string: url) { attrs[.link] = u }
            case .raw:               isRaw = true
            case .code:              isCode = true
            case .math:              isFormula = true
            case .image(let url):    attrs[.pinkhaImage] = url
            case .title(let title):  attrs[.pinkhaTitle] = title
            case .footnote, .comment: break // Drawn above, whole.
            case .note:              isNote = true
            case .highlight(let name): highlight = HighlightColor(name: name)
            case .unknown(let json): unknownStyles.append(json)
            }
        }
        if isNote {
            attrs[.pinkhaNote] = true
            attrs[.backgroundColor] = Aside.noteBand
        }
        if isRaw || isCode {
            attrs[.font] = monospacedRunFont(police, bold: isBold)
            if isRaw { attrs[.pinkhaRaw] = true }
            if isCode {
                attrs[.pinkhaCode] = true
                attrs[.backgroundColor] = inlineCodeBackground
            }
        } else {
            attrs[.font] = fontWithTraits(police, bold: isBold, italic: isItalic)
        }
        if let image = attrs[.pinkhaImage] as? String {
            // Seen as a picture's place, and opening it when tapped — unless
            // the picture is itself a link, which then wins.
            attrs[.backgroundColor] = inlineCodeBackground
            if attrs[.link] == nil, let url = URL(string: image) { attrs[.link] = url }
        }
        if let highlight {
            attrs[.backgroundColor] = highlight.band
            attrs[.foregroundColor] = HighlightColor.text
        }
        if let encoded = encodeUnknownStyles(unknownStyles) {
            attrs[.pinkhaUnknownStyles] = encoded
        }
        if isBold   { attrs[.pinkhaBold]   = true }
        if isItalic {
            attrs[.pinkhaItalic] = true
            attrs[.pinkhaObliqueness] = 0.2
        }
        guard isFormula else {
            result.append(NSAttributedString(string: span.content, attributes: attrs))
            continue
        }
        let formula = NSMutableAttributedString(attachment: FormulaAttachment(tex: span.content, font: police))
        formula.addAttributes(attrs, range: NSRange(location: 0, length: formula.length))
        result.append(formula)
    }
    result.decorateTags()
    return result
}

/// The same text for a SwiftUI `Text`: a table shows its cells this way, and
/// only the one being written in has a text view.
public func displayedText(_ spans: [InlineTextFfi], font: UIFont, foreground: Color) -> Text {
    var shown = Text(verbatim: "")
    var words: [InlineTextFfi] = []
    func flushWords() {
        guard !words.isEmpty else { return }
        shown = Text("\(shown)\(Text(displayedWords(words, font: font, foreground: foreground)))")
        words = []
    }
    for span in spans {
        guard span.isFormula else {
            words.append(span)
            continue
        }
        flushWords()
        let drawing = Formula.inText(span.content, font: font)
        let formula = Text(Image(uiImage: drawing.image)).baselineOffset(-drawing.descent).foregroundStyle(foreground)
        shown = Text("\(shown)\(formula)")
    }
    flushWords()
    return shown
}

private func displayedWords(_ spans: [InlineTextFfi], font: UIFont, foreground: Color) -> AttributedString {
    var result = AttributedString()
    for span in spans {
        let styled = spansToAttributed([span], police: font)
        styled.enumerateAttributes(in: NSRange(location: 0, length: styled.length)) { attrs, range, _ in
            var piece = AttributedString((styled.string as NSString).substring(with: range))
            piece.font = (attrs[.font] as? UIFont).map { Font($0) }
            piece.foregroundColor = HighlightColor.of(attrs) != nil ? Color(uiColor: HighlightColor.text)
                : (attrs[.pinkhaColor] as? String).map { Color(uiColor: uiColorFromName($0)) } ?? foreground
            piece.backgroundColor = (attrs[.backgroundColor] as? UIColor).map { Color(uiColor: $0) }
            if attrs[.underlineStyle] != nil { piece.underlineStyle = .single }
            if Aside.of(attrs) == .comment {
                piece.underlineStyle = Text.LineStyle(pattern: .dash)
                piece.foregroundColor = foreground.opacity(Aside.commentStrength)
            }
            if attrs[.strikethroughStyle] != nil { piece.strikethroughStyle = .single }
            if let offset = attrs[.baselineOffset] as? CGFloat { piece.baselineOffset = offset }
            if let url = attrs[.link] as? URL {
                piece.link = url
                piece.underlineStyle = .single
            }
            result += piece
        }
    }
    return result
}

/// Converts an `NSAttributedString` into an array of `InlineTextFfi` spans.
/// Detects bold/italic via custom keys (`.pinkhaBold`/`.pinkhaItalic`) and
/// via font symbolic traits (relative to `police` to avoid confusing a heading already bold by design).
public func attributedToSpans(_ attrStr: NSAttributedString, police: UIFont) -> [InlineTextFfi] {
    guard !attrStr.string.isEmpty else { return [] }
    var spans: [InlineTextFfi] = []
    let traitsBase = police.fontDescriptor.symbolicTraits
    let baseIsBold = traitsBase.contains(.traitBold)
    let baseIsItalic = traitsBase.contains(.traitItalic)
    var isAfterTag = false
    attrStr.enumerateAttributes(in: NSRange(location: 0, length: attrStr.length)) { attrs, range, _ in
        // A tag is drawn apart from the text around, and is the same run.
        let isTag = (attrs[.link] as? URL).flatMap(TagLink.name(of:)) != nil
        let mayJoin = isTag || isAfterTag
        isAfterTag = isTag
        let formula = attrs[.attachment] as? FormulaAttachment
        let text = formula?.tex ?? (attrStr.string as NSString).substring(with: range)
        guard !text.isEmpty else { return }
        if let label = attrs[.pinkhaFootnote] as? String {
            spans.append(InlineTextFfi(content: text, styles: [.footnote(label)]))
            return
        }
        let aside = Aside.of(attrs)
        if aside == .comment {
            let before = spans.last?.styles == [.comment] ? spans.removeLast().content : ""
            spans.append(InlineTextFfi(content: before + (formula.map { "$\($0.tex)$" } ?? text), styles: [.comment]))
            return
        }
        var styles: [InlineStyleFfi] = []
        let fontTraits = (attrs[.font] as? UIFont)?.fontDescriptor.symbolicTraits ?? []
        let boldCustom = (attrs[.pinkhaBold] as? Bool) == true
        let italicCustom = (attrs[.pinkhaItalic] as? Bool) == true
        let boldFromFont = fontTraits.contains(.traitBold) && !baseIsBold
        let italicFromFont = fontTraits.contains(.traitItalic) && !baseIsItalic
        let italicFromObliqueness = attrs[.pinkhaObliqueness] != nil && !baseIsItalic

        if boldCustom || boldFromFont { styles.append(.bold) }
        if italicCustom || italicFromFont || italicFromObliqueness { styles.append(.italic) }
        if isUnderlined(attrs)                         { styles.append(.underline) }
        if (attrs[.strikethroughStyle] as? Int) != nil { styles.append(.strikethrough) }
        if let nom = attrs[.pinkhaColor] as? String    { styles.append(.color(nom)) }
        if let highlight = HighlightColor.of(attrs)    { styles.append(.highlight(highlight.rawValue)) }
        let image = attrs[.pinkhaImage] as? String
        if let url = attrs[.link] as? URL, url != image.flatMap(URL.init(string:)), TagLink.name(of: url) == nil {
            styles.append(.link(url.absoluteString))
        }
        if let image { styles.append(.image(image)) }
        if let title = attrs[.pinkhaTitle] as? String { styles.append(.title(title)) }
        if (attrs[.pinkhaRaw] as? Bool) == true         { styles.append(.raw) }
        if attributesAreCode(attrs, baseFont: police)   { styles.append(.code) }
        if formula != nil                               { styles.append(.math) }
        if aside == .note                               { styles.append(.note) }
        if let json = attrs[.pinkhaUnknownStyles] as? String {
            styles.append(contentsOf: decodeUnknownStyles(json).map(InlineStyleFfi.unknown))
        }
        if mayJoin, let last = spans.last, last.styles == styles {
            spans[spans.count - 1] = InlineTextFfi(content: last.content + text, styles: styles)
        } else {
            spans.append(InlineTextFfi(content: text, styles: styles))
        }
    }
    return spans
}

public extension InlineTextFfi {
    /// The label, when the run is the mark of a footnote.
    var footnoteLabel: String? {
        for case .footnote(let label) in styles { return label }
        return nil
    }
}

// ── Raw and unknown runs ──────────────────────────────────────────────────────

/// Monospace face for a run of code or source text, at the size of `base`.
/// Bold when the run is bold or the block's own face already is (a heading),
/// so the run does not look lighter than the words around it.
func monospacedRunFont(_ base: UIFont, bold: Bool) -> UIFont {
    let baseIsBold = base.fontDescriptor.symbolicTraits.contains(.traitBold)
    return UIFont.monospacedSystemFont(ofSize: base.pointSize,
                                       weight: bold || baseIsBold ? .bold : .regular)
}

private func encodeUnknownStyles(_ styles: [JSONValueFfi]) -> String? {
    guard !styles.isEmpty else { return nil }
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    guard let data = try? encoder.encode(styles) else { return nil }
    return String(decoding: data, as: UTF8.self)
}

private func decodeUnknownStyles(_ json: String) -> [JSONValueFfi] {
    (try? JSONDecoder().decode([JSONValueFfi].self, from: Data(json.utf8))) ?? []
}
