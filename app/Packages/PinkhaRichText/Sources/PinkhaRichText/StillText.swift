import PinkhaCore
import SwiftUI
import UIKit

/// The text of an editor for a page that is only drawn: laid out by the same
/// engine, so its lines break at the same words, without the caret, the
/// selection and the keyboard, which cost more than the text itself.
@MainActor
public final class StillText {
    private let text: NSAttributedString
    private let insets: UIEdgeInsets
    private let leastHeight: CGFloat
    private let links: [NSAttributedString.Key: Any]
    private let traits: UITraitCollection

    private let content = NSTextContentStorage()
    private let layout = NSTextLayoutManager()
    private let container = NSTextContainer(size: .zero)
    private var height: CGFloat = 0
    private var firstLine: CGFloat = 0

    init(
        _ text: NSAttributedString, insets: UIEdgeInsets, leastHeight: CGFloat,
        links: [NSAttributedString.Key: Any], traits: UITraitCollection
    ) {
        self.text = text
        self.insets = insets
        self.leastHeight = leastHeight
        self.links = links
        self.traits = traits
        container.lineFragmentPadding = 0
        layout.textContainer = container
        content.addTextLayoutManager(layout)
    }

    /// What a text view shows.
    public convenience init(of view: UITextView) {
        self.init(
            view.attributedText ?? NSAttributedString(), insets: view.textContainerInset, leastHeight: 0,
            links: view.linkTextAttributes ?? [:], traits: view.traitCollection)
    }

    public var isEmpty: Bool { text.length == 0 }

    public func height(width: CGFloat) -> CGFloat {
        lay(out: width)
        return height
    }

    func baseline(width: CGFloat) -> CGFloat {
        lay(out: width)
        return firstLine
    }

    private func lay(out width: CGFloat) {
        let room = max(0, width - insets.left - insets.right)
        guard container.size.width != room else { return }
        container.size = CGSize(width: room, height: 0)
        content.attributedString = text.painted(links: links, traits: traits, width: room)
        var bottom: CGFloat = 0
        var first: CGFloat?
        enumerate { line in
            bottom = max(bottom, line.layoutFragmentFrame.maxY)
            if first == nil, let start = line.textLineFragments.first {
                first = line.layoutFragmentFrame.minY + start.typographicBounds.minY + start.glyphOrigin.y
            }
        }
        // To the pixel, as a text view does: a point too many in each row
        // would add up over a leaf.
        let scale = max(1, traits.displayScale)
        height = max(ceil((bottom + insets.top + insets.bottom) * scale) / scale, leastHeight)
        firstLine = insets.top + (first ?? leastHeight)
    }

    /// `origin`: the top left corner of the text view it stands for.
    public func draw(at origin: CGPoint, in context: CGContext) {
        enumerate { line in
            let place = line.layoutFragmentFrame.origin
            line.draw(at: CGPoint(x: origin.x + insets.left + place.x, y: origin.y + insets.top + place.y), in: context)
        }
    }

    private func enumerate(_ body: (NSTextLayoutFragment) -> Void) {
        layout.enumerateTextLayoutFragments(from: nil, options: [.ensuresLayout, .ensuresExtraLineFragment]) {
            body($0)
            return true
        }
    }
}

extension NSAttributedString {
    /// With the colours a text view adds as it draws: its links', those that
    /// change with the theme, and the ink of its formulas, whose image is a
    /// mask: a PDF would show it as a white rectangle.
    @MainActor
    public func painted(
        links: [NSAttributedString.Key: Any], traits: UITraitCollection, width: CGFloat
    ) -> NSAttributedString {
        let painted = NSMutableAttributedString(attributedString: self)
        let whole = NSRange(location: 0, length: length)
        enumerateAttribute(.link, in: whole) { link, range, _ in
            guard link != nil else { return }
            painted.addAttributes(links, range: range)
            painted.removeAttribute(.link, range: range)
        }
        for key in [NSAttributedString.Key.foregroundColor, .backgroundColor, .underlineColor, .strikethroughColor] {
            painted.enumerateAttribute(key, in: whole) { color, range, _ in
                guard let color = color as? UIColor else { return }
                painted.addAttribute(key, value: color.resolvedColor(with: traits), range: range)
            }
        }
        painted.enumerateAttribute(.attachment, in: whole) { attachment, range, _ in
            guard let attachment = attachment as? NSTextAttachment, let image = attachment.image else { return }
            let ink = painted.attribute(.foregroundColor, at: range.location, effectiveRange: nil) as? UIColor
            let drawn = NSTextAttachment()
            drawn.bounds = attachment.attachmentBounds(
                for: nil, proposedLineFragment: CGRect(x: 0, y: 0, width: width, height: 0),
                glyphPosition: .zero, characterIndex: range.location)
            let format = UIGraphicsImageRendererFormat()
            format.scale = 4
            drawn.image = UIGraphicsImageRenderer(size: image.size, format: format).image { _ in
                let seen = image.renderingMode == .alwaysTemplate
                    ? image.withTintColor(ink ?? .label.resolvedColor(with: traits), renderingMode: .alwaysOriginal)
                    : image
                seen.draw(at: .zero)
            }
            painted.addAttribute(.attachment, value: drawn, range: range)
        }
        return painted
    }
}

/// Where a text goes: it draws nothing itself.
public final class StillTextPlace: UIView {
    public fileprivate(set) var text: StillText?
}

/// An editor as it is when nobody writes in it.
public struct StillTextEditor: View {
    private let editor: RichTextEditor
    @Environment(\.readerTypography) private var typography
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.displayScale) private var displayScale

    public init(_ editor: RichTextEditor) { self.editor = editor }

    public var body: some View {
        if editor.isLaidOutPlainly {
            let text = editor.stillText(
                insets: RichTextEditor.paragraphInsets(typography: typography, fontScale: fontScale),
                traits: UITraitCollection {
                    $0.userInterfaceStyle = colorScheme == .dark ? .dark : .light
                    $0.displayScale = displayScale
                })
            Representable(text: text)
                .alignmentGuide(.firstTextBaseline) { text.baseline(width: $0.width) }
        } else {
            editor
        }
    }

    private struct Representable: UIViewRepresentable {
        let text: StillText

        func makeUIView(context: Context) -> StillTextPlace {
            let place = StillTextPlace()
            place.backgroundColor = .clear
            return place
        }

        func updateUIView(_ place: StillTextPlace, context: Context) { place.text = text }

        func sizeThatFits(_ proposal: ProposedViewSize, uiView: StillTextPlace, context: Context) -> CGSize? {
            guard let width = proposal.width, width.isFinite, width > 0 else { return nil }
            return CGSize(width: width, height: text.height(width: width))
        }
    }
}

extension RichTextEditor {
    /// The text view also turns a text around its page or its column: then it
    /// is asked to.
    fileprivate var isLaidOutPlainly: Bool {
        textDirection != "rtl" && (alignment == nil || alignment == .left || alignment == .natural)
    }

    func stillText(insets: UIEdgeInsets, traits: UITraitCollection) -> StillText {
        let text = spans.isEmpty ? NSAttributedString() : withExtras(spansToAttributed(
            spans, police: baseFont, blockColor: blockColor, themeForeground: themeForegroundColor))
        return StillText(
            text, insets: insets, leastHeight: max(baseFont.lineHeight + insets.top + insets.bottom, 0),
            links: [
                .foregroundColor: (themeForegroundColor ?? .label).resolvedColor(with: traits),
                .underlineStyle: NSUnderlineStyle.single.rawValue,
            ], traits: traits)
    }
}
