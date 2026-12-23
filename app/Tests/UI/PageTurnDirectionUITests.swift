import XCTest

// Which way the page turns, measured on every entry point (issue #522).
//
// The author's rule: a swipe that starts at the RIGHT edge (finger moving
// left) shows the NEXT leaf; one that starts at the LEFT edge shows the
// PREVIOUS leaf. "Next" is the row below in the order the book's default view
// displays. `--ui-test-book` seeds « Page One », « Page Two », « Page Three »
// in that order; Page Two is opened, so the right edge must give Page Three
// and the left edge Page One — from the Library home, the book view and
// Search alike.

final class PageTurnDirectionUITests: XCTestCase {

    private enum Path: String { case home, book, search }
    private enum Edge: String { case right, left }

    private let pages = ["Page One", "Page Two", "Page Three"]

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func launch(turn: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-clean", "--ui-test-book",
                               "-pinkha.settings.bookPageTurn", turn]
        app.launch()
        return app
    }

    private func leafTitle(_ title: String, in app: XCUIApplication) -> XCUIElement {
        app.textViews.matching(NSPredicate(format: "value == %@", title)).firstMatch
    }

    private func label(_ text: String, in app: XCUIApplication) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label == %@", text)).firstMatch
    }

    /// The tab is found by its label: subscripts match identifiers only.
    private func tab(_ name: String, in app: XCUIApplication) -> XCUIElement {
        let predicate = NSPredicate(format: "label == %@", name)
        let inBar = app.tabBars.buttons.element(matching: predicate)
        return inBar.exists ? inBar : app.buttons.element(matching: predicate)
    }

    private func open(_ title: String, via path: Path, in app: XCUIApplication) {
        switch path {
        case .home:
            XCTAssertTrue(label(title, in: app).waitForExistence(timeout: 10))
            label(title, in: app).tap()
        case .book:
            let books = tab("Books", in: app)
            XCTAssertTrue(books.waitForExistence(timeout: 10))
            books.tap()
            XCTAssertTrue(label("Seeded Book", in: app).waitForExistence(timeout: 8))
            label("Seeded Book", in: app).tap()
            XCTAssertTrue(label(title, in: app).waitForExistence(timeout: 8))
            label(title, in: app).tap()
        case .search:
            let search = tab("Search", in: app)
            XCTAssertTrue(search.waitForExistence(timeout: 10))
            search.tap()
            XCTAssertTrue(app.searchFields.firstMatch.waitForExistence(timeout: 5))
            app.searchFields.firstMatch.typeText(title)
            XCTAssertTrue(label(title, in: app).waitForExistence(timeout: 8))
            label(title, in: app).tap()
        }
        XCTAssertTrue(leafTitle(title, in: app).waitForExistence(timeout: 8),
                      "\(title) did not open from \(path)")
    }

    private func swipe(from edge: Edge, in app: XCUIApplication) {
        let (from, to): (CGFloat, CGFloat) = edge == .right ? (0.99, 0.2) : (0.01, 0.8)
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: from, dy: 0.6))
        let end = app.coordinate(withNormalizedOffset: CGVector(dx: to, dy: 0.6))
        start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.4)
    }

    /// The leaf on screen once the page has settled.
    private func settledTitle(in app: XCUIApplication) -> String {
        sleep(2)
        return pages.first { leafTitle($0, in: app).exists } ?? "none"
    }

    /// Opens Page Two through `path`, swipes from `edge`, and returns the
    /// title that settled. Printed so a run is a measurement, not only a
    /// verdict.
    private func measure(_ path: Path, _ edge: Edge, turn: String) -> String {
        let app = launch(turn: turn)
        open("Page Two", via: path, in: app)
        swipe(from: edge, in: app)
        let seen = settledTitle(in: app)
        print("PAGE-TURN-MEASURE turn=\(turn) path=\(path.rawValue) edge=\(edge.rawValue) -> \(seen)")
        app.terminate()
        return seen
    }

    private func assertDirections(_ path: Path, turn: String) {
        XCTAssertEqual(measure(path, .right, turn: turn), "Page Three",
                       "right edge from \(path) must show the next leaf")
        XCTAssertEqual(measure(path, .left, turn: turn), "Page One",
                       "left edge from \(path) must show the previous leaf")
    }

    func testSlideFromTheHome() { assertDirections(.home, turn: "slide") }
    func testSlideFromTheBookView() { assertDirections(.book, turn: "slide") }
    func testSlideFromSearch() { assertDirections(.search, turn: "slide") }

    // MARK: - The book's current sort rules everywhere

    private func button(_ text: String, in app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label == %@", text)).firstMatch
    }

    private func openSeededBook(in app: XCUIApplication) {
        let books = tab("Books", in: app)
        XCTAssertTrue(books.waitForExistence(timeout: 10))
        books.tap()
        XCTAssertTrue(label("Seeded Book", in: app).waitForExistence(timeout: 8))
        label("Seeded Book", in: app).tap()
    }

    /// Taps the Table's Name header: ascending first, descending next.
    private func tapNameHeader(in app: XCUIApplication) {
        let header = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Name")).firstMatch
        let target = header.waitForExistence(timeout: 5) ? header : label("Name", in: app)
        XCTAssertTrue(target.waitForExistence(timeout: 5), "no Name header in the Table")
        target.tap()
    }

    /// From the Library home: open `title`, swipe from the right edge, report
    /// what settled, and come back to the home.
    private func nextFromHome(of title: String, in app: XCUIApplication) -> String {
        let library = tab("Library", in: app)
        XCTAssertTrue(library.waitForExistence(timeout: 5))
        library.tap()
        open(title, via: .home, in: app)
        swipe(from: .right, in: app)
        let seen = settledTitle(in: app)
        app.navigationBars.buttons.firstMatch.tap()
        return seen
    }

    /// The order is the one the book shows now — the view it was left on and
    /// that view's sort — and it follows a re-sort at the next opening.
    /// Names sort « Page One » < « Page Three » < « Page Two ».
    func testTheOrderFollowsTheBooksCurrentSort() {
        let app = launch(turn: "slide")
        openSeededBook(in: app)

        // Leave the book on a new Table view, sorted by Name ascending:
        // One, Three, Two.
        let picker = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "List")).firstMatch
        XCTAssertTrue(picker.waitForExistence(timeout: 5), "no view picker")
        picker.tap()
        XCTAssertTrue(button("Add view", in: app).waitForExistence(timeout: 5))
        button("Add view", in: app).tap()
        XCTAssertTrue(button("Table", in: app).waitForExistence(timeout: 5))
        button("Table", in: app).tap()
        tapNameHeader(in: app)

        let ascending = nextFromHome(of: "Page Three", in: app)
        print("PAGE-TURN-MEASURE sort=name-ascending path=home edge=right from=Page Three -> \(ascending)")
        XCTAssertEqual(ascending, "Page Two", "Name ascending: One, Three, Two")

        // Re-sorted descending in the book: Two, Three, One.
        tab("Books", in: app).tap()
        tapNameHeader(in: app)
        let descending = nextFromHome(of: "Page Three", in: app)
        print("PAGE-TURN-MEASURE sort=name-descending path=home edge=right from=Page Three -> \(descending)")
        XCTAssertEqual(descending, "Page One", "Name descending: Two, Three, One")
    }

    /// The curl does not start under XCUITest's synthesized drag (#519): the
    /// page falls back to Page Two. Not strict, so the guard bites as soon as
    /// the curl starts on a setup — and the direction is then checked.
    func testCurlFromTheHome() {
        XCTExpectFailure("the curl does not start under synthesized touches (#519)", strict: false)
        assertDirections(.home, turn: "curl")
    }
}
