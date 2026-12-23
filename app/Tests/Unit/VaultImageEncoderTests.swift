import Testing
import Foundation
import ImageIO
import UniformTypeIdentifiers
@testable import PinkhaCore

@Suite("VaultImageEncoder — HEIC becomes JPEG, the rest keeps its bytes")
struct VaultImageEncoderTests {

    @Test(.enabled(if: TestPicture.canWriteHEIC))
    func aHEICPhotoBecomesAJPEGWithTheSamePixelsAndOrientation() throws {
        let heic = try #require(TestPicture.make(.heic, orientation: 6, gps: true))
        #expect(TestPicture.type(of: heic) == UTType.heic.identifier)

        let prepared = try VaultImageEncoder.prepare(heic, fileExtension: "heic")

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
        let heic = try #require(TestPicture.make(.heic, gps: true, city: true))
        #expect(TestPicture.hasLocation(heic), "the test picture does carry a position")

        let prepared = try VaultImageEncoder.prepare(heic, fileExtension: "heic")

        #expect(TestPicture.properties(of: prepared.data)[kCGImagePropertyGPSDictionary] == nil)
        #expect(!TestPicture.tagNames(of: prepared.data).contains { $0.hasPrefix("exif:GPS") },
                "nor in the XMP view of the metadata")
        #expect(!TestPicture.tagNames(of: prepared.data).contains("photoshop:City"))
        #expect(TestPicture.tagNames(of: prepared.data).contains("dc:subject"), "keywords stay")
    }

    @Test(.enabled(if: TestPicture.canWriteHEIC))
    func aTransparentHEICBecomesAPNGRatherThanABlackJPEG() throws {
        let heic = try #require(TestPicture.make(.heic, alpha: true))
        try #require(TestPicture.properties(of: heic)[kCGImagePropertyHasAlpha] as? Bool == true)

        let prepared = try VaultImageEncoder.prepare(heic, fileExtension: "heic")

        #expect(prepared.fileExtension == "png")
        #expect(TestPicture.type(of: prepared.data) == UTType.png.identifier)
    }

    @Test func aTIFFObsidianCannotShowBecomesAJPEGWithoutLocation() throws {
        let tiff = try #require(TestPicture.make(.tiff, gps: true, city: true))
        let prepared = try VaultImageEncoder.prepare(tiff, fileExtension: "tiff")
        #expect(prepared.fileExtension == "jpg")
        #expect(!TestPicture.hasLocation(prepared.data))
    }

    // ── Kept formats: same bytes, unless they say where they were taken ──

    @Test func aPNGWithoutLocationKeepsItsBytes() throws {
        let png = try #require(TestPicture.make(.png))
        #expect(try VaultImageEncoder.prepare(png, fileExtension: "png")
                == .init(data: png, fileExtension: "png"))
    }

    @Test func aJPEGWithoutLocationKeepsItsBytes() throws {
        let jpeg = try #require(TestPicture.make(.jpeg, orientation: 3))
        #expect(try VaultImageEncoder.prepare(jpeg, fileExtension: "jpeg")
                == .init(data: jpeg, fileExtension: "jpg"))
    }

    @Test func aJPEGLosesItsLocationWithoutBeingRecompressed() throws {
        let jpeg = try #require(TestPicture.make(.jpeg, orientation: 6, gps: true, city: true))
        try #require(TestPicture.hasLocation(jpeg))

        let prepared = try VaultImageEncoder.prepare(jpeg, fileExtension: "jpg")

        #expect(prepared.fileExtension == "jpg", "still a JPEG: rewritten in place")
        #expect(TestPicture.type(of: prepared.data) == UTType.jpeg.identifier)
        #expect(!TestPicture.hasLocation(prepared.data))
        #expect(TestPicture.pixels(of: prepared.data) == TestPicture.pixels(of: jpeg),
                "the same compressed pixels decode to the same bitmap")
        let properties = TestPicture.properties(of: prepared.data)
        #expect(properties[kCGImagePropertyOrientation] as? Int == 6)
        #expect(properties[kCGImagePropertyProfileName] as? String == "Display P3")
        #expect(TestPicture.tagNames(of: prepared.data).contains("dc:subject"), "keywords stay")
    }

    @Test func aCityWithoutGPSIsALocationToo() throws {
        let jpeg = try #require(TestPicture.make(.jpeg, city: true))
        try #require(TestPicture.properties(of: jpeg)[kCGImagePropertyGPSDictionary] == nil)
        #expect(TestPicture.hasLocation(jpeg))

        let prepared = try VaultImageEncoder.prepare(jpeg, fileExtension: "jpg")

        #expect(!TestPicture.tagNames(of: prepared.data).contains("photoshop:City"))
        #expect(TestPicture.pixels(of: prepared.data) == TestPicture.pixels(of: jpeg))
    }

    @Test func aPNGWithLocationIsRewrittenWithIdenticalPixels() throws {
        // ImageIO's in-place copy leaves a PNG's eXIf GPS behind; PNG is
        // lossless, so writing it again keeps every pixel.
        let png = try #require(TestPicture.make(.png, orientation: 6, gps: true))

        let prepared = try VaultImageEncoder.prepare(png, fileExtension: "png")

        #expect(prepared.fileExtension == "png")
        #expect(!TestPicture.hasLocation(prepared.data))
        #expect(TestPicture.pixels(of: prepared.data) == TestPicture.pixels(of: png))
        #expect(TestPicture.properties(of: prepared.data)[kCGImagePropertyOrientation] as? Int == 6)
    }

    @Test func aGIFWithLocationBecomesAPNGWithIdenticalPixels() throws {
        let gif = try #require(TestPicture.make(.gif, gps: true))
        try #require(TestPicture.hasLocation(gif))

        let prepared = try VaultImageEncoder.prepare(gif, fileExtension: "gif")

        #expect(prepared.fileExtension == "png")
        #expect(!TestPicture.hasLocation(prepared.data))
        #expect(TestPicture.pixels(of: prepared.data) == TestPicture.pixels(of: gif))
    }

    @Test func anAnimatedGIFWithLocationKeepsEveryFrameAndItsPace() throws {
        let gif = try #require(TestPicture.make(.gif, gps: true, frames: 3))
        try #require(TestPicture.hasLocation(gif))

        let prepared = try VaultImageEncoder.prepare(gif, fileExtension: "gif")

        #expect(prepared.fileExtension == "png")
        #expect(!TestPicture.hasLocation(prepared.data))
        #expect(TestPicture.frameCount(of: prepared.data) == 3)
        for frame in 0..<3 {
            #expect(TestPicture.pixels(of: prepared.data, frame: frame)
                    == TestPicture.pixels(of: gif, frame: frame), "frame \(frame)")
        }
        let png = TestPicture.properties(of: prepared.data, frame: 1)[kCGImagePropertyPNGDictionary]
            as? [CFString: Any]
        #expect((png?[kCGImagePropertyAPNGDelayTime] as? Double).map { abs($0 - 0.25) < 0.01 } == true)
    }

    @Test(.enabled(if: TestPicture.canWriteAVIF))
    func anAVIFWithLocationBecomesAPNGWithIdenticalPixels() throws {
        let type = try #require(UTType("public.avif"))
        let avif = try #require(TestPicture.make(type, gps: true))
        let prepared = try VaultImageEncoder.prepare(avif, fileExtension: "avif")
        #expect(prepared.fileExtension == "png")
        #expect(!TestPicture.hasLocation(prepared.data))
        #expect(TestPicture.pixels(of: prepared.data) == TestPicture.pixels(of: avif))
    }

    @Test func theBytesNameTheFormatNotTheLabel() throws {
        let png = try #require(TestPicture.make(.png))
        #expect(try VaultImageEncoder.prepare(png, fileExtension: "jpg").fileExtension == "png")
    }

    @Test func bytesImageIOCannotReadAreKeptAsGiven() throws {
        let svg = Data(#"<svg xmlns="http://www.w3.org/2000/svg"/>"#.utf8)
        #expect(try VaultImageEncoder.prepare(svg, fileExtension: "svg")
                == .init(data: svg, fileExtension: "svg"))
    }

    @Test func obsidiansFormatsAreTheOnesItsHelpLists() {
        #expect(VaultImageEncoder.obsidianReadable
                == ["avif", "bmp", "gif", "jpeg", "jpg", "png", "svg", "webp"])
        #expect(!VaultImageEncoder.obsidianReadable.contains("heic"))
    }

    @Test func locationTagsAreGPSAndTheTextualPlaceFields() {
        #expect(ImageLocation.isLocation(prefix: "exif", name: "GPSLatitude"))
        #expect(ImageLocation.isLocation(prefix: "photoshop", name: "City"))
        #expect(ImageLocation.isLocation(prefix: "Iptc4xmpCore", name: "Location"))
        #expect(!ImageLocation.isLocation(prefix: "exif", name: "DateTimeOriginal"))
        #expect(!ImageLocation.isLocation(prefix: "dc", name: "subject"))
    }
}

@Suite("CoverImageStorage — covers follow the image rules")
struct CoverImageStorageTests {

    @Test(.enabled(if: TestPicture.canWriteHEIC))
    func aHEICCoverIsStoredAsAJPEGWithoutLocation() throws {
        let heic = try #require(TestPicture.make(.heic, orientation: 6, gps: true))
        let base = "cover-test-\(UUID().uuidString)"

        let name = try CoverImageStorage.save(heic, baseName: base, fileExtension: "heic")
        let url = try CoverImageStorage.directory().appendingPathComponent(name)
        defer { try? FileManager.default.removeItem(at: url) }

        #expect(name == base + ".jpg")
        let stored = try Data(contentsOf: url)
        #expect(TestPicture.type(of: stored) == UTType.jpeg.identifier)
        #expect(!TestPicture.hasLocation(stored))
        #expect(TestPicture.properties(of: stored)[kCGImagePropertyOrientation] as? Int == 6)
    }

    @Test func aJPEGCoverLosesItsLocationAndKeepsItsPixels() throws {
        let jpeg = try #require(TestPicture.make(.jpeg, gps: true))
        let name = try CoverImageStorage.save(jpeg, baseName: "a/b-\(UUID().uuidString)",
                                              fileExtension: "jpg")
        let url = try CoverImageStorage.directory().appendingPathComponent(name)
        defer { try? FileManager.default.removeItem(at: url) }

        #expect(!name.contains("/"), "a slash cannot be part of a file name")
        let stored = try Data(contentsOf: url)
        #expect(!TestPicture.hasLocation(stored))
        #expect(TestPicture.pixels(of: stored) == TestPicture.pixels(of: jpeg))
    }
}
