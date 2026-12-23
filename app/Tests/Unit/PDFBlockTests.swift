import Foundation
import Testing
import PinkhaFFI
@testable import LeafFeature
@testable import Pinkha

@Suite("PDF block — mirror of the Rust one")
struct PDFBlockTests {
    @Test func itsJSONIsRusts() throws {
        let json = #"{"Pdf":{"file":"Report-1f3a9c02.pdf","page":3}}"#
        let content = try JSONDecoder().decode(BlockContentFfi.self, from: Data(json.utf8))
        #expect(content == .pdf(PDFFfi(file: "Report-1f3a9c02.pdf", page: 3)))
        #expect(content.plainText == "Report")
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        #expect(String(decoding: try encoder.encode(content), as: UTF8.self) == json)
    }

    @Test func itHoldsNoTextToChange() {
        let content = BlockContentFfi.pdf(PDFFfi(file: "a.pdf"))
        #expect(!content.canChangeKind)
        #expect(!content.acceptsMergedText)
        #expect(content.isNavigationTarget)
        #expect(content.withText("x") == content)
        #expect(!NewBlockType.convertible.contains(.pdf))
    }
}
