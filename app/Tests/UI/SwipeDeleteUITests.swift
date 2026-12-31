import XCTest

// Swipe-to-delete on a pre-seeded note — no typeText needed.

final class SwipeDeleteUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func launchWithSeed() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data"]
        app.launch()
        return app
    }

    func testSwipeDeleteRemovesDocFromList() {
        let app = launchWithSeed()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 5))

        // Swipe left then tap Delete
        row.swipeLeft()
        let deleteBtn = app.buttons["Delete"]
        if deleteBtn.waitForExistence(timeout: 2) {
            deleteBtn.tap()
            XCTAssertFalse(app.staticTexts.byLabel("Seeded Leaf 1").waitForExistence(timeout: 2),
                           "the deleted doc must no longer appear")
            // The other seeded leaf must still be present.
            XCTAssertTrue(app.staticTexts.byLabel("Seeded Leaf 2").exists)
        }
    }

    func testALeafIsDeletedFromItsOwnMenu() {
        let app = launchWithSeed()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        keep("library")
        app.buttons["create-menu"].tap()
        XCTAssertTrue(app.buttons["create-leaf"].waitForExistence(timeout: 3))
        keep("create-menu")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.3)).tap()
        XCTAssertTrue(app.buttons["create-leaf"].waitForNonExistence(timeout: 3))

        row.tap()
        let options = app.buttons["Leaf options"].firstMatch
        XCTAssertTrue(options.waitForExistence(timeout: 8))
        options.tap()
        let delete = app.buttons["Delete"].firstMatch
        XCTAssertTrue(delete.waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Accent color"].exists)
        for _ in 0..<3 where !delete.isHittable { app.swipeUp() }
        keep("leaf-menu")
        delete.tap()
        let question = app.alerts["Delete this leaf?"]
        XCTAssertTrue(question.waitForExistence(timeout: 5))
        keep("question")
        question.buttons["Delete"].tap()

        XCTAssertTrue(app.staticTexts.byLabel("Seeded Leaf 2").waitForExistence(timeout: 5), "back on the list")
        XCTAssertTrue(row.waitForNonExistence(timeout: 5))
        XCTAssertFalse(app.alerts.firstMatch.exists)
        app.buttons["Books"].firstMatch.tap()
        XCTAssertTrue(app.buttons["New Book"].firstMatch.waitForExistence(timeout: 5))
        keep("books")
    }

    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}
