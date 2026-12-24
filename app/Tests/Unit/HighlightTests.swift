import Testing
import UIKit
import PinkhaFFI
@testable import PinkhaRichText
@testable import Pinkha

@Suite("Highlight — typed, drawn, given back")
struct HighlightTests {
    private let font = UIFont.systemFont(ofSize: 17)

    @Test func everyColourRoundTrips() {
        for color in HighlightColor.allCases {
            let spans = [InlineTextFfi(content: "x", styles: [.highlight(color.rawValue)])]
            #expect(attributedToSpans(spansToAttributed(spans, police: font), police: font) == spans)
        }
    }

    @Test func itsTextIsAlwaysTheStrongestColour() throws {
        let spans = [InlineTextFfi(content: "x", styles: [.color("rouge"), .highlight("red")])]
        let shown = spansToAttributed(spans, police: font)
        #expect(shown.attribute(.foregroundColor, at: 0, effectiveRange: nil) as? UIColor == HighlightColor.text)
        #expect(attributedToSpans(shown, police: font) == spans, "its own colour is kept under the band")
    }

    /// The bar a published page is held to, for the same colours.
    @Test(arguments: [UIUserInterfaceStyle.light, .dark])
    func theTextOnABandHasAContrastOfSeven(style: UIUserInterfaceStyle) {
        let traits = UITraitCollection(userInterfaceStyle: style)
        for color in HighlightColor.allCases {
            let ratio = contrast(color.band.resolvedColor(with: traits), HighlightColor.text.resolvedColor(with: traits))
            #expect(ratio >= 7, "\(color) \(ratio)")
        }
    }

    @Test func theLastEqualSignClosesIt() {
        func typed(_ current: String) -> (String, HighlightColor)? {
            typedHighlight(previous: String(current.dropLast()), current: current, caret: current.utf16.count)
                .map { ((current as NSString).substring(with: $0.content), $0.color) }
        }
        #expect(typed("a ==b c==")?.0 == "b c")
        #expect(typed("==🟢done==")?.0 == "done")
        #expect(typed("==🟢done==")?.1 == .green)
        #expect(typed("==🟢==")?.0 == "🟢")
        for text in ["a == b ==", "====", "==b=", "a=="] { #expect(typed(text) == nil, "\(text)") }
    }

    private func contrast(_ a: UIColor, _ b: UIColor) -> CGFloat {
        func luminance(_ color: UIColor) -> CGFloat {
            var (red, green, blue, alpha) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
            color.getRed(&red, green: &green, blue: &blue, alpha: &alpha)
            let linear = [red, green, blue].map { $0 <= 0.03928 ? $0 / 12.92 : pow(($0 + 0.055) / 1.055, 2.4) }
            return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
        }
        let (x, y) = (luminance(a), luminance(b))
        return (max(x, y) + 0.05) / (min(x, y) + 0.05)
    }
}
