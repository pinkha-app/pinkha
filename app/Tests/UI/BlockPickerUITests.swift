import XCTest

// End-to-end flow through the block picker from a seeded leaf.

final class BlockPickerUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func openSeededDoc() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        row.tap()
        XCTAssertTrue(app.staticTexts.byLabel("New block").waitForExistence(timeout: 8))
        return app
    }

    func testTapAddBlockOpensPicker() {
        let app = openSeededDoc()
        app.staticTexts.byLabel("New block").tap()
        XCTAssertTrue(app.staticTexts.byLabel("Add a block").waitForExistence(timeout: 3))
    }

    /// Scrolls the picker until `label` is on screen.
    ///
    /// The picker's list is lazy, so a plain `.exists` only sees the rows
    /// materialised at the current scroll offset — which is why asserting
    /// every type up front failed for the entries further down.
    private func pickerRow(_ app: XCUIApplication, _ label: String) -> Bool {
        let row = app.staticTexts.byLabel(label)
        for _ in 0..<12 {
            if row.exists { return true }
            // A fast swipe goes past rows without ever showing them.
            app.swipeUp(velocity: .slow)
        }
        return row.exists
    }

    func testPickerShowsAllBlockTypes() {
        let app = openSeededDoc()
        app.staticTexts.byLabel("New block").tap()
        XCTAssertTrue(app.staticTexts.byLabel("Add a block").waitForExistence(timeout: 3))
        for label in ["Text", "Title 1", "To do", "Divider", "PDF"] {
            XCTAssertTrue(pickerRow(app, label), "block type '\(label)' not offered")
        }
    }

    /// A picture never takes the caret: the block last written in used to
    /// decide where the button under the last block added.
    func testNewBlockGoesUnderAPictureAtTheEnd() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-every-block", "--ui-test-insert-heic",
                               "-pinkha.settings.appearance", "dark"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 20))
        row.tap()
        let first = app.textViews.matching(NSPredicate(format: "value == 'Fruit'")).firstMatch
        XCTAssertTrue(first.waitForExistence(timeout: 10))
        first.tap()
        sleep(1)
        let new = app.staticTexts.byLabel("New block")
        for _ in 0..<12 where !(new.exists && new.isHittable) { app.swipeUp() }
        new.tap()
        XCTAssertTrue(app.staticTexts.byLabel("Add a block").waitForExistence(timeout: 5))
        XCTAssertTrue(pickerRow(app, "Quote"))
        app.staticTexts.byLabel("Quote").tap()
        sleep(2)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "new-block-under-picture"
        shot.lifetime = .keepAlways
        add(shot)
        let picture = app.images.matching(NSPredicate(format: "identifier BEGINSWITH 'image-block-'")).firstMatch
        let focused = app.textViews.matching(NSPredicate(format: "hasKeyboardFocus == true")).firstMatch
        XCTAssertTrue(focused.waitForExistence(timeout: 5), "the new block does not have the caret")
        XCTAssertTrue(picture.exists)
        XCTAssertGreaterThan(focused.frame.minY, picture.frame.maxY - 1)
    }

    func testPickerCancelClosesIt() {
        let app = openSeededDoc()
        app.staticTexts.byLabel("New block").tap()
        XCTAssertTrue(app.staticTexts.byLabel("Add a block").waitForExistence(timeout: 3))
        app.buttons["Cancel"].tap()
        XCTAssertFalse(app.staticTexts.byLabel("Add a block").waitForExistence(timeout: 1))
    }
}
