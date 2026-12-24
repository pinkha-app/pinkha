import Testing
import UIKit
import PinkhaFFI
@testable import PinkhaRichText
@testable import Pinkha

@Suite("Tags — shown in the text, never stored in it")
struct TagTests {
    private let font = UIFont.systemFont(ofSize: 17)

    private func shown(_ spans: [InlineTextFfi]) -> NSAttributedString { spansToAttributed(spans, police: font) }

    private func tagNames(_ text: NSAttributedString) -> [String] {
        var names: [String] = []
        text.enumerateAttribute(.link, in: NSRange(location: 0, length: text.length)) { value, _, _ in
            if let name = (value as? URL).flatMap(TagLink.name(of:)) { names.append(name) }
        }
        return names
    }

    @Test func aTagAnswersATapAndIsStillText() {
        let spans = [InlineTextFfi(content: "🌱 see #work/été, then", styles: [])]
        #expect(tagNames(shown(spans)) == ["work/été"])
        #expect(attributedToSpans(shown(spans), police: font) == spans)
    }

    @Test func aTagKeepsTheStyleAroundIt() {
        let spans = [InlineTextFfi(content: "a ", styles: []), InlineTextFfi(content: "#b c", styles: [.bold])]
        #expect(attributedToSpans(shown(spans), police: font) == spans)
    }

    @Test func codeHoldsNone() {
        #expect(tagNames(shown([InlineTextFfi(content: "#a", styles: [.code])])).isEmpty)
        #expect(tagNames(shown([InlineTextFfi(content: "#1 a#b", styles: [])])).isEmpty)
    }

    @Test func itFollowsTheText() {
        let text = NSMutableAttributedString(attributedString: shown([InlineTextFfi(content: "#a", styles: [])]))
        text.replaceCharacters(in: NSRange(location: 1, length: 0), with: " ")
        text.decorateTags()
        #expect(tagNames(text).isEmpty)
    }
}
