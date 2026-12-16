import Testing
import Foundation
import PinkhaFFI
import PinkhaCore
@testable import BookFeature

/// The Books tab's sort, through the store and the real FFI: Rust sorts,
/// Swift only asks.
@MainActor
@Suite("Books tab sort — integration via real FFI")
struct BooksTabSortTests {

    private func makeStore(at db: URL) throws -> PinkhaStore {
        PinkhaStore(api: try PinkhaApi(dbPath: db.path))
    }

    private func tempDB() -> URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha_books_sort_\(UUID().uuidString).db")
    }

    private func cleanup(_ db: URL) {
        for suffix in ["", "-wal", "-shm"] {
            try? FileManager.default.removeItem(atPath: db.path + suffix)
        }
    }

    private func titles(_ store: PinkhaStore, _ key: BooksSortKey, ascending: Bool) -> [String] {
        store.sortedBooks(by: key.ffi, ascending: ascending).map(\.titlePlain)
    }

    @Test func nameSortsLikeAReader() throws {
        let db = tempDB()
        defer { cleanup(db) }
        let store = try makeStore(at: db)
        let api = try #require(store.api)
        for title in ["Zèbre", "Abricot", "Été"] { _ = try api.createBook(title: title) }
        store.load()

        #expect(titles(store, .name, ascending: true) == ["Abricot", "Été", "Zèbre"])
        #expect(titles(store, .name, ascending: false) == ["Zèbre", "Été", "Abricot"])
    }

    @Test func theManualOrderSurvivesAReopen() throws {
        let db = tempDB()
        defer { cleanup(db) }
        var ids: [String] = []
        do {
            let store = try makeStore(at: db)
            let api = try #require(store.api)
            for title in ["Un", "Deux", "Trois"] { ids.append(try api.createBook(title: title)) }
            store.load()
            store.setBooksManualOrder(orderedIds: [ids[2], ids[0], ids[1]])
            #expect(store.errorMessage == nil)
            #expect(titles(store, .manual, ascending: true) == ["Trois", "Un", "Deux"])
        }
        let reopened = try makeStore(at: db)
        #expect(titles(reopened, .manual, ascending: true) == ["Trois", "Un", "Deux"])
        // A hand-made order has no direction.
        #expect(titles(reopened, .manual, ascending: false) == ["Trois", "Un", "Deux"])
        #expect(reopened.books.first(where: { $0.id == ids[2] })?.manualOrder == 0)
    }

    @Test func aBookWithoutRowsWasPublishedWhenItWasCreated() throws {
        let db = tempDB()
        defer { cleanup(db) }
        let store = try makeStore(at: db)
        _ = try #require(store.api).createBook(title: "Vide")
        store.load()
        let book = try #require(store.books.first)
        #expect(book.publishedAt == book.createdAt)
        #expect(BooksSortKey.publishedAt.displayDate(of: book) == book.createdAt)
    }

    @Test func noBooksMeansAnEmptyList() throws {
        let db = tempDB()
        defer { cleanup(db) }
        let store = try makeStore(at: db)
        #expect(store.sortedBooks(by: .name, ascending: true).isEmpty)
    }
}
