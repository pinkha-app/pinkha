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

    @Test(.enabled(if: TestPicture.canWriteHEIC))
    func aHEICPhotoIsStoredAsAJPEGThatTheBlockNames() async throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let photo = PickedImage(data: try #require(TestPicture.iPhonePhoto()), fileExtension: "heic")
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
        #expect(!TestPicture.hasLocation(try Data(contentsOf: url)), "no location leaves with a shared leaf")
        #expect(properties[kCGImagePropertyOrientation] as? Int == 6)

        // What Rust stored names the same file.
        let reopened = LeafViewModel(leafId: vm.leafId, api: vm.api)
        reopened.load()
        guard case .image(let stored, _, _) = reopened.blocks.last?.content else {
            Issue.record("no image block after a reopen"); return
        }
        #expect(stored == file)
    }

    @Test func aJPEGFromFilesIsStoredWithoutItsLocationAndWithItsPixels() async throws {
        let (vm, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        let jpeg = try #require(TestPicture.make(.jpeg, gps: true, city: true))
        await vm.addImage(PickedImage(data: jpeg, fileExtension: "jpg"), afterId: nil)

        guard case .image(let file, _, _) = vm.blocks.last?.content else {
            Issue.record("no image block"); return
        }
        defer { if let url = ImageStorage.url(for: file) { try? FileManager.default.removeItem(at: url) } }
        #expect(file.hasSuffix(".jpg"))
        let stored = try Data(contentsOf: try #require(ImageStorage.url(for: file)))
        #expect(!TestPicture.hasLocation(stored))
        #expect(TestPicture.pixels(of: stored) == TestPicture.pixels(of: jpeg), "not recompressed")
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

    @Test func aFreeWidthIsStoredAndUndone() async throws {
        let (author, db) = try makeVM(); defer { try? FileManager.default.removeItem(at: db) }
        await author.addImage(png, afterId: nil)
        // A fresh editor: within one run-loop turn, UndoManager would group
        // the insertion with the resize and undo both.
        let vm = LeafViewModel(leafId: author.leafId, api: author.api)
        vm.load()
        let block = try #require(vm.blocks.last)
        guard case .image(let file, _, _) = block.content else { Issue.record("no image block"); return }
        defer { if let url = ImageStorage.url(for: file) { try? FileManager.default.removeItem(at: url) } }

        let resized = BlockContentFfi.image(file: file, caption: [], width: ImageWidthFfi(pixels: 300))
        vm.convertBlockContent(id: block.id, to: resized)
        let reopened = LeafViewModel(leafId: vm.leafId, api: vm.api)
        reopened.load()
        #expect(reopened.blocks.last?.content == resized)

        vm.undo()
        #expect(vm.blocks.last?.content == block.content)
    }

    /// « une margin bottom inexpliquée »: what stands between the paragraphs
    /// around a picture is the picture, and nothing else.
    @Test func aPictureWithoutACaptionTakesOnlyItsOwnHeight() async throws {
        let (file, sizing) = try storeScreenshot()
        defer { if let url = ImageStorage.url(for: file) { try? FileManager.default.removeItem(at: url) } }
        let column: CGFloat = 402 - 2 * ReaderTypographyOverrides(LeafReaderSettings()).pageMargin

        let bare = try await heightBetweenParagraphs(around: imageBlock(file, caption: ""))
        let picture = sizing.size(of: .full, inColumn: column).height
        #expect(abs(bare - picture) <= 1, "\(bare) pt for a picture of \(picture) pt")
        #expect(picture <= ImageSizing.currentScreenHeight * ImageSizing.screenShare + 1)

        let captioned = try await heightBetweenParagraphs(around: imageBlock(file, caption: "Lisbon"))
        #expect(captioned > bare + 10, "a caption does take a line: \(captioned - bare) pt")
    }

    /// Decoded for its longer side at the column's width, a portrait
    /// screenshot came out 498 pixels wide and was stretched over 1083.
    @Test func aTallPictureIsDecodedAsLargeAsItIsShown() throws {
        let (file, sizing) = try storeScreenshot()
        defer { if let url = ImageStorage.url(for: file) { try? FileManager.default.removeItem(at: url) } }
        let shown = sizing.size(of: .full, inColumn: 362)
        let pixels = ImageRowView.decodedPixels(for: sizing, column: 362, scale: 3)
        let decoded = try #require(ImageStorage.thumbnail(for: file, maxPixelSize: CGFloat(pixels)))
        #expect(decoded.size.width * decoded.scale >= shown.width * 3 - 1)
    }

    @Test func theSizeReadFromTheHeaderIsTheRightWayUp() throws {
        let data = try #require(TestPicture.make(.jpeg, gps: false, city: false))
        let file = try ImageStorage.save(data, fileExtension: "jpg")
        defer { if let url = ImageStorage.url(for: file) { try? FileManager.default.removeItem(at: url) } }
        let size = try #require(ImageStorage.pixelSize(for: file))
        let shown = try #require(ImageStorage.thumbnail(for: file, maxPixelSize: 4096))
        #expect(size.width / size.height == shown.size.width / shown.size.height)
        #expect(ImageStorage.pixelSize(for: "absent.png") == nil)
    }

    private func storeScreenshot() throws -> (String, ImageSizing) {
        let picture = try #require(UITestImageSeed.phoneScreenshot())
        let file = try ImageStorage.save(picture.data, fileExtension: "png")
        let size = try #require(ImageStorage.pixelSize(for: file))
        #expect(size == CGSize(width: 1206, height: 2622))
        return (file, ImageSizing(picture: size, screenHeight: ImageSizing.currentScreenHeight))
    }

    private func imageBlock(_ file: String, caption: String) -> EditableBlock {
        let spans = caption.isEmpty ? [] : [InlineTextFfi(content: caption, styles: [])]
        return EditableBlock(id: UUID().uuidString, content: .image(file: file, caption: spans, width: .full),
                             spans: spans, done: false)
    }

    private func heightBetweenParagraphs(around block: EditableBlock) async throws -> CGFloat {
        let page = await RenderedBlocks(.leaf, blocks: [textBlock("Above"), block, textBlock("Below")],
                                  settings: LeafReaderSettings())
        defer { page.close() }
        return try page.text(containing: "Below").frame.minY - page.text(containing: "Above").frame.maxY
    }

    @Test func aThumbnailIsDecodedAtTheRequestedSize() throws {
        let file = try ImageStorage.save(png.data, fileExtension: "png")
        defer { if let url = ImageStorage.url(for: file) { try? FileManager.default.removeItem(at: url) } }
        let thumb = try #require(ImageStorage.thumbnail(for: file, maxPixelSize: 20))
        #expect(max(thumb.size.width * thumb.scale, thumb.size.height * thumb.scale) <= 20)
    }
}
