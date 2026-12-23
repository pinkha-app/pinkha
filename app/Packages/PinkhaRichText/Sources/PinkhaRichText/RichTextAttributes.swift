import SwiftUI
import UIKit
import PinkhaFFI
import PinkhaCore

/// Resolves the cursor + selection tint from the user prefs. UIKit
/// ties the caret colour to `tintColor` on UITextView (there's no
/// separate `insertionPointColor` like UITextField has on iOS 18+),
/// so this toggle paints BOTH the caret and the selection lozenge
/// AND every inline `.link` (the default `linkTextAttributes` uses
/// the tint). Default on : accent ; off : `.label` (dynamic — white
/// in dark mode, black in light) so links never become invisible
/// against the matching background — the earlier hard-coded `.white`
/// rendered links unreadable in light mode.
@MainActor
public func resolvedSelectionTint(_ settings: AppSettings?) -> UIColor {
    guard let settings, settings.cursorFollowsAccent else { return .label }
    return UIColor(settings.accentColor)
}

// ── Custom attribute keys ─────────────────────────────────────────────────────

public extension NSAttributedString.Key {
    /// Stores the color name alongside `.foregroundColor` for a reliable round-trip
    /// between `NSAttributedString` and `[InlineTextFfi]`.
    static let pinkhaColor  = NSAttributedString.Key("com.pinkha.color")
    /// Marks a segment as explicitly bold (survives `typingAttributes` resets by UIKit).
    static let pinkhaBold   = NSAttributedString.Key("com.pinkha.bold")
    /// Marks a segment as explicitly italic.
    static let pinkhaItalic = NSAttributedString.Key("com.pinkha.italic")
    /// Obliqueness value stored alongside italic for fonts where `withSymbolicTraits` fails.
    static let pinkhaObliqueness = NSAttributedString.Key("NSObliqueness")
    /// Marks a run as `InlineStyleFfi.raw`: source text shown in monospace
    /// and written back verbatim.
    static let pinkhaRaw = NSAttributedString.Key("com.pinkha.raw")
    /// Marks a run as `InlineStyleFfi.code`.
    static let pinkhaCode = NSAttributedString.Key("com.pinkha.code")
    /// The address of the picture a run stands for (`InlineStyleFfi.image`).
    static let pinkhaImage = NSAttributedString.Key("com.pinkha.image")
    /// The title of the link or picture a run is.
    static let pinkhaTitle = NSAttributedString.Key("com.pinkha.title")
    /// The label of the footnote a run is the mark of.
    static let pinkhaFootnote = NSAttributedString.Key("com.pinkha.footnote")
    /// Marks a run as `InlineStyleFfi.note`.
    static let pinkhaNote = NSAttributedString.Key("com.pinkha.note")
    /// Styles this build does not know, as a JSON array string. A string
    /// (not a Swift array) so that UIKit compares runs by value and keeps
    /// equal neighbours together.
    static let pinkhaUnknownStyles = NSAttributedString.Key("com.pinkha.unknown-styles")
}

// ── Inline code ───────────────────────────────────────────────────────────────

/// The band behind inline code. A system fill: it follows light and dark, and
/// is translucent enough to sit on a theme's paper or a block's highlight.
let inlineCodeBackground = UIColor.secondarySystemFill

/// Whether a run is inline code: marked as such, or set in a monospaced face
/// the block does not use — how code comes from another app's pasteboard, and
/// what is left of the mark when UIKit resets `typingAttributes`.
func attributesAreCode(_ attrs: [NSAttributedString.Key: Any], baseFont: UIFont) -> Bool {
    if (attrs[.pinkhaCode] as? Bool) == true { return true }
    guard attrs[.pinkhaRaw] == nil, let font = attrs[.font] as? UIFont else { return false }
    return font.fontDescriptor.symbolicTraits.contains(.traitMonoSpace)
        && !baseFont.fontDescriptor.symbolicTraits.contains(.traitMonoSpace)
}

/// Whether a run is underlined by the user: the dashes under a comment are not.
func isUnderlined(_ attrs: [NSAttributedString.Key: Any]) -> Bool {
    attrs[.underlineStyle] is Int && Aside.of(attrs) != .comment
}

/// The face of a run with these attributes: monospaced for code and source
/// text, the block's own otherwise.
func runFont(_ attrs: [NSAttributedString.Key: Any], base: UIFont, bold: Bool, italic: Bool) -> UIFont {
    let isMonospaced = attrs[.pinkhaRaw] != nil || attributesAreCode(attrs, baseFont: base)
    return isMonospaced ? monospacedRunFont(base, bold: bold)
                        : fontWithTraits(base, bold: bold, italic: italic)
}

// ── Footnote marks ────────────────────────────────────────────────────────────

/// Where a mark leads: `pinkha://footnote/<label>`.
public enum FootnoteLink {
    static let host = "footnote"

    public static func url(for label: String) -> URL? {
        label.addingPercentEncoding(withAllowedCharacters: .alphanumerics)
            .flatMap { URL(string: "pinkha://\(host)/\($0)") }
    }

    public static func label(of url: URL) -> String? {
        guard url.scheme == "pinkha", url.host() == host else { return nil }
        let label = url.path(percentEncoded: false).dropFirst()
        return label.isEmpty ? nil : String(label)
    }
}

/// Raised, and only a little smaller than the text: a mark has to be read,
/// and to be hit with a finger.
func footnoteMarkAttributes(_ label: String, base: UIFont, foreground: UIColor) -> [NSAttributedString.Key: Any] {
    var attrs: [NSAttributedString.Key: Any] = [
        .font: fontWithTraits(base, bold: true, italic: false).withSize(base.pointSize * 0.85),
        .baselineOffset: base.pointSize * 0.25,
        .foregroundColor: foreground,
        .pinkhaFootnote: label,
    ]
    attrs[.link] = FootnoteLink.url(for: label)
    return attrs
}

// ── Font utilities ────────────────────────────────────────────────────────────

/// Returns a font derived from `base` with the requested bold/italic traits.
/// Falls back to `boldSystemFont`/`italicSystemFont` when `withSymbolicTraits` returns `nil`
/// (SF Pro does not always propagate traits in certain iOS contexts).
public func fontWithTraits(_ base: UIFont, bold: Bool, italic: Bool) -> UIFont {
    let size = base.pointSize
    let traitsBase = base.fontDescriptor.symbolicTraits
    var traits = traitsBase
    if bold { traits.insert(.traitBold) }
    if italic { traits.insert(.traitItalic) }
    // Reader-selected families and weights are already present in `base`.
    // Replacing every bold run with SF made the leaf differ from its preview.
    if traits == traitsBase { return base }
    if let descriptor = base.fontDescriptor.withSymbolicTraits(traits) {
        return UIFont(descriptor: descriptor, size: size)
    }
    let renduBold = bold || traitsBase.contains(.traitBold)
    let renduItalic = italic || traitsBase.contains(.traitItalic)
    switch (renduBold, renduItalic) {
    case (true, true):
        let desc = UIFont.boldSystemFont(ofSize: size).fontDescriptor
        if let d = desc.withSymbolicTraits([.traitBold, .traitItalic]) { return UIFont(descriptor: d, size: size) }
        return UIFont.boldSystemFont(ofSize: size)
    case (true, false):  return UIFont.boldSystemFont(ofSize: size)
    case (false, true):  return UIFont.italicSystemFont(ofSize: size)
    case (false, false): return base
    }
}

/// Returns an italic font at the given size and weight.
/// `.italicSystemFont` is always regular, so this helper applies the italic trait
/// to a weighted font descriptor when possible.
public func italicFontWithWeight(_ size: CGFloat, weight: UIFont.Weight) -> UIFont {
    let base = UIFont.systemFont(ofSize: size, weight: weight)
    if let d = base.fontDescriptor.withSymbolicTraits(.traitItalic) {
        return UIFont(descriptor: d, size: size)
    }
    return .italicSystemFont(ofSize: size)
}

/// Converts a color name (French or English) to a `UIColor`.
/// Unknown names fall back to `.label` so the text remains readable.
public func uiColorFromName(_ nom: String) -> UIColor {
    switch nom.lowercased() {
    case "rouge", "red":             return .systemRed
    case "rose", "pink":             return .systemPink
    case "orange":                   return .systemOrange
    case "jaune", "yellow":          return .systemYellow
    case "vert", "green":            return .systemGreen
    case "cyan", "menthe", "mint":   return .cyan
    case "bleu", "blue":             return .systemBlue
    case "violet", "purple":         return .systemPurple
    case "marron", "brown":          return .brown
    case "gris", "gray":             return .systemGray
    default:                         return .label
    }
}

// ── Word spacing ──────────────────────────────────────────────────────────────

/// Widens the spaces of `text` by the `.pinkhaWordSpacing` carried in
/// `extras`: each space gets the letter kern plus the word spacing, every
/// other character the letter kern alone.
///
/// Sets the kern of every character rather than adding to it, so it can run
/// again after each keystroke: a letter typed after a space inherits the
/// space's attributes, its kern included, and would otherwise be widened
/// like a space.
public func applyWordSpacing(_ extras: [NSAttributedString.Key: Any],
                             to text: NSMutableAttributedString) {
    guard let wordSpacing = extras[.pinkhaWordSpacing] as? CGFloat else { return }
    let letterKern = extras[.kern] as? CGFloat
    let characters = text.string as NSString
    text.beginEditing()
    for index in 0..<characters.length {
        let range = NSRange(location: index, length: 1)
        let character = characters.character(at: index)
        if character == 0x20 || character == 0xA0 {
            text.addAttribute(.kern, value: (letterKern ?? 0) + wordSpacing, range: range)
        } else if let letterKern {
            text.addAttribute(.kern, value: letterKern, range: range)
        } else {
            text.removeAttribute(.kern, range: range)
        }
    }
    text.endEditing()
}
