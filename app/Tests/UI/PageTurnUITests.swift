import XCTest

// A leaf of a book turns its pages wherever it is opened from (issue #514).
// `--ui-test-book` seeds « Seeded Book » with « Page One », « Page Two » and
// « Page Three », which also show on the Library home; the leaf is opened
// from there, never from the book.

final class PageTurnUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    /// `-pinkha.settings.bookPageTurn` goes through the arguments domain of
    /// `UserDefaults`, above what the settings screen stored.
    private func launch(turn: String, extra: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-clean", "--ui-test-book",
                               "-pinkha.settings.bookPageTurn", turn] + extra
        app.launch()
        return app
    }

    /// The open leaf's title: a text view whose value is the title.
    private func leafTitle(_ title: String, in app: XCUIApplication) -> XCUIElement {
        app.textViews.matching(NSPredicate(format: "value == %@", title)).firstMatch
    }

    private func openFromHome(_ title: String, in app: XCUIApplication) {
        let row = app.staticTexts.matching(NSPredicate(format: "label == %@", title)).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10), "\(title) is not on the Library home")
        row.tap()
        XCTAssertTrue(leafTitle(title, in: app).waitForExistence(timeout: 8), "\(title) did not open")
    }

    /// From the right edge to the left third: towards the next leaf.
    private func swipeFromRightEdge(_ app: XCUIApplication) {
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.99, dy: 0.6))
        let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.6))
        start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.4)
    }

    private func swipeFromLeftEdge(_ app: XCUIApplication) {
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.01, dy: 0.6))
        let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.6))
        start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.4)
    }

    func testABoundLeafOpenedFromTheHomeSlidesToTheNextLeaf() {
        let app = launch(turn: "slide")
        openFromHome("Page One", in: app)
        XCTAssertFalse(leafTitle("Page Two", in: app).exists)

        swipeFromRightEdge(app)
        assertSettled(on: "Page Two", leaving: "Page One", in: app)

        // Back the other way: the edge swipe turns, it does not pop.
        swipeFromLeftEdge(app)
        assertSettled(on: "Page One", leaving: "Page Two", in: app)
    }

    /// The curl swaps the live leaf under its overlay as soon as it starts,
    /// and swaps it back if the page falls back: the arriving title exists
    /// mid-gesture either way. Only the leaving title being gone, once
    /// settled, proves the page really turned.
    private func assertSettled(on arrived: String, leaving left: String, in app: XCUIApplication) {
        XCTAssertTrue(leafTitle(arrived, in: app).waitForExistence(timeout: 5),
                      "\(arrived) never showed")
        let gone = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "exists == false"), object: leafTitle(left, in: app))
        XCTAssertEqual(XCTWaiter.wait(for: [gone], timeout: 3), .completed, "\(left) is still there")
        XCTAssertTrue(leafTitle(arrived, in: app).exists, "the page fell back to \(left)")
    }

    /// Known to fail on the simulator, from the Library as from the book
    /// view: under XCUITest's synthesized drag, `UIPageViewController`'s pan
    /// fails right after its `gestureRecognizerShouldBegin` said yes, so the
    /// curl never starts and the page falls back (it used to stay stuck under
    /// a photograph — see `watchForAStillbornCurl`). Not strict: on a setup
    /// where the curl does start, the test passes and checks the turn.
    func testABoundLeafOpenedFromTheHomeCurlsToTheNextLeaf() {
        let app = launch(turn: "curl")
        openFromHome("Page Two", in: app)

        XCTExpectFailure("UIPageViewController's curl does not start under synthesized touches",
                         strict: false)
        swipeFromRightEdge(app)
        assertSettled(on: "Page Three", leaving: "Page Two", in: app)
    }

    func testALooseLeafDoesNotTurn() {
        let app = launch(turn: "slide", extra: ["--ui-test-data"])
        openFromHome("Seeded Leaf 1", in: app)

        swipeFromRightEdge(app)
        // Still the same leaf: nothing to turn to.
        XCTAssertTrue(leafTitle("Seeded Leaf 1", in: app).waitForExistence(timeout: 3))
        XCTAssertFalse(leafTitle("Seeded Leaf 2", in: app).exists)
    }
}
