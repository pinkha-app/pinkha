import Testing
import Foundation
import UIKit
import ImageIO
import UniformTypeIdentifiers
import PinkhaFFI
import PinkhaCore
@testable import LeafFeature

@MainActor
@Suite("Image blocks — through the view model and the FFI")
struct ImageBlockIntegrationTests {

    private func makeVM() throws -> (LeafViewModel, URL) {
        let db = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_image_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: db.path)
        let vm = LeafViewModel(leafId: try api.createLeaf(title: "Trip"), api: api)
        vm.load()
        return (vm, db)
    }

    private var png: PickedImage {
        let image = UIGraphicsImageRenderer(size: CGSize(width: 40, height: 30)).image { ctx in
            UIColor.systemTeal.setFill()
            ctx.fill(CGRect(x: 0, y: 0, width: 40, height: 30))
        }
        return PickedImage(data: image.pngData() ?? Data(), fileExtension: "png")
    }

    /// An iPhone photo: HEIC, rotated, with a GPS position.
    private var heicPhoto: PickedImage? {
        let image = UIGraphicsImageRenderer(size: CGSize(width: 48, height: 24)).image { ctx in
            UIColor.systemOrange.setFill()
            ctx.fill(CGRect(x: 0, y: 0, width: 48, height: 24))
        }
        guard let cg = image.cgImage else { return nil }
        let output = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(
            output, UTType.heic.identifier as CFString, 1, nil) else { return nil }
        let properties: [CFString: Any] = [
            kCGImagePropertyOrientation: 6,
            kCGImagePropertyGPSDictionary: [kCGImagePropertyGPSLatitude: 38.72,
                                            kCGImagePropertyGPSLatitudeRef: "N"] as [CFString: Any],
        ]
        CGImageDestinationAddImage(destination, cg, properties as CFDictionary)
        guard CGImageDestinationFinalize(destination) else { return nil }
        return PickedImage(data: output as Data, fileExtension: "heic")
    }

    nonisolated private static var canWriteHEIC: Bool {
        (CGImageDestinationCopyTypeIdentifiers() as? [String] ?? []).contains(UTType.heic.identifier)
    }

    @Test(.enabled(if: canWriteHEIC))
    func aHEICPhotoIsStoredAsAJPEGThatTheBlockNames() async throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let photo = try #require(heicPhoto)
        await vm.addImage(photo, afterId: nil)

        guard case .image(let file, _, _) = vm.blocks.last?.content else {
            Issue.record("no image block"); return
        }
        defer { if let url = ImageStorage.url(for: file) { try? FileManager.default.removeItem(at: url) } }
        #expect(file.hasSuffix(".jpg"))
        let url = try #require(ImageStorage.url(for: file))
        let source = try #require(CGImageSourceCreateWithURL(url as CFURL, nil))
        #expect(CGImageSourceGetType(source) as String? == UTType.jpeg.identifier)
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] ?? [:]
        #expect(properties[kCGImagePropertyGPSDictionary] == nil, "no location leaves with a shared leaf")
        #expect(properties[kCGImagePropertyOrientation] as? Int == 6)

        // What Rust stored names the same file.
        let reopened = LeafViewModel(leafId: vm.leafId, api: vm.api)
        reopened.load()
        guard case .image(let stored, _, _) = reopened.blocks.last?.content else {
            Issue.record("no image block after a reopen"); return
        }
        #expect(stored == file)
    }

    @Test func anAddedImageKeepsItsOriginalBytesAndSurvivesAReopen() async throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let picked = png
        await vm.addImage(picked, afterId: nil)

        guard case .image(let file, _, let width) = vm.blocks.last?.content else {
            Issue.record("no image block"); return
        }
        defer { if let url = ImageStorage.url(for: file) { try? FileManager.default.removeItem(at: url) } }
        #expect(width == .full)
        #expect(file.hasSuffix(".png"))
        let url = try #require(ImageStorage.url(for: file))
        #expect(try Data(contentsOf: url) == picked.data, "the original, byte for byte")

        let reopened = LeafViewModel(leafId: vm.leafId, api: vm.api)
        reopened.load()
        #expect(reopened.blocks.last?.content.isImage == true)
    }

    @Test func aThumbnailIsDecodedAtTheRequestedSize() throws {
        let file = try ImageStorage.save(png.data, fileExtension: "png")
        defer { if let url = ImageStorage.url(for: file) { try? FileManager.default.removeItem(at: url) } }
        let thumb = try #require(ImageStorage.thumbnail(for: file, maxPixelSize: 20))
        #expect(max(thumb.size.width * thumb.scale, thumb.size.height * thumb.scale) <= 20)
    }
}
