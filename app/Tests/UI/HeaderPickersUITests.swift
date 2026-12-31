import XCTest

/// A cover and an icon are chosen by looking at them: large pictures, the
/// recent ones first, and the choice can be undone from the same page.
final class HeaderPickersUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    private func openLeaf(_ title: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-long-leaves", "--ui-test-cover-menu"]
        app.launch()
        let leaf = app.staticTexts.byLabel(title)
        XCTAssertTrue(leaf.waitForExistence(timeout: 8))
        leaf.tap()
        return app
    }

    private func keep(_ name: String, _ app: XCUIApplication) {
        Thread.sleep(forTimeInterval: 1)
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    private func tap(_ label: String, in app: XCUIApplication) {
        let button = app.buttons[label].firstMatch
        XCTAssertTrue(button.waitForExistence(timeout: 8), label)
        button.tap()
    }

    func testARecentCoverIsPickedByItsPicture() {
        let app = openLeaf("Long Leaf")
        tap("Add cover", in: app)
        let first = app.buttons["Recent cover 1"].firstMatch
        XCTAssertTrue(first.waitForExistence(timeout: 5))
        keep("covers", app)
        // Six different pictures: the seventh file is a copy.
        XCTAssertFalse(app.buttons["Recent cover 7"].firstMatch.exists)
        XCTAssertGreaterThan(first.frame.width, app.frame.width * 0.4, "too small to recognise")
        XCTAssertFalse(app.buttons["Remove cover"].firstMatch.exists)
        first.tap()

        XCTAssertTrue(app.descendants(matching: .any)["leaf-cover-ui-test-mist.jpg"].firstMatch
            .waitForExistence(timeout: 5))
        tap("Change cover", in: app)
        XCTAssertTrue(app.buttons["Remove cover"].firstMatch.waitForExistence(timeout: 5))
        app.swipeUp()
        keep("covers-included", app)
        tap("Remove cover", in: app)
        XCTAssertTrue(app.buttons["Add cover"].firstMatch.waitForExistence(timeout: 5))
    }

    func testARecentIconIsPickedAndRemoved() {
        let app = openLeaf("Long Leaf")
        tap("Add icon", in: app)
        tap("icon-recent-sf:book.closed.fill", in: app)
        let icon = app.descendants(matching: .any)["leaf-icon"]
        XCTAssertTrue(icon.waitForExistence(timeout: 5))
        XCTAssertEqual(icon.value as? String, "sf:book.closed.fill")
        tap("Change icon", in: app)
        XCTAssertTrue(app.buttons["Remove icon"].firstMatch.waitForExistence(timeout: 5))
        keep("icons", app)
        tap("Remove icon", in: app)
        XCTAssertTrue(app.buttons["Add icon"].firstMatch.waitForExistence(timeout: 5))
    }

    func testTheClayPotIsAnIcon() { pickOwnIcon("pot") }

    func testTheBibleIsAnIcon() { pickOwnIcon("bible") }

    private func pickOwnIcon(_ name: String) {
        let app = openLeaf("Long Leaf")
        tap("Add icon", in: app)
        XCTAssertTrue(app.buttons["icon-cell-sf:pinkha.\(name)"].firstMatch.waitForExistence(timeout: 8))
        keep("\(name)-in-picker", app)
        tap("icon-cell-sf:pinkha.\(name)", in: app)
        let icon = app.descendants(matching: .any)["leaf-icon"]
        XCTAssertTrue(icon.waitForExistence(timeout: 5))
        XCTAssertEqual(icon.value as? String, "sf:pinkha.\(name)")
        keep("\(name)-on-leaf", app)
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.staticTexts.byLabel("Long Leaf").waitForExistence(timeout: 8))
        keep("\(name)-in-library", app)
    }

    func testABookPicksItsCoverAndIconTheSameWay() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-book", "--ui-test-cover-menu"]
        app.launch()
        app.buttons["Books"].firstMatch.tap()
        let book = app.staticTexts.byLabel("Seeded Book")
        XCTAssertTrue(book.waitForExistence(timeout: 8))
        book.tap()
        tap("Add icon", in: app)
        XCTAssertTrue(app.navigationBars["Icon"].waitForExistence(timeout: 5))
        tap("icon-recent-sf:book.closed.fill", in: app)
        XCTAssertTrue(app.buttons["Change icon"].firstMatch.waitForExistence(timeout: 5))
        tap("Add cover", in: app)
        XCTAssertTrue(app.navigationBars["Cover"].waitForExistence(timeout: 5))
        tap("Recent cover 1", in: app)
        XCTAssertTrue(app.buttons["Change cover"].firstMatch.waitForExistence(timeout: 5))
        keep("book-header", app)
    }

    /// Creating a leaf offers the same recents as dressing one.
    @MainActor func testANewLeafTakesARecentCoverAndARecentIcon() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-cover-menu"]
        app.launch()
        app.startNewLeaf()
        let name = app.textFields.firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        name.typeText("Dressed")
        app.swipeUp()
        let cover = app.buttons["Recent cover 1"].firstMatch
        XCTAssertTrue(cover.waitForExistence(timeout: 5))
        for _ in 0..<3 where !cover.isHittable { app.scrollViews.firstMatch.swipeLeft() }
        keep("creation-covers", app)
        cover.tap()
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Icon'")).firstMatch.tap()
        tap("icon-recent-sf:book.closed.fill", in: app)
        keep("creation-dressed", app)
        tap("Create", in: app)
        let made = app.staticTexts.byLabel("Dressed")
        if !app.descendants(matching: .any)["leaf-icon"].waitForExistence(timeout: 5) { made.firstMatch.tap() }
        let icon = app.descendants(matching: .any)["leaf-icon"]
        XCTAssertTrue(icon.waitForExistence(timeout: 5))
        XCTAssertEqual(icon.value as? String, "sf:book.closed.fill")
        XCTAssertTrue(app.descendants(matching: .any)["leaf-cover-ui-test-mist.jpg"].firstMatch
            .waitForExistence(timeout: 5))
        keep("creation-done", app)
    }
}
