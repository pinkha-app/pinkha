import XCTest

/// The Books tab's sort menu, end to end: three seeded books
/// (`--ui-test-books`: Zèbre, Abricot, Été, created in that order), sorted
/// by Name, then arranged by hand in Manual, and the arrangement found again
/// after a relaunch.
final class BooksSortUITests: XCTestCase {

    private let titles = ["Abricot", "Été", "Zèbre"]

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func launch(reset: Bool) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-books"] + (reset ? ["--ui-test-books-reset"] : [])
        app.launch()
        let tab = app.tabBars.buttons.element(matching: NSPredicate(format: "label == %@", "Books"))
        XCTAssertTrue(tab.waitForExistence(timeout: 8))
        tab.tap()
        for title in titles {
            XCTAssertTrue(app.staticTexts.byLabel(title).waitForExistence(timeout: 8), title)
        }
        return app
    }

    /// The seeded titles, top to bottom as drawn.
    private func order(_ app: XCUIApplication) -> [String] {
        titles.sorted {
            app.staticTexts.byLabel($0).frame.minY < app.staticTexts.byLabel($1).frame.minY
        }
    }

    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    private func choose(_ option: String, in app: XCUIApplication) {
        let menu = app.buttons["booksSortMenu"]
        XCTAssertTrue(menu.waitForExistence(timeout: 5))
        menu.tap()
        let item = app.buttons[option]
        XCTAssertTrue(item.waitForExistence(timeout: 5), option)
        item.tap()
    }

    /// Waits for the list to settle on `expected` (a sort animates).
    private func expectOrder(_ expected: [String], in app: XCUIApplication,
                             file: StaticString = #filePath, line: UInt = #line) {
        let deadline = Date().addingTimeInterval(5)
        while order(app) != expected && Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.2))
        }
        XCTAssertEqual(order(app), expected, file: file, line: line)
    }

    func testSortByNameThenArrangeByHandSurvivesARelaunch() {
        var app = launch(reset: true)

        choose("Name", in: app)
        // The default direction is descending, as in the Library.
        expectOrder(["Zèbre", "Été", "Abricot"], in: app)
        choose("Ascending", in: app)
        // Accents ignored: Été between Abricot and Zèbre, not after them.
        expectOrder(["Abricot", "Été", "Zèbre"], in: app)

        choose("Manual", in: app)
        // Nothing arranged yet: oldest first.
        expectOrder(["Zèbre", "Abricot", "Été"], in: app)

        // Long-press Été and drag it above Zèbre.
        let source = app.staticTexts.byLabel("Été")
            .coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let target = app.staticTexts.byLabel("Zèbre")
            .coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: -0.6))
        source.press(forDuration: 1.2, thenDragTo: target,
                     withVelocity: .slow, thenHoldForDuration: 0.5)
        expectOrder(["Été", "Zèbre", "Abricot"], in: app)

        app.terminate()
        app = launch(reset: false)
        // The key (Manual) and the arrangement both came back.
        expectOrder(["Été", "Zèbre", "Abricot"], in: app)
    }

    /// #783: no need to choose Manual first.
    func testMovingABookMakesTheSortManual() {
        let app = launch(reset: true)
        choose("Name", in: app)
        expectOrder(["Zèbre", "Été", "Abricot"], in: app)
        app.staticTexts.byLabel("Abricot").coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(
            forDuration: 1.2,
            thenDragTo: app.staticTexts.byLabel("Zèbre").coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: -0.6)),
            withVelocity: .slow, thenHoldForDuration: 0.5)
        expectOrder(["Abricot", "Zèbre", "Été"], in: app)
        keep("books-moved")
        app.buttons["booksSortMenu"].tap()
        XCTAssertTrue(app.buttons["Name"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Ascending"].exists)
    }

    /// The menu open, for a look at it (run the simulator in dark mode to
    /// check the dark rendering). Kept as an attachment of the run.
    func testTheMenuOffersTheLibrarysKeys() {
        let app = launch(reset: true)
        XCTAssertTrue(app.buttons["booksSortMenu"].waitForExistence(timeout: 5))
        keep("books-sorted")
        app.buttons["booksSortMenu"].tap()
        for option in ["Manual", "Name", "Created", "Updated", "Published",
                       "Ascending", "Descending"] {
            XCTAssertTrue(app.buttons[option].waitForExistence(timeout: 5), option)
        }
        keep("books-sort-menu")

        // Manual hides the direction: a hand-made order has none.
        app.buttons["Manual"].tap()
        sleep(1)
        keep("books-by-hand")
        app.buttons["booksSortMenu"].tap()
        XCTAssertTrue(app.buttons["Name"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Ascending"].exists)
    }
}
