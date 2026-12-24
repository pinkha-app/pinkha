import Testing
import PinkhaFFI
@testable import LeafFeature
@testable import PinkhaRichText
@testable import Pinkha

@Suite("Callouts — a type, a title, what they hide")
struct CalloutTests {
    private func row(_ id: String, _ content: BlockContentFfi, depth: Int) -> EditableBlock {
        EditableBlock(id: id, content: content, spans: [], done: false, depth: depth)
    }

    private func typed(_ previous: String, _ current: String) -> BlockContentFfi? {
        typedMarkdownShortcut(from: previous, to: current, spans: [InlineTextFfi(content: current, styles: [])])?.content
    }

    @Test func itIsTypedAsInAFile() {
        #expect(typed("[!warning]", "[!warning] ") == .callout(kind: "warning", title: [], fold: .fixed))
        #expect(typed("[!faq]-", "[!faq]- ") == .callout(kind: "faq", title: [], fold: .closed))
        #expect(typed("[!a b]", "[!a b] ") == nil)
        #expect(typed("[!tip] ", "[!tip] x") == nil, "undone, it is not converted again")
    }

    @Test func everyNameLeadsToALook() {
        #expect(CalloutLook(kind: "TLDR") == .abstract)
        #expect(CalloutLook(kind: "my-own") == .note)
        for look in CalloutLook.allCases { #expect(CalloutLook(kind: look.rawValue) == look) }
        #expect(CalloutBoxRowView.defaultTitle("faq|left") == "Faq")
    }

    @Test func aFoldedCalloutHidesAllItHolds() {
        let box = BlockContentFfi.callout(kind: "tip", title: [], fold: .closed)
        let rows = [row("a", box, depth: 0), row("b", .text([]), depth: 1), row("c", box, depth: 1),
                    row("d", .text([]), depth: 2), row("e", .text([]), depth: 0), row("f", .text([]), depth: 1)]
        #expect(rows.rowsHidden(by: ["a"]) == ["b", "c", "d"])
        #expect(rows.rowsHidden(by: ["c"]) == ["d"])
        #expect(rows.rowsHidden(by: []).isEmpty)
        #expect(rows.enclosingBars(at: 3) == [ContainerBar(depth: 0, calloutKind: "tip"), ContainerBar(depth: 1, calloutKind: "tip")])
    }
}
