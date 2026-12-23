import XCTest

// Tapping a row of a book opens its leaf — in every layout, with and without
// a sort, for both kinds of book (issue #526: « dans le book j'arrive même pas
// à les ouvrir … ceux que j'ai créés moi-même n'ouvrent pas les leaves que
// j'ai mises dedans »).
//
// - `--ui-test-book`: « Seeded Book », shaped like an import — every row
//   links its leaf by `leaf_id` AND by the hidden page-link cell.
// - `--ui-test-book-kinds`: « Bound Book », made in the app with no page-link
//   column — « Made Here » created in the book, « Filed Here » bound to it —
//   so its rows know their leaf through `leaf_id` only; and « Same Day Book »
//   for the Published sort's ties.

final class BookRowOpensUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-clean", "--ui-test-book", "--ui-test-book-kinds",
                               "-pinkha.settings.bookPageTurn", "slide"]
        app.launch()
        return app
    }

    private func label(_ text: String, in app: XCUIApplication) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label == %@", text)).firstMatch
    }

    private func button(_ text: String, in app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label == %@", text)).firstMatch
    }

    private func leafTitle(_ title: String, in app: XCUIApplication) -> XCUIElement {
        app.textViews.matching(NSPredicate(format: "value == %@", title)).firstMatch
    }

    /// A row's or a card's tappable element: its title text, or the button a
    /// card merges its texts into.
    private func row(_ title: String, in app: XCUIApplication) -> XCUIElement {
        let text = label(title, in: app)
        if text.waitForExistence(timeout: 3) { return text }
        return app.buttons.matching(NSPredicate(format: "label CONTAINS %@", title)).firstMatch
    }

    private func openBook(_ name: String, in app: XCUIApplication) {
        let books = app.tabBars.buttons.matching(NSPredicate(format: "label == %@", "Books")).firstMatch
        XCTAssertTrue(books.waitForExistence(timeout: 10))
        books.tap()
        XCTAssertTrue(label(name, in: app).waitForExistence(timeout: 8), "no « \(name) »")
        label(name, in: app).tap()
    }

    private func addView(_ type: String, in app: XCUIApplication) {
        let picker = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "List")).firstMatch
        XCTAssertTrue(picker.waitForExistence(timeout: 5), "no view picker")
        picker.tap()
        XCTAssertTrue(button("Add view", in: app).waitForExistence(timeout: 5))
        button("Add view", in: app).tap()
        XCTAssertTrue(button(type, in: app).waitForExistence(timeout: 5))
        button(type, in: app).tap()
    }

    private func sort(_ item: String, in app: XCUIApplication) {
        let menu = button("Sort by date", in: app)
        XCTAssertTrue(menu.waitForExistence(timeout: 5), "no sort menu")
        menu.tap()
        XCTAssertTrue(button(item, in: app).waitForExistence(timeout: 5), "no « \(item) »")
        button(item, in: app).tap()
    }

    /// The leaf opened and is still open two seconds later: a push that is
    /// undone at once would pass a bare existence check.
    private func assertOpens(_ title: String, by element: XCUIElement, in app: XCUIApplication,
                             file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertTrue(element.waitForExistence(timeout: 8), "no row for \(title)", file: file, line: line)
        element.tap()
        let opened = leafTitle(title, in: app).waitForExistence(timeout: 6)
        print("ROW-OPEN-MEASURE \(title) -> \(opened ? "opened" : "nothing")")
        XCTAssertTrue(opened, "tapping \(title) did not open the leaf", file: file, line: line)
        sleep(2)
        XCTAssertTrue(leafTitle(title, in: app).exists, "the leaf closed again", file: file, line: line)
    }

    /// Opens `book`, optionally switches to `layout` and sorts, then taps
    /// `title`. In the Table the Name cell is an editable field; the ↗ beside
    /// it opens the leaf.
    private func check(book: String, title: String, layout: String? = nil, sortedBy: String? = nil) {
        let app = launch()
        openBook(book, in: app)
        if let layout { addView(layout, in: app) }
        if let sortedBy { sort(sortedBy, in: app) }
        if layout == "Table" {
            let rows = app.buttons.matching(NSPredicate(format: "label == %@", "Open leaf"))
            XCTAssertTrue(rows.firstMatch.waitForExistence(timeout: 8), "no ↗ in the Table")
            // The ↗ of the row titled `title`: same row as its Name field.
            let field = app.textFields.matching(NSPredicate(format: "value == %@", title)).firstMatch
            XCTAssertTrue(field.waitForExistence(timeout: 5), "no Name cell for \(title)")
            let target = (0..<rows.count).map { rows.element(boundBy: $0) }
                .min { abs($0.frame.midY - field.frame.midY) < abs($1.frame.midY - field.frame.midY) }
            assertOpens(title, by: target ?? rows.firstMatch, in: app)
        } else {
            assertOpens(title, by: row(title, in: app), in: app)
        }
    }

    // MARK: - An import-shaped book

    func testImportShapedListOpens() { check(book: "Seeded Book", title: "Page Two") }
    func testImportShapedListOpensSortedByPublished() {
        check(book: "Seeded Book", title: "Page Two", sortedBy: "Published — oldest first")
    }
    func testImportShapedTableOpens() { check(book: "Seeded Book", title: "Page Two", layout: "Table") }

    // MARK: - A book made in the app (`leaf_id` only)

    func testAppBookListOpensACreatedLeaf() { check(book: "Bound Book", title: "Made Here") }
    func testAppBookListOpensABoundLeaf() { check(book: "Bound Book", title: "Filed Here") }
    func testAppBookListOpensSortedByPublished() {
        check(book: "Bound Book", title: "Filed Here", sortedBy: "Published — oldest first")
    }
    func testAppBookListOpensSortedByCreated() {
        check(book: "Bound Book", title: "Made Here", sortedBy: "Created — newest first")
    }
    func testAppBookTableOpens() {
        check(book: "Bound Book", title: "Filed Here", layout: "Table", sortedBy: "Published — oldest first")
    }
    func testAppBookGalleryOpens() { check(book: "Bound Book", title: "Filed Here", layout: "Gallery") }
    func testAppBookBoardOpens() { check(book: "Bound Book", title: "Filed Here", layout: "Board") }
    // The Calendar shows rows only once a Date column drives it, which the
    // seeded books lack; its rows open through the same `OpenedLeaf` and
    // the same `leafId(for:)` (unit- and integration-tested).

    // MARK: - Same-day publications (#526, bug 2)

    /// The rows' titles from top to bottom, among `titles`.
    private func order(of titles: [String], in app: XCUIApplication) -> [String] {
        titles
            .map { ($0, label($0, in: app)) }
            .filter { $0.1.waitForExistence(timeout: 5) }
            .sorted { $0.1.frame.minY < $1.1.frame.minY }
            .map(\.0)
    }

    /// #528: leaves written on different days but filed the same day, in
    /// the reverse order. The book reads the leaves' dates: « oldest first »
    /// is the writing order, each row shows its leaf's day, and the page
    /// turn follows.
    func testRowsShowAndSortByTheirLeafsDates() {
        let app = launch()
        openBook("Written Book", in: app)
        sort("Published — oldest first", in: app)
        sleep(1)
        let shown = order(of: ["Robot", "De Dieu", "J'avais"], in: app)
        print("DATES-MEASURE published-oldest-first -> \(shown)")
        XCTAssertEqual(shown, ["Robot", "De Dieu", "J'avais"], "writing order")
        // Each row shows its leaf's day, not the filing day (Dec 16 here).
        // The row's link merges title and date — « Robot, Sat 12 Dec 2026 »
        // in the simulator's locale — so match the day, not a format.
        for (title, day) in [("Robot", "12"), ("De Dieu", "14"), ("J'avais", "15")] {
            let row = app.buttons.matching(NSPredicate(
                format: "label BEGINSWITH %@ AND label MATCHES %@ AND label CONTAINS %@",
                title, ".*[^0-9]\(day)[^0-9].*", "2026")).firstMatch
            let seen = row.waitForExistence(timeout: 3)
            print("DATES-MEASURE \(title) shows day \(day) -> \(seen ? row.label : "no")")
            XCTAssertTrue(seen, "« \(title) » does not show the \(day)th")
        }

        label("De Dieu", in: app).tap()
        XCTAssertTrue(leafTitle("De Dieu", in: app).waitForExistence(timeout: 6))
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.99, dy: 0.6))
        let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.6))
        start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.4)
        sleep(2)
        let next = ["Robot", "De Dieu", "J'avais"].first { leafTitle($0, in: app).exists } ?? "none"
        print("DATES-MEASURE page-turn from=De Dieu edge=right -> \(next)")
        XCTAssertEqual(next, "J'avais")
    }

    func testSameDayPublicationsFollowTheirCreation() {
        let app = launch()
        openBook("Same Day Book", in: app)
        let batch = ["Dawn", "Noon", "Dusk"]

        sort("Published — oldest first", in: app)
        sleep(1)
        let oldest = order(of: batch, in: app)
        print("SORT-MEASURE published-oldest-first -> \(oldest)")
        XCTAssertEqual(oldest, ["Dawn", "Noon", "Dusk"])

        sort("Published — newest first", in: app)
        sleep(1)
        let newest = order(of: batch, in: app)
        print("SORT-MEASURE published-newest-first -> \(newest)")
        XCTAssertEqual(newest, ["Dusk", "Noon", "Dawn"])

        // The page turn follows the same order: from Noon, the right edge
        // shows the row below, Dawn.
        label("Noon", in: app).tap()
        XCTAssertTrue(leafTitle("Noon", in: app).waitForExistence(timeout: 6))
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.99, dy: 0.6))
        let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.6))
        start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.4)
        sleep(2)
        let next = ["Dawn", "Noon", "Dusk"].first { leafTitle($0, in: app).exists } ?? "none"
        print("SORT-MEASURE page-turn newest-first from=Noon edge=right -> \(next)")
        XCTAssertEqual(next, "Dawn")
    }
}
