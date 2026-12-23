import Testing
import Foundation
import UIKit
import UniformTypeIdentifiers
import PinkhaFFI
import PinkhaCore
@testable import LeafFeature
@testable import BookFeature
@testable import Pinkha

@MainActor
@Suite("Cover image — save and persistence via VM")
struct CoverImageTests {

    private func makeVM() throws -> (LeafViewModel, URL) {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_cover_\(UUID().uuidString).db")
        let api = try PinkhaApi(dbPath: tmp.path)
        let leafId = try api.createLeaf(title: "Cover")
        return (LeafViewModel(leafId: leafId, api: api), tmp)
    }

    private func cleanup(_ url: URL) {
        try? FileManager.default.removeItem(at: url)
        try? FileManager.default.removeItem(at: url.appendingPathExtension("wal"))
        try? FileManager.default.removeItem(at: url.appendingPathExtension("shm"))
    }

    @Test func saveCoverStringPersists() throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        vm.load()
        vm.saveCover("cover.forest")
        #expect(vm.cover == "cover.forest")
        vm.load()
        #expect(vm.cover == "cover.forest")
    }

    @Test func saveCoverNilClearsIt() throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        vm.load()
        vm.saveCover("cover.ocean")
        #expect(vm.cover == "cover.ocean")
        vm.saveCover(nil)
        #expect(vm.cover == nil)
        vm.load()
        #expect(vm.cover == nil)
    }

    @Test(.enabled(if: TestPicture.canWriteHEIC))
    func aHEICCoverIsStoredAsAJPEGWithoutLocation() async throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        vm.load()
        await vm.saveCoverImage(data: try #require(TestPicture.iPhonePhoto()), fileExtension: "heic")

        let cover = try #require(vm.cover)
        let file = try CoverImageStorage.directory().appendingPathComponent(cover)
        defer { try? FileManager.default.removeItem(at: file) }
        #expect(cover.hasSuffix(".jpg"))
        let stored = try Data(contentsOf: file)
        #expect(TestPicture.type(of: stored) == UTType.jpeg.identifier)
        #expect(!TestPicture.hasLocation(stored))
        vm.load()
        #expect(vm.cover == cover, "Rust stored the same name")
    }

    @Test func aSecondPhotoReplacesTheFirstAndUndoBringsItBack() async throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        vm.load()
        let first = try #require(TestPicture.make(.jpeg, gps: false, city: false))
        let second = try #require(UITestImageSeed.phoneScreenshot()).data
        await vm.saveCoverImage(data: first)
        let firstName = try #require(vm.cover)
        // Same type, so the same extension: only the name can tell them apart.
        await vm.saveCoverImage(data: try #require(UIImage(data: second)?.jpegData(compressionQuality: 0.5)))
        let secondName = try #require(vm.cover)
        let covers = try CoverImageStorage.directory()
        defer { for name in [firstName, secondName] { try? FileManager.default.removeItem(at: covers.appendingPathComponent(name)) } }

        #expect(secondName != firstName, "the header reloads a cover when its name changes")
        vm.undo()
        #expect(vm.cover == firstName)
        #expect(try Data(contentsOf: covers.appendingPathComponent(firstName)) == first)
    }

    @Test func aBookCoverLosesItsLocationAndKeepsItsPixels() async throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_book_cover_\(UUID().uuidString).db")
        defer { cleanup(tmp) }
        let api = try PinkhaApi(dbPath: tmp.path)
        let book = BookViewModel(bookId: try api.createBook(title: "Trips"), api: api)
        let jpeg = try #require(TestPicture.make(.jpeg, gps: true, city: true))

        await book.saveCoverFromData(jpeg)

        let cover = try #require(book.cover)
        let file = try CoverImageStorage.directory().appendingPathComponent(cover)
        defer { try? FileManager.default.removeItem(at: file) }
        #expect(cover.hasSuffix(".jpg"))
        let stored = try Data(contentsOf: file)
        #expect(!TestPicture.hasLocation(stored))
        #expect(TestPicture.pixels(of: stored) == TestPicture.pixels(of: jpeg), "not recompressed")
    }

    @Test func saveCoverImageWritesFileAndUpdatesCover() async throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        vm.load()
        // Minimal test PNG (1×1 transparent pixel)
        let png = Data([
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
            0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
            0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
            0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41,
            0x54, 0x78, 0x9C, 0x62, 0x00, 0x01, 0x00, 0x00,
            0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
            0x42, 0x60, 0x82
        ])
        await vm.saveCoverImage(data: png, fileExtension: "png")
        #expect(vm.cover?.hasSuffix(".png") == true)
        #expect(vm.errorMessage == nil)
    }

    @Test func saveCoverImageWithDefaultJpgExtension() async throws {
        let (vm, url) = try makeVM(); defer { cleanup(url) }
        vm.load()
        let data = Data([0xFF, 0xD8, 0xFF, 0xE0]) // JPEG header, sufficient for the test
        await vm.saveCoverImage(data: data)
        #expect(vm.cover?.hasSuffix(".jpg") == true)
    }
}
