import Testing
import Foundation
import UIKit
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

    @Test func anAddedImageKeepsItsOriginalBytesAndSurvivesAReopen() throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let picked = png
        vm.addImage(picked, afterId: nil)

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
