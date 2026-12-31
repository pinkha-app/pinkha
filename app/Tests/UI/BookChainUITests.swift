import XCTest

// Next and previous book (#545). `--ui-test-chained-books` seeds « Volume
// One », « Volume Two » and « Volume Three », two leaves each (« One Start »,
// « One End »…), linked to nothing: the links are made here, by hand.

final class BookChainUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-clean", "--ui-test-chained-books",
                               "-AppleLanguages", "(en)",
                               "-pinkha.settings.bookPageTurn", "slide"]
        app.launch()
        return app
    }

    private func labelled(_ text: String, _ query: XCUIElementQuery) -> XCUIElement {
        query.matching(NSPredicate(format: "label == %@", text)).firstMatch
    }

    private func tap(_ element: XCUIElement, _ what: String) {
        XCTAssertTrue(element.waitForExistence(timeout: 8), "\(what) is not there")
        element.tap()
    }

    private func selectTab(_ name: String, in app: XCUIApplication) {
        let inBar = labelled(name, app.tabBars.buttons)
        tap(inBar.waitForExistence(timeout: 10) ? inBar : labelled(name, app.buttons), "tab \(name)")
    }

    private func openSettings(of book: String, in app: XCUIApplication) {
        selectTab("Books", in: app)
        tap(labelled(book, app.staticTexts), book)
        tap(labelled("Book options", app.buttons), "the book's menu")
        tap(labelled("Properties…", app.buttons), "the book's settings")
        XCTAssertTrue(app.navigationBars["Properties"].waitForExistence(timeout: 5))
        // The section is the last one: a first swipe may only raise the sheet.
        for _ in 0..<4 where !entry("Previous book", in: app).isHittable { app.swipeUp() }
    }

    private func closeSettings(in app: XCUIApplication) {
        tap(labelled("Done", app.buttons), "Done")
        app.navigationBars.buttons.firstMatch.tap()
    }

    private func entry(_ name: String, in app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", name)).firstMatch
    }

    private func choose(_ book: String, as name: String, in app: XCUIApplication) {
        tap(entry(name, in: app), name)
        XCTAssertTrue(app.navigationBars[name].waitForExistence(timeout: 5))
        tap(labelled(book, app.buttons), "\(book) in the list")
    }

    private func assert(_ name: String, shows book: String, in app: XCUIApplication) {
        let shown = app.buttons.matching(NSPredicate(
            format: "label BEGINSWITH %@ AND label CONTAINS %@", name, book)).firstMatch
        XCTAssertTrue(shown.waitForExistence(timeout: 5), "\(name) is not \(book)")
    }

    private func leafTitle(_ title: String, in app: XCUIApplication) -> XCUIElement {
        app.textViews.matching(NSPredicate(format: "value == %@", title)).firstMatch
    }

    private func turn(forward: Bool, to title: String, in app: XCUIApplication) {
        let (from, to): (CGFloat, CGFloat) = forward ? (0.99, 0.2) : (0.01, 0.8)
        app.coordinate(withNormalizedOffset: CGVector(dx: from, dy: 0.6))
            .press(forDuration: 0.05,
                   thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: to, dy: 0.6)),
                   withVelocity: .slow, thenHoldForDuration: 0.4)
        XCTAssertTrue(leafTitle(title, in: app).waitForExistence(timeout: 5), "\(title) never showed")
    }

    /// The list leaves out the book being linked, so the screen must name it.
    func testThePickerNamesTheBookBeingLinked() {
        let app = launch()
        openSettings(of: "Volume Two", in: app)
        for (name, words) in [("Next book", "Volume Two, is followed by"),
                              ("Previous book", "Volume Two, comes after")] {
            tap(entry(name, in: app), name)
            let named = app.descendants(matching: .any)["linked-from"].firstMatch
            XCTAssertTrue(named.waitForExistence(timeout: 5))
            XCTAssertEqual(named.label, words)
            let shot = XCTAttachment(screenshot: app.screenshot())
            shot.name = name
            shot.lifetime = .keepAlways
            add(shot)
            app.navigationBars[name].buttons.firstMatch.tap()
        }
    }

    func testTheSwipeGoesOnIntoTheNextBookAndBack() {
        let app = launch()
        openSettings(of: "Volume One", in: app)
        choose("Volume Two", as: "Next book", in: app)
        assert("Next book", shows: "Volume Two", in: app)
        attach("settings", of: app)
        closeSettings(in: app)

        // The other book says the same.
        openSettings(of: "Volume Two", in: app)
        assert("Previous book", shows: "Volume One", in: app)
        closeSettings(in: app)

        // From the Library home, not from the book.
        selectTab("Library", in: app)
        let last = labelled("One End", app.staticTexts)
        for _ in 0..<4 where !last.isHittable { app.swipeUp() }
        tap(last, "One End")
        XCTAssertTrue(leafTitle("One End", in: app).waitForExistence(timeout: 8))
        turn(forward: true, to: "Two Start", in: app)
        turn(forward: true, to: "Two End", in: app)
        turn(forward: false, to: "Two Start", in: app)
        turn(forward: false, to: "One End", in: app)
        turn(forward: true, to: "Two Start", in: app)

        // Recents follow the leaf on screen, not the one that was opened:
        // it is the first card, on the row of the « Recent » header.
        app.navigationBars.buttons.firstMatch.tap()
        let recent = labelled("Recent", app.staticTexts)
        for _ in 0..<4 where !recent.isHittable { app.swipeDown() }
        let all = labelled("All", app.staticTexts)
        XCTAssertTrue(all.waitForExistence(timeout: 5))
        let cards = app.staticTexts.matching(NSPredicate(format: "label == %@", "Two Start"))
            .allElementsBoundByIndex.filter { $0.frame.minY < all.frame.minY }
        XCTAssertEqual(cards.count, 1, "« Two Start » is not in the recents")
    }

    func testFromTheBookViewTheFirstLeafTurnsBackIntoThePreviousBook() {
        let app = launch()
        openSettings(of: "Volume Two", in: app)
        choose("Volume One", as: "Previous book", in: app)
        assert("Previous book", shows: "Volume One", in: app)
        closeSettings(in: app)
        tap(labelled("Volume Two", app.staticTexts), "Volume Two")
        tap(labelled("Two Start", app.staticTexts), "Two Start")
        XCTAssertTrue(leafTitle("Two Start", in: app).waitForExistence(timeout: 8))
        turn(forward: false, to: "One End", in: app)
        turn(forward: true, to: "Two Start", in: app)
    }

    func testAReplacementAsksFirstAndALoopIsRefused() {
        let app = launch()
        openSettings(of: "Volume One", in: app)
        choose("Volume Two", as: "Next book", in: app)
        assert("Next book", shows: "Volume Two", in: app)

        choose("Volume Three", as: "Next book", in: app)
        let replace = app.alerts["Replace this link?"]
        XCTAssertTrue(replace.waitForExistence(timeout: 5), "the replacement was not announced")
        attach("replace", of: app)
        replace.buttons["Cancel"].tap()
        // Still on the list, on the book that was chosen.
        XCTAssertTrue(labelled("Volume Two", app.buttons).isSelected, "cancelled")

        tap(labelled("Volume Three", app.buttons), "Volume Three")
        XCTAssertTrue(replace.waitForExistence(timeout: 5))
        replace.buttons["Replace"].tap()
        assert("Next book", shows: "Volume Three", in: app)

        choose("Volume Three", as: "Previous book", in: app)
        let loop = app.alerts["This link would make a loop"]
        XCTAssertTrue(loop.waitForExistence(timeout: 5), "the loop was accepted")
        attach("loop", of: app)
        loop.buttons["OK"].tap()
        XCTAssertTrue(labelled("No book", app.buttons).isSelected)
    }

    private func attach(_ name: String, of app: XCUIApplication) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
