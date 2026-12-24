import Testing
import UIKit
import PinkhaFFI
import PinkhaRichText
@testable import Pinkha

// The spans ↔ NSAttributedString round-trip is the heart of rich text:
// if even one style is lost, the user loses their formatting.

@Suite("Spans ↔ NSAttributedString — round-trip")
struct AttributedRoundTripTests {

    private let font = UIFont.systemFont(ofSize: 17)

    @Test func emptySpansProducesEmptyString() {
        let attr = spansToAttributed([], police: font)
        #expect(attr.length == 0)
    }

    @Test func plainTextRoundTrips() {
        let spans = [InlineTextFfi(content: "Bonjour", styles: [])]
        let attr = spansToAttributed(spans, police: font)
        let back = attributedToSpans(attr, police: font)
        #expect(back.count == 1)
        #expect(back[0].content == "Bonjour")
        #expect(back[0].styles.isEmpty)
    }

    @Test func boldSurvivesRoundTrip() {
        let spans = [InlineTextFfi(content: "x", styles: [.bold])]
        let back = attributedToSpans(spansToAttributed(spans, police: font), police: font)
        #expect(back.first?.styles.contains(where: { if case .bold = $0 { true } else { false } }) == true)
    }

    @Test func italicSurvivesRoundTrip() {
        let spans = [InlineTextFfi(content: "x", styles: [.italic])]
        let back = attributedToSpans(spansToAttributed(spans, police: font), police: font)
        #expect(back.first?.styles.contains(where: { if case .italic = $0 { true } else { false } }) == true)
    }

    @Test func underlineSurvivesRoundTrip() {
        let spans = [InlineTextFfi(content: "x", styles: [.underline])]
        let back = attributedToSpans(spansToAttributed(spans, police: font), police: font)
        #expect(back.first?.styles.contains(where: { if case .underline = $0 { true } else { false } }) == true)
    }

    @Test func strikethroughSurvivesRoundTrip() {
        let spans = [InlineTextFfi(content: "x", styles: [.strikethrough])]
        let back = attributedToSpans(spansToAttributed(spans, police: font), police: font)
        #expect(back.first?.styles.contains(where: { if case .strikethrough = $0 { true } else { false } }) == true)
    }

    @Test func colorSurvivesRoundTripWithName() {
        let spans = [InlineTextFfi(content: "x", styles: [.color("rouge")])]
        let back = attributedToSpans(spansToAttributed(spans, police: font), police: font)
        if case .color(let name) = back.first?.styles.first {
            #expect(name == "rouge")
        } else {
            Issue.record("color 'rouge' should have survived the round-trip")
        }
    }

    @Test func linkSurvivesRoundTrip() {
        let spans = [InlineTextFfi(content: "x", styles: [.link("https://pinkha.app")])]
        let back = attributedToSpans(spansToAttributed(spans, police: font), police: font)
        if case .link(let url) = back.first?.styles.first {
            #expect(url == "https://pinkha.app")
        } else {
            Issue.record("link should have survived the round-trip")
        }
    }

    @Test func codeRoundTripsWithItsOtherStyles() {
        let spans = [
            InlineTextFfi(content: "run ", styles: []),
            InlineTextFfi(content: "cargo test", styles: [.bold, .color("rouge"), .code]),
            InlineTextFfi(content: "#tag", styles: [.raw]),
        ]
        #expect(attributedToSpans(spansToAttributed(spans, police: font), police: font) == spans)
    }

    @Test func codeIsMonospacedAtTheSizeOfTheTextAroundIt() throws {
        let attr = spansToAttributed([InlineTextFfi(content: "x", styles: [.code])], police: font)
        let shown = try #require(attr.attribute(.font, at: 0, effectiveRange: nil) as? UIFont)
        #expect(shown.fontDescriptor.symbolicTraits.contains(.traitMonoSpace))
        #expect(shown.pointSize == font.pointSize)
        #expect(attr.attribute(.backgroundColor, at: 0, effectiveRange: nil) != nil)
    }

    @Test func aMonospacedRunFromAnotherAppIsCodeExceptInACodeBlock() {
        let mono = UIFont.monospacedSystemFont(ofSize: 12, weight: .regular)
        let pasted = NSAttributedString(string: "x", attributes: [.font: mono])
        #expect(attributedToSpans(pasted, police: font).first?.styles == [.code])
        #expect(attributedToSpans(pasted, police: mono).first?.styles == [])
    }

    @Test func combinedBoldItalicRoundTrips() {
        let spans = [InlineTextFfi(content: "x", styles: [.bold, .italic])]
        let back = attributedToSpans(spansToAttributed(spans, police: font), police: font)
        let styles = Set(back.flatMap(\.styles).map(StyleKey.from))
        #expect(styles.contains(.bold))
        #expect(styles.contains(.italic))
    }
}

/// Reduces `InlineStyleFfi` to a simple Hashable identifier for tests
/// (the real type is not Hashable because of its associated-value cases).
private enum StyleKey: Hashable {
    case bold, italic, underline, strikethrough, color(String), link(String), raw, code, math, comment, note, image(String), title(String), footnote(String), highlight(String), unknown(JSONValueFfi)
    static func from(_ s: InlineStyleFfi) -> StyleKey {
        switch s {
        case .bold:           return .bold
        case .italic:         return .italic
        case .underline:      return .underline
        case .strikethrough:  return .strikethrough
        case .color(let n):   return .color(n)
        case .link(let u):    return .link(u)
        case .raw:            return .raw
        case .code:           return .code
        case .math:           return .math
        case .comment:        return .comment
        case .note:           return .note
        case .image(let u):   return .image(u)
        case .title(let t):   return .title(t)
        case .footnote(let l): return .footnote(l)
        case .highlight(let n): return .highlight(n)
        case .unknown(let j): return .unknown(j)
        }
    }
}
