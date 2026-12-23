import Testing
import Foundation
import PinkhaFFI
import PinkhaCore
import PinkhaComposer
@testable import BookFeature
@testable import LeafFeature
@testable import Pinkha

/// #542: a leaf and its row have one name, on the screens as in the library,
/// and binding a leaf to another book moves it.
@MainActor
@Suite("A leaf and its book — integration via real FFI")
struct LeafBookLinkIntegrationTests {

    private struct Library {
        let api: PinkhaApi
        let bookId: String
        let nameColumn: String
        let leafId: String
    }

    private func library() throws -> Library {
        let api = try PinkhaApi(dbPath: ":memory:")
        let bookId = try api.createBook(title: "Book")
        let nameColumn = try addColumn("Name", type: "Title", to: bookId, api: api)
        let leafId = try api.createLeaf(title: "Alpha")
        _ = try api.attachLeafToBook(bookId: bookId, leafId: leafId, valuesJson: "{}")
        return Library(api: api, bookId: bookId, nameColumn: nameColumn, leafId: leafId)
    }

    private func addColumn(_ name: String, type: String, to bookId: String, api: PinkhaApi) throws -> String {
        let id = UUID().uuidString.lowercased()
        try api.addProperty(
            bookId: bookId, propertyJson: #"{"id":"\#(id)","name":"\#(name)","type_":"\#(type)"}"#)
        return id
    }

    private func names(_ vm: BookViewModel, column: String) -> [String] {
        vm.entries.map { $0.values[column]?.displayText ?? "" }
    }

    @Test func aTitleSavedInTheEditorReachesTheOpenBook() throws {
        let library = try library()
        let book = BookViewModel(bookId: library.bookId, api: library.api)
        book.load()
        #expect(names(book, column: library.nameColumn) == ["Alpha"])

        let leaf = LeafViewModel(leafId: library.leafId, api: library.api)
        leaf.load()
        leaf.title = "Beta [2]"
        leaf.saveTitle()

        book.load()
        #expect(names(book, column: library.nameColumn) == ["Beta [2]"])
        #expect(book.pageOrder.stops.map(\.title) == ["Beta [2]"], "the page turn announces it too")
    }

    @Test func aNameTypedInTheRowRenamesTheLeafAndSaysSo() async throws {
        let library = try library()
        let book = BookViewModel(bookId: library.bookId, api: library.api)
        book.load()
        let row = try #require(book.entries.first)

        var announced: [String] = []
        let token = NotificationCenter.default.addObserver(
            forName: Composer.docTitleChangedNotification, object: nil, queue: nil
        ) { note in
            if let id = note.userInfo?["leafId"] as? String { announced.append(id) }
        }
        defer { NotificationCenter.default.removeObserver(token) }

        book.updateCell(
            entryId: row.id, propertyId: library.nameColumn,
            value: .title([InlineTextFfi(content: "Gamma", styles: [])]))
        #expect(try library.api.getLeafMeta(id: library.leafId).titlePlain == "Gamma")
        #expect(announced.contains(library.leafId))
    }

    @Test func thePreviewNamesTheCurrentBookAndWhatStaysBehind() throws {
        let library = try library()
        let mood = try addColumn("Mood", type: "Text", to: library.bookId, api: library.api)
        let url = try addColumn("Source", type: "Url", to: library.bookId, api: library.api)
        let row = try #require(try library.api.getBook(id: library.bookId).entries.first)
        try library.api.updateEntry(
            bookId: library.bookId, entryId: row.id,
            valuesJson: #"{"\#(mood)":{"Text":"Calm"},"\#(url)":{"Url":"https://example.com"}}"#)

        let other = try library.api.createBook(title: "Other")
        _ = try addColumn("Name", type: "Title", to: other, api: library.api)
        let landing = try addColumn("Source", type: "Url", to: other, api: library.api)

        #expect(try library.api.booksOfLeaf(leafId: library.leafId).map(\.id) == [library.bookId])
        let preview = try library.api.previewBinding(bookId: other, leafId: library.leafId)
        #expect(!preview.alreadyBound)
        #expect(preview.values == [landing: .url("https://example.com")])
        #expect(preview.leftBehind.map(\.line) == ["Mood: Calm"])
        #expect(try library.api.previewBinding(bookId: library.bookId, leafId: library.leafId).alreadyBound)

        _ = try library.api.attachLeafToBook(bookId: other, leafId: library.leafId, valuesJson: "{}")
        #expect(try library.api.booksOfLeaf(leafId: library.leafId).map(\.id) == [other])
        let left = BookViewModel(bookId: library.bookId, api: library.api)
        left.load()
        #expect(left.entries.isEmpty)
    }

    @Test func aTickedBoxLeftBehindIsShown() {
        let cell = LeafBindingPreview.LeftBehind(column: "Done", value: .checkbox(true))
        #expect(cell.line == "Done: ✓")
    }
}
