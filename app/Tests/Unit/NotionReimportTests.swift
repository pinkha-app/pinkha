import Testing
@testable import ImportFeature

/// PRO-235 — the import queue the « already imported » question is asked about.
@Suite("Notion import targets")
struct NotionReimportTests {

    @Test("databases, then pasted URLs, then pages")
    func ordersTheQueue() {
        let targets = NotionImportTarget.list(
            databases: ["db1"], manualUrls: ["https://notion.so/x"], pages: ["p1"])
        #expect(targets == [
            .database(id: "db1"),
            .database(id: "https://notion.so/x"),
            .page(id: "p1"),
        ])
    }

    @Test("blank pasted URLs are dropped, the others trimmed")
    func cleansPastedUrls() {
        let targets = NotionImportTarget.list(
            databases: [], manualUrls: ["  ", "", "  https://notion.so/y  "], pages: [])
        #expect(targets == [.database(id: "https://notion.so/y")])
    }

    @Test("the pre-check asks about every target by the id it was given")
    func idsMatchWhatWasPicked() {
        let targets = NotionImportTarget.list(
            databases: ["db1"], manualUrls: [], pages: ["p1", "p2"])
        #expect(targets.map(\.id) == ["db1", "p1", "p2"])
    }
}
