import Foundation
import Testing
import PinkhaCore
import PinkhaFFI
@testable import BookFeature
@testable import LeafFeature

/// #673: the leaf's screen and the book's settings, through the real FFI.
@MainActor
@Suite("The properties of a leaf — integration via real FFI")
struct LeafPropertiesIntegrationTests {

    private struct Library {
        let api: PinkhaApi
        let bookId: String
        let publication: String
        let topics: String
        let leaf: LeafViewModel
    }

    private func library() throws -> Library {
        let api = try PinkhaApi(dbPath: ":memory:")
        let bookId = try api.createBook(title: "Journal")
        func add(_ name: String, _ type: String) throws -> String {
            let id = UUID().uuidString.lowercased()
            try api.addProperty(bookId: bookId, propertyJson: #"{"id":"\#(id)","name":"\#(name)","type_":\#(type)}"#)
            return id
        }
        _ = try add("Name", #""Title""#)
        let publication = try add("Publication", #""Date""#)
        let topics = try add("Topics", #"{"SelectionMultiple":["Time","Trust"]}"#)
        let leafId = try api.createLeafInBook(
            bookId: bookId, title: "Tempo",
            valuesJson: #"{"\#(publication)":{"Date":"2019-09-30T12:09:00.000+02:00"}}"#)
        let leaf = LeafViewModel(leafId: leafId, api: api)
        leaf.load()
        return Library(api: api, bookId: bookId, publication: publication, topics: topics, leaf: leaf)
    }

    private func shown(_ leaf: LeafViewModel) -> [String] {
        leaf.properties?.shownCells.map(\.property.name) ?? []
    }

    @Test func aLeafOpensWithItsProperties() throws {
        let library = try library()
        #expect(shown(library.leaf) == ["Publication"])
        #expect(library.leaf.properties?.moreCount == 1)
        #expect(library.leaf.properties?.shownPublishDate == library.leaf.createdAt)
    }

    @Test func anEditedCellShowsAndCanBeUndone() throws {
        let library = try library()
        let leaf = library.leaf
        leaf.saveProperty(id: library.topics, value: .selectionMultiple(["Trust"]))
        #expect(leaf.errorMessage == nil)
        #expect(shown(leaf) == ["Publication", "Topics"])
        #expect(leaf.properties?.cells.first?.value == .date("2019-09-30T12:09:00.000+02:00"))
        leaf.undoMgr.undo()
        #expect(shown(leaf) == ["Publication"])
    }

    @Test func theColumnThatDatesTheBookDatesTheLeaf() throws {
        let library = try library()
        _ = try library.api.setPublishedAtSource(bookId: library.bookId, propertyId: library.publication)
        library.leaf.refreshProperties()
        #expect(library.leaf.properties?.publishedAt == nil)
        library.leaf.saveProperty(id: library.publication, value: .date("2020-01-02"))
        #expect(library.leaf.publishedAt.hasPrefix("2020-01-02"))
    }

    @Test func theBooksSettingsReachTheLeaf() throws {
        let library = try library()
        let book = BookViewModel(bookId: library.bookId, api: library.api)
        book.load()
        book.setProperty(id: library.publication, inLeaf: .never)
        book.setProperty(id: library.topics, inLeaf: .always)
        library.leaf.refreshProperties()
        #expect(shown(library.leaf) == ["Topics"])

        book.setHidesPropertiesInLeaves(true)
        library.leaf.refreshProperties()
        #expect(library.leaf.properties?.showsNothing == true)

        let reopened = BookViewModel(bookId: library.bookId, api: library.api)
        reopened.load()
        #expect(reopened.hidesPropertiesInLeaves)
        #expect(reopened.properties.first { $0.id == library.topics }?.inLeaf == .always)
    }

    @Test func aLeafGainsAndLosesItsRowWithItsBook() throws {
        let library = try library()
        let loose = LeafViewModel(leafId: try library.api.createLeaf(title: "Loose"), api: library.api)
        loose.load()
        #expect(loose.properties?.showsNothing == true)
        _ = try library.api.attachLeafToBook(bookId: library.bookId, leafId: loose.leafId, valuesJson: "{}")
        loose.refreshProperties()
        #expect(loose.properties?.row?.bookId == library.bookId)
    }
}
