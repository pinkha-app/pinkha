import Testing
import Foundation
import ImageIO
import UniformTypeIdentifiers
@testable import PinkhaCore

/// Pictures generated here with ImageIO, so the tests need no fixture and
/// say exactly what they put in.
enum TestPicture {
    static let width = 64
    static let height = 32

    /// A solid Display P3 picture in `type`, with the given orientation and,
    /// when asked, a GPS position (Lisbon).
    static func make(_ type: UTType, orientation: Int = 1, gps: Bool = false,
                     alpha: Bool = false) -> Data? {
        guard let space = CGColorSpace(name: CGColorSpace.displayP3),
              let context = CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                space: space,
                bitmapInfo: (alpha ? CGImageAlphaInfo.premultipliedLast : .noneSkipLast).rawValue)
        else { return nil }
        context.setFillColor(red: 0.9, green: 0.3, blue: 0.1, alpha: alpha ? 0.5 : 1)
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        guard let image = context.makeImage() else { return nil }
        let output = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(
            output, type.identifier as CFString, 1, nil) else { return nil }
        var properties: [CFString: Any] = [kCGImagePropertyOrientation: orientation]
        if gps {
            properties[kCGImagePropertyGPSDictionary] = [
                kCGImagePropertyGPSLatitude: 38.72, kCGImagePropertyGPSLatitudeRef: "N",
                kCGImagePropertyGPSLongitude: 9.14, kCGImagePropertyGPSLongitudeRef: "W",
            ] as [CFString: Any]
        }
        CGImageDestinationAddImage(destination, image, properties as CFDictionary)
        return CGImageDestinationFinalize(destination) ? output as Data : nil
    }

    static func properties(of data: Data) -> [CFString: Any] {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return [:] }
        return CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] ?? [:]
    }

    static func type(of data: Data) -> String? {
        CGImageSourceCreateWithData(data as CFData, nil).flatMap { CGImageSourceGetType($0) as String? }
    }

    /// Every metadata tag, as `prefix:name` — EXIF and XMP alike.
    static func tagNames(of data: Data) -> [String] {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let metadata = CGImageSourceCopyMetadataAtIndex(source, 0, nil),
              let tags = CGImageMetadataCopyTags(metadata) as? [CGImageMetadataTag] else { return [] }
        return tags.map { tag in
            let prefix = CGImageMetadataTagCopyPrefix(tag) as String? ?? ""
            let name = CGImageMetadataTagCopyName(tag) as String? ?? ""
            return "\(prefix):\(name)"
        }
    }

    /// False on a platform without a HEIC encoder (some simulators).
    static var canWriteHEIC: Bool {
        (CGImageDestinationCopyTypeIdentifiers() as? [String] ?? []).contains(UTType.heic.identifier)
    }
}

@Suite("VaultImageEncoder — HEIC becomes JPEG, the rest keeps its bytes")
struct VaultImageEncoderTests {

    @Test(.enabled(if: TestPicture.canWriteHEIC))
    func aHEICPhotoBecomesAJPEGWithTheSamePixelsAndOrientation() throws {
        let heic = try #require(TestPicture.make(.heic, orientation: 6, gps: true))
        #expect(TestPicture.type(of: heic) == UTType.heic.identifier)

        let prepared = VaultImageEncoder.prepare(heic, fileExtension: "heic")

        #expect(prepared.fileExtension == "jpg")
        #expect(TestPicture.type(of: prepared.data) == UTType.jpeg.identifier)
        let properties = TestPicture.properties(of: prepared.data)
        #expect(properties[kCGImagePropertyPixelWidth] as? Int == TestPicture.width)
        #expect(properties[kCGImagePropertyPixelHeight] as? Int == TestPicture.height)
        #expect(properties[kCGImagePropertyOrientation] as? Int == 6, "rotated, not baked")
        #expect(properties[kCGImagePropertyProfileName] as? String == "Display P3")
    }

    @Test(.enabled(if: TestPicture.canWriteHEIC))
    func theLocationDoesNotSurviveTheReencoding() throws {
        let heic = try #require(TestPicture.make(.heic, gps: true))
        #expect(TestPicture.properties(of: heic)[kCGImagePropertyGPSDictionary] != nil,
                "the test picture does carry a position")

        let prepared = VaultImageEncoder.prepare(heic, fileExtension: "heic")

        #expect(TestPicture.properties(of: prepared.data)[kCGImagePropertyGPSDictionary] == nil)
        #expect(!TestPicture.tagNames(of: prepared.data).contains { $0.hasPrefix("exif:GPS") },
                "nor in the XMP view of the metadata")
    }

    @Test(.enabled(if: TestPicture.canWriteHEIC))
    func aTransparentHEICBecomesAPNGRatherThanABlackJPEG() throws {
        let heic = try #require(TestPicture.make(.heic, alpha: true))
        try #require(TestPicture.properties(of: heic)[kCGImagePropertyHasAlpha] as? Bool == true)

        let prepared = VaultImageEncoder.prepare(heic, fileExtension: "heic")

        #expect(prepared.fileExtension == "png")
        #expect(TestPicture.type(of: prepared.data) == UTType.png.identifier)
    }

    @Test func aTIFFObsidianCannotShowBecomesAJPEG() throws {
        let tiff = try #require(TestPicture.make(.tiff, gps: true))
        let prepared = VaultImageEncoder.prepare(tiff, fileExtension: "tiff")
        #expect(prepared.fileExtension == "jpg")
        #expect(TestPicture.properties(of: prepared.data)[kCGImagePropertyGPSDictionary] == nil)
    }

    @Test func aPNGKeepsItsBytes() throws {
        let png = try #require(TestPicture.make(.png))
        #expect(VaultImageEncoder.prepare(png, fileExtension: "png")
                == .init(data: png, fileExtension: "png"))
    }

    @Test func aJPEGKeepsItsBytesAndItsMetadata() throws {
        // The user's own JPEG is not re-encoded: no second lossy pass.
        let jpeg = try #require(TestPicture.make(.jpeg, gps: true))
        #expect(VaultImageEncoder.prepare(jpeg, fileExtension: "jpeg")
                == .init(data: jpeg, fileExtension: "jpg"))
    }

    @Test func theBytesNameTheFormatNotTheLabel() throws {
        let png = try #require(TestPicture.make(.png))
        #expect(VaultImageEncoder.prepare(png, fileExtension: "jpg").fileExtension == "png")
    }

    @Test func bytesImageIOCannotReadAreKeptAsGiven() {
        let svg = Data(#"<svg xmlns="http://www.w3.org/2000/svg"/>"#.utf8)
        #expect(VaultImageEncoder.prepare(svg, fileExtension: "svg")
                == .init(data: svg, fileExtension: "svg"))
    }

    @Test func obsidiansFormatsAreTheOnesItsHelpLists() {
        #expect(VaultImageEncoder.obsidianReadable
                == ["avif", "bmp", "gif", "jpeg", "jpg", "png", "svg", "webp"])
        #expect(!VaultImageEncoder.obsidianReadable.contains("heic"))
    }
}
