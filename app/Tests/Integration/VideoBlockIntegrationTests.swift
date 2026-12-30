import AVFoundation
import Foundation
@testable import PinkhaCore
import PinkhaFFI
import PinkhaRichText
import Testing
import UIKit
import UniformTypeIdentifiers
@testable import LeafFeature

@Suite("Video blocks — through the view model and the FFI")
@MainActor
struct VideoBlockIntegrationTests {
    private let api: PinkhaApi
    private let vm: LeafViewModel

    init() throws {
        let path = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_video_\(UUID().uuidString).db").path
        api = try PinkhaApi(dbPath: path)
        vm = LeafViewModel(leafId: try api.createLeaf(title: "Walk"), api: api)
        vm.load()
    }

    private func addedVideo(_ vm: LeafViewModel) throws -> (file: String, url: URL) {
        guard case .video(let file, _) = vm.blocks.last?.content else {
            throw CocoaError(.fileNoSuchFile)
        }
        return (file, try #require(ImageStorage.url(for: file)))
    }

    @Test func aVideoIsKeptWithItsNameAndNamedByTheLeaf() async throws {
        let source = try await UITestVideoSeed.write(named: "River walk.mov")
        await vm.addVideo(source, afterId: nil)
        #expect(vm.errorMessage == nil)
        let (file, url) = try addedVideo(vm)
        defer { try? FileManager.default.removeItem(at: url) }
        #expect(file.hasPrefix("River walk-") && file.hasSuffix(".mov"))
        #expect(videoTitle(file: file) == "River walk")
        #expect(FileManager.default.contentsEqual(atPath: source.path, andPath: url.path), "copied as it is")

        let reopened = LeafViewModel(leafId: vm.leafId, api: api)
        reopened.load()
        #expect(reopened.blocks.last?.content == .video(file: file, width: .full))

        let poster = try #require(await VideoPoster(of: file, maxPixelSize: 400))
        #expect(poster.size == CGSize(width: 640, height: 360))
        #expect(abs(poster.seconds - 4) < 0.2)
        #expect(poster.image != nil)
    }

    @Test func aCopiedVideoIsGivenAsAFile() async throws {
        await vm.addVideo(try await UITestVideoSeed.write(named: "Copied.mov"), afterId: nil)
        let (_, url) = try addedVideo(vm)
        defer { try? FileManager.default.removeItem(at: url) }
        vm.copyBlock(id: try #require(vm.blocks.last?.id), to: .general)
        let pasted = try #require(BlocksPasteboard.take(.movie))
        #expect(pasted.data == nil, "a video is not read in memory")
        await vm.pasteFile(pasted, afterId: nil)
        try #require(vm.blocks.count == 2, "\(vm.errorMessage ?? "no error said")")
        let (_, copy) = try addedVideo(vm)
        defer { try? FileManager.default.removeItem(at: copy) }
        #expect(copy != url)
        #expect(FileManager.default.contentsEqual(atPath: copy.path, andPath: url.path))
    }

    @Test func whereAVideoWasTakenIsLeftOut() async throws {
        let source = try await UITestVideoSeed.write(named: "Home.mov", location: "+48.8566+002.3522/")
        #expect(try await VideoStorage.hasLocation(AVURLAsset(url: source)), "the test has a place to remove")
        await vm.addVideo(source, afterId: nil)
        let (_, url) = try addedVideo(vm)
        defer { try? FileManager.default.removeItem(at: url) }
        let kept = AVURLAsset(url: url)
        #expect(try await !VideoStorage.hasLocation(kept))
        #expect(try await abs(kept.load(.duration).seconds - 4) < 0.2)
    }

    @Test func aFileThatIsNoVideoIsRefusedAndNothingIsAdded() async throws {
        let source = FileManager.default.temporaryDirectory.appendingPathComponent("not-\(UUID().uuidString).mp4")
        try Data("words".utf8).write(to: source)
        await vm.addVideo(source, afterId: nil)
        #expect(vm.blocks.isEmpty)
        #expect(vm.errorMessage != nil)
    }

    @Test func aCopiedVideoIsPastedAsItsBlockAndAsItsFile() async throws {
        await vm.addVideo(try await UITestVideoSeed.write(named: "Clip.mov", seconds: 1), afterId: nil)
        let (file, url) = try addedVideo(vm)
        defer { try? FileManager.default.removeItem(at: url) }
        let pasteboard = UIPasteboard.withUniqueName()
        defer { UIPasteboard.remove(withName: pasteboard.name) }
        #expect(vm.copyBlock(id: vm.blocks[0].id, to: pasteboard))
        #expect(pasteboard.itemProviders.first?.hasItemConformingToTypeIdentifier(UTType.movie.identifier) == true)
        #expect(vm.pasteFromBoard(pasteboard, at: vm.blocks[0].id))
        #expect(vm.blocks.map(\.content) == [.video(file: file, width: .full), .video(file: file, width: .full)])
    }

    @Test func aSharedLeafCarriesItsVideo() async throws {
        await vm.addVideo(try await UITestVideoSeed.write(named: "Clip.mov", seconds: 1), afterId: nil)
        let (_, url) = try addedVideo(vm)
        let original = try Data(contentsOf: url)
        let shared = try LeafSharing.makeBundle(api: api, leafId: vm.leafId, title: "Walk")
        defer { try? FileManager.default.removeItem(at: shared.file.deletingLastPathComponent()) }
        #expect(shared.leftOut.isEmpty)
        try FileManager.default.removeItem(at: url)

        let copy = LeafViewModel(leafId: try LeafSharing.importBundle(api: api, from: shared.file), api: api)
        copy.load()
        let received = try addedVideo(copy)
        defer { try? FileManager.default.removeItem(at: received.url) }
        #expect(videoTitle(file: received.file) == "Clip")
        #expect(try Data(contentsOf: received.url) == original)
    }

    @Test func aVideoAndAPDFAreBackedUpLikeAPicture() {
        for name in ["Clip-0a1b2c3d.mov", "Clip-0a1b2c3d.mp4", "Report-0a1b2c3d.pdf"] {
            #expect(CoverBackup.canonicalName(name) == name)
        }
    }
}
