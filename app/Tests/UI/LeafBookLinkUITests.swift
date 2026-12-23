import XCTest

// #542: « si je change le nom d'une leaf son nom ne change pas dans le book »,
// and a leaf already in a book is not shown as such when binding it.
//
// `--ui-test-book-kinds` seeds « Bound Book » (« Made Here », and « Filed
// Here » with a Mood cell) and « Same Day Book », which has no Mood column.

final class LeafBookLinkUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-clean", "--ui-test-book-kinds",
                               "-pinkha.settings.bookPageTurn", "slide",
                               "-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launch()
        return app
    }

    private func text(_ label: String, in app: XCUIApplication) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label == %@", label)).firstMatch
    }

    private func button(_ label: String, in app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label == %@", label)).firstMatch
    }

    /// A leaf's row, whatever merges its texts.
    private func row(_ title: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any)
            .matching(NSPredicate(format: "label == %@ OR label BEGINSWITH %@", title, title + ","))
            .firstMatch
    }

    private func openTab(_ name: String, in app: XCUIApplication) {
        let tab = app.tabBars.buttons.matching(NSPredicate(format: "label == %@", name)).firstMatch
        XCTAssertTrue(tab.waitForExistence(timeout: 10), "no \(name) tab")
        tab.tap()
    }

    private func openBook(_ name: String, in app: XCUIApplication) {
        openTab("Books", in: app)
        XCTAssertTrue(text(name, in: app).waitForExistence(timeout: 8), "no « \(name) »")
        text(name, in: app).tap()
    }

    /// Opens « Filed Here » from « Bound Book » and types « Too » after its
    /// title, which is left in edition.
    private func renameFiledHereFromItsBook(in app: XCUIApplication) {
        openBook("Bound Book", in: app)
        XCTAssertTrue(row("Filed Here", in: app).waitForExistence(timeout: 8))
        row("Filed Here", in: app).tap()
        let title = app.textViews.matching(NSPredicate(format: "value == %@", "Filed Here")).firstMatch
        XCTAssertTrue(title.waitForExistence(timeout: 6), "the leaf did not open")
        // A tap during the push transition is lost: tap until it takes focus.
        for _ in 0..<4 where !hasFocus(title) {
            sleep(1)
            title.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
        }
        app.typeText(" Too")
    }

    func testARenamedLeafShowsItsNewNameInTheBookAndTheLibrary() {
        let app = launch()
        renameFiledHereFromItsBook(in: app)
        app.navigationBars.buttons.firstMatch.tap()

        XCTAssertTrue(row("Filed Here Too", in: app).waitForExistence(timeout: 6),
                      "the row keeps the old name")
        XCTAssertFalse(row("Filed Here", in: app).exists)

        openTab("Library", in: app)
        XCTAssertTrue(row("Filed Here Too", in: app).waitForExistence(timeout: 6),
                      "the Library keeps the old name")
    }

    /// Straight from the open leaf to the Library: the book it was opened
    /// from is not left on the way, so nothing but the rename itself can
    /// tell the Library.
    func testTheLibraryShowsANameChangedInALeafStillOpenInTheBooksTab() {
        let app = launch()
        renameFiledHereFromItsBook(in: app)
        // The keyboard covers the tab bar; putting it away saves the title.
        app.swipeDown()
        if app.keyboards.firstMatch.exists { button("Dismiss keyboard", in: app).tap() }
        openTab("Library", in: app)
        XCTAssertTrue(row("Filed Here Too", in: app).waitForExistence(timeout: 6),
                      "the Library keeps the old name")
    }

    func testBindingALeafAlreadyInABookNamesItAndMovesIt() {
        let app = launch()
        openTab("Library", in: app)
        let leaf = row("Filed Here", in: app)
        XCTAssertTrue(leaf.waitForExistence(timeout: 8))
        leaf.press(forDuration: 1.2)
        XCTAssertTrue(button("Add to a book", in: app).waitForExistence(timeout: 5), "no menu item")
        button("Add to a book", in: app).tap()

        XCTAssertTrue(app.navigationBars["Move to another book"].waitForExistence(timeout: 6))
        XCTAssertTrue(text("Bound Book", in: app).exists, "the current book is not named")

        let picker = app.buttons.matching(identifier: "bind-book-picker").firstMatch
        XCTAssertTrue(picker.waitForExistence(timeout: 5), "no picker")
        picker.tap()
        XCTAssertFalse(button("Bound Book", in: app).exists, "offered although it holds the leaf")
        XCTAssertTrue(button("Same Day Book", in: app).waitForExistence(timeout: 5))
        button("Same Day Book", in: app).tap()

        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Calm"))
            .firstMatch.waitForExistence(timeout: 6), "the value left behind is not named")
        attachScreenshot(of: app, named: "bind-sheet")

        app.buttons.matching(identifier: "bind-confirm").firstMatch.tap()
        let alert = app.alerts.firstMatch
        XCTAssertTrue(alert.waitForExistence(timeout: 5), "moved without a warning")
        alert.buttons["Move"].tap()
        XCTAssertTrue(alert.waitForNonExistence(timeout: 5))

        openBook("Same Day Book", in: app)
        XCTAssertTrue(row("Filed Here", in: app).waitForExistence(timeout: 6), "not in the new book")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(text("Bound Book", in: app).waitForExistence(timeout: 6))
        text("Bound Book", in: app).tap()
        XCTAssertTrue(row("Made Here", in: app).waitForExistence(timeout: 6))
        XCTAssertFalse(row("Filed Here", in: app).exists, "still in the old book")
    }

    private func hasFocus(_ element: XCUIElement) -> Bool {
        (element.value(forKey: "hasKeyboardFocus") as? Bool) ?? false
    }

    private func attachScreenshot(of app: XCUIApplication, named name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
