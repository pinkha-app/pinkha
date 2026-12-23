import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore

@Suite("Image blocks — the Swift mirror and the storage rules")
struct ImageBlockTests {

    @Test func aMinimalRustImageDecodesWithDefaults() throws {
        let json = #"{"Image":{"file":"4f2a.heic"}}"#
        let content = try JSONDecoder().decode(BlockContentFfi.self, from: Data(json.utf8))
        #expect(content == .image(file: "4f2a.heic", caption: [], width: .full))
    }

    @Test func anImageRoundTrips() throws {
        let original = BlockContentFfi.image(
            file: "a.png", caption: [InlineTextFfi(content: "Sunset", styles: [])], width: .small)
        let data = try JSONEncoder().encode(original)
        #expect(try JSONDecoder().decode(BlockContentFfi.self, from: data) == original)
        #expect(String(decoding: data, as: UTF8.self).contains(#""width":"Small""#))
    }

    @Test func editingTheCaptionKeepsTheFileAndWidth() {
        let image = BlockContentFfi.image(file: "a.png", caption: [], width: .medium)
        let edited = image.withSpans([InlineTextFfi(content: "New caption", styles: [])])
        #expect(edited == .image(file: "a.png",
                                 caption: [InlineTextFfi(content: "New caption", styles: [])],
                                 width: .medium))
        #expect(edited.plainText == "New caption")
        #expect(edited.isImage)
    }

    @Test func widthsAreFractionsOfTheColumn() {
        #expect(ImageWidthFfi.small.fraction < ImageWidthFfi.medium.fraction)
        #expect(ImageWidthFfi.full.fraction == 1)
    }

    @Test func storageRefusesPathsAndOddExtensions() {
        #expect(ImageStorage.isValidName("4f2a.heic"))
        #expect(!ImageStorage.isValidName("../db.sqlite"))
        #expect(!ImageStorage.isValidName(".hidden"))
        #expect(ImageStorage.sanitized("HEIC") == "heic")
        #expect(ImageStorage.sanitized("tar.gz") == "jpg")
        #expect(ImageStorage.sanitized("") == "jpg")
    }
}
