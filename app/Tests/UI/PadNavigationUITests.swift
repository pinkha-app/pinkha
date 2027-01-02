import XCTest

/// On the iPad the list stands beside what it opened: each row must open in
/// the wide column, and the list stays (#677).
final class PadNavigationUITests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = true
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "the iPad's two columns")
    }

    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-book", "--ui-test-shelf", "--ui-test-nested-leaves"]
        app.launch()
        return app
    }

    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }

    private func row(_ name: String, in app: XCUIApplication) -> XCUIElement {
        // The last one: the strip of recent cards, above, is a cell too, and
        // it holds the same name.
        let named = app.cells.containing(NSPredicate(format: "label BEGINSWITH %@", name))
        return named.element(boundBy: max(0, named.count - 1))
    }

    private func unfoldTheList(in app: XCUIApplication) {
        let toggle = app.buttons["Show Sidebar"].firstMatch
        if !row("Seeded Leaf 1", in: app).waitForExistence(timeout: 6), toggle.exists { toggle.tap() }
        XCTAssertTrue(row("Seeded Leaf 1", in: app).waitForExistence(timeout: 6))
        sleep(1)
    }

    private func open(_ name: String, in app: XCUIApplication) {
        row(name, in: app).tap()
        sleep(3)
        keep("opened-\(name)")
        XCTAssertFalse(app.staticTexts["No leaf open"].exists, "« \(name) » did not open")
    }

    func testTheListIsThereAtLaunchHoweverTheIPadIsHeld() {
        for orientation in [UIDeviceOrientation.portrait, .landscapeLeft] {
            XCUIDevice.shared.orientation = orientation
            let app = launch()
            XCTAssertTrue(row("Seeded Leaf 1", in: app).waitForExistence(timeout: 20), "\(orientation.rawValue)")
            XCTAssertTrue(row("Seeded Leaf 1", in: app).isHittable, "\(orientation.rawValue)")
            keep("launch-\(orientation.rawValue)")
            open("Seeded Leaf 1", in: app)
            XCTAssertTrue(row("Seeded Leaf 1", in: app).isHittable, "the list left with the leaf open")
            app.terminate()
        }
        XCUIDevice.shared.orientation = .portrait
    }

    func testEachRowOpensBesideTheList() {
        for name in ["Seeded Leaf 1", "Seeded Shelf", "Seeded Book"] {
            let app = launch()
            unfoldTheList(in: app)
            open(name, in: app)
        }
    }

    func testOneLeafAfterAnother() {
        let app = launch()
        unfoldTheList(in: app)
        for name in ["Seeded Leaf 1", "Seeded Leaf 2", "Seeded Leaf 1"] {
            open(name, in: app)
            XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@ AND selected == true", name))
                .firstMatch.exists, "the list does not show « \(name) » as open")
        }
    }

    /// A book is pushed without the list's knowing: the leaf under it is still
    /// the one the list says is open.
    func testALeafComesBackAfterABook() {
        let app = launch()
        unfoldTheList(in: app)
        let book = app.staticTexts["Page One"]
        let inTheList = book.exists ? app.staticTexts.matching(identifier: "Page One").count : 0
        for name in ["Seeded Leaf 1", "Seeded Book"] { open(name, in: app) }
        XCTAssertGreaterThan(app.staticTexts.matching(identifier: "Page One").count, inTheList, "the book is not open")
        open("Seeded Leaf 1", in: app)
        XCTAssertTrue(app.staticTexts["New block"].firstMatch.exists, "the book still covers the leaf")
    }

    func testATapTicksTheRowWhileSelecting() {
        let app = launch()
        unfoldTheList(in: app)
        app.buttons["Select"].firstMatch.tap()
        sleep(1)
        row("Seeded Leaf 1", in: app).tap()
        sleep(1)
        keep("selecting")
        XCTAssertTrue(app.staticTexts["No leaf open"].exists, "the tap opened the leaf")
        XCTAssertTrue(row("Seeded Leaf 1", in: app).isSelected, "the tap did not tick the row")
    }
}
