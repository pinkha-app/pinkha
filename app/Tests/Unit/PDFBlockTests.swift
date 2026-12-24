import Foundation
import UIKit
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

    /// White paper becomes black, black ink white, and blue stays blue.
    @Test func aDarkPageKeepsItsHues() throws {
        func dark(_ color: UIColor) throws -> [Int] {
            let page = UIGraphicsImageRenderer(size: CGSize(width: 4, height: 4)).image {
                color.setFill(); $0.fill(CGRect(x: 0, y: 0, width: 4, height: 4))
            }
            let pixel = try #require(PDFPaper.darkened(page).cgImage)
            var bytes = [UInt8](repeating: 0, count: 4)
            let context = try #require(CGContext(
                data: &bytes, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
            context.draw(pixel, in: CGRect(x: 0, y: 0, width: 1, height: 1))
            return bytes.prefix(3).map(Int.init)
        }
        #expect(try dark(.white).allSatisfy { $0 < 6 })
        #expect(try dark(.black).allSatisfy { $0 > 249 })
        let blue = try dark(UIColor(red: 0, green: 0.3, blue: 0.9, alpha: 1))
        #expect(blue[2] > blue[0] + 60, "\(blue)")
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
