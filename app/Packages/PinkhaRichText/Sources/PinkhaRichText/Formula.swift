import SwiftMath
import SwiftUI
import UIKit
import PinkhaFFI

// ── Formulas ──────────────────────────────────────────────────────────────────

/// A formula, drawn by SwiftMath on the device. What it cannot draw shows its
/// source: a formula is never blank.
public enum Formula {
    /// A template image, so that it takes the colour of the text around it.
    public struct Drawing {
        public let image: UIImage
        /// How far it goes below the line of the text.
        public let descent: CGFloat
    }

    /// `nil` when the TeX is not understood.
    public static func drawing(of tex: String, size: CGFloat, isBlock: Bool) -> Drawing? {
        let key = "\(isBlock)|\(size)|\(tex)" as NSString
        if let known = drawings.object(forKey: key) { return known.drawing }
        let drawing = typeset(tex, size: size, isBlock: isBlock)
        drawings.setObject(Cached(drawing), forKey: key)
        return drawing
    }

    /// Fira Math: the one with the thickest strokes, close to the system font.
    private static func typeset(_ tex: String, size: CGFloat, isBlock: Bool) -> Drawing? {
        guard formulaIsReadable(tex: tex) else { return nil }
        var formula = MathImage(latex: tex, fontSize: size, textColor: .black,
                                labelMode: isBlock ? .display : .text, textAlignment: .left)
        formula.font = .firaFont
        let margin: CGFloat = 1
        formula.contentInsets = UIEdgeInsets(top: margin, left: margin, bottom: margin, right: margin)
        let (error, image, layout) = formula.asImage()
        guard error == nil, let image, let layout, image.size.width > 2 * margin else { return nil }
        return Drawing(image: image.withRenderingMode(.alwaysTemplate), descent: layout.descent + margin)
    }

    /// The source as a picture, for a formula in a text that cannot be drawn.
    static func source(of tex: String, font: UIFont) -> Drawing {
        let face = monospacedRunFont(font, bold: false)
        let text = NSAttributedString(string: "$\(tex)$", attributes: [.font: face, .foregroundColor: UIColor.black])
        let size = text.size()
        let bounds = CGSize(width: ceil(size.width), height: ceil(size.height))
        let image = UIGraphicsImageRenderer(size: bounds).image { _ in text.draw(at: .zero) }
        return Drawing(image: image.withRenderingMode(.alwaysTemplate), descent: -face.descender)
    }

    /// In a text, a little larger than its letters: exponents have to be read.
    public static func inText(_ tex: String, font: UIFont) -> Drawing {
        drawing(of: tex, size: font.pointSize * 1.15, isBlock: false) ?? source(of: tex, font: font)
    }

    public static func spoken(_ tex: String) -> String {
        spokenFormula(tex: tex, inFrench: Bundle.main.preferredLocalizations.first?.hasPrefix("fr") == true)
    }

    private final class Cached {
        let drawing: Drawing?
        init(_ drawing: Drawing?) { self.drawing = drawing }
    }

    nonisolated(unsafe) private static let drawings: NSCache<NSString, Cached> = {
        let cache = NSCache<NSString, Cached>()
        cache.countLimit = 400
        return cache
    }()
}

/// A formula being edited, in its own sheet: braces and backslashes are not
/// to be hunted for in the middle of a line.
public struct FormulaEdit: Identifiable {
    public let id = UUID()
    public let tex: String
    public let isBlock: Bool
    /// Given the source as typed. An empty one takes the formula away from a text.
    public let apply: @MainActor (String) -> Void

    public init(tex: String, isBlock: Bool, apply: @escaping @MainActor (String) -> Void) {
        self.tex = tex
        self.isBlock = isBlock
        self.apply = apply
    }
}

// ── A formula in a text view ──────────────────────────────────────────────────

/// One character of the text, whatever the length of its source.
final class FormulaAttachment: NSTextAttachment {
    let tex: String
    private let descent: CGFloat

    init(tex: String, font: UIFont) {
        let drawing = Formula.inText(tex, font: font)
        self.tex = tex
        descent = drawing.descent
        super.init(data: nil, ofType: nil)
        image = drawing.image
        accessibilityLabel = Formula.spoken(tex)
    }

    /// Never archived: `ExpandingTextView.copy` writes the source.
    required init?(coder: NSCoder) { nil }

    override func attachmentBounds(
        for attributes: [NSAttributedString.Key: Any], location: any NSTextLocation,
        textContainer: NSTextContainer?, proposedLineFragment: CGRect, position: CGPoint
    ) -> CGRect { fitted(in: proposedLineFragment.width) }

    override func attachmentBounds(
        for textContainer: NSTextContainer?, proposedLineFragment lineFrag: CGRect,
        glyphPosition position: CGPoint, characterIndex charIndex: Int
    ) -> CGRect { fitted(in: lineFrag.width) }

    /// Whole in the width of the text: a line cannot be scrolled.
    private func fitted(in width: CGFloat) -> CGRect {
        guard let size = image?.size, size.width > 0 else { return .zero }
        let scale = width > 0 ? min(1, width / size.width) : 1
        return CGRect(x: 0, y: -descent * scale, width: size.width * scale, height: size.height * scale)
    }
}

extension NSAttributedString {
    func formula(at index: Int) -> FormulaAttachment? {
        guard index >= 0, index < length else { return nil }
        return attribute(.attachment, at: index, effectiveRange: nil) as? FormulaAttachment
    }

    /// The text with the source of its formulas, where `string` has one
    /// placeholder for each.
    var sourceText: String {
        let text = NSMutableString(string: string)
        enumerateAttribute(.attachment, in: NSRange(location: 0, length: length), options: .reverse) { value, range, _ in
            guard let formula = value as? FormulaAttachment else { return }
            text.replaceCharacters(in: range, with: "$\(formula.tex)$")
        }
        return text as String
    }
}

/// A text as VoiceOver says it.
public func spokenText(_ spans: [InlineTextFfi]) -> String {
    spans.map { span in
        if span.isFormula { return " \(Formula.spoken(span.content)) " }
        if span.styles.contains(.comment) { return " (\(String(localized: "Comment")): \(span.content)) " }
        if span.styles.contains(.note) { return " (\(String(localized: "Inline note")): \(span.content)) " }
        return span.content
    }.joined()
}
