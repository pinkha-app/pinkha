import XCTest

/// Several leaves picked inside a shelf, with the home's own selection mode.
final class ShelfSelectionUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-shelf"]
        app.launch()
        return app
    }

    private func openShelf(_ app: XCUIApplication) {
        let shelf = app.staticTexts.byLabel("Seeded Shelf")
        XCTAssertTrue(shelf.waitForExistence(timeout: 8))
        shelf.tap()
        XCTAssertTrue(app.staticTexts.byLabel("Shelved One").waitForExistence(timeout: 5))
    }

    private func keep(_ name: String, _ app: XCUIApplication) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testSeveralLeavesAreDeletedAtOnce() {
        let app = launch()
        openShelf(app)
        keep("shelf", app)
        app.buttons["selection-mode"].firstMatch.tap()

        let delete = app.buttons["delete-selection"].firstMatch
        XCTAssertTrue(delete.waitForExistence(timeout: 3))
        XCTAssertFalse(delete.isEnabled)
        app.staticTexts.byLabel("Shelved One").tap()
        app.staticTexts.byLabel("Shelved Three").tap()
        XCTAssertEqual(delete.label, "Delete (2)")
        // A shelf cannot be picked: deleting one asks about its contents.
        app.staticTexts.byLabel("Inner Shelf").tap()
        XCTAssertEqual(delete.label, "Delete (2)")
        keep("shelf-selecting", app)

        delete.tap()
        XCTAssertTrue(app.staticTexts["Delete 2 items?"].waitForExistence(timeout: 3))
        app.buttons.matching(NSPredicate(format: "label == 'Delete'")).allElementsBoundByIndex
            .last { $0.isHittable }?.tap()

        XCTAssertTrue(app.staticTexts.byLabel("Shelved Two").waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts.byLabel("Shelved One").waitForNonExistence(timeout: 5))
        XCTAssertFalse(app.staticTexts.byLabel("Shelved Three").exists)
        XCTAssertTrue(app.staticTexts.byLabel("Inner Shelf").exists)
        XCTAssertFalse(app.buttons["delete-selection"].exists)
    }

    func testDoneLeavesEverythingAndGivesTheWayBack() {
        let app = launch()
        openShelf(app)
        let mode = app.buttons["selection-mode"].firstMatch
        mode.tap()
        app.staticTexts.byLabel("Shelved Two").tap()
        app.buttons["selection-mode"].firstMatch.tap()
        XCTAssertTrue(app.buttons["More actions"].waitForExistence(timeout: 3))

        // A tap opens a leaf again.
        app.staticTexts.byLabel("Shelved Two").tap()
        XCTAssertTrue(app.staticTexts.byLabel("New block").waitForExistence(timeout: 8))
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.staticTexts.byLabel("Shelved Two").waitForExistence(timeout: 5))
    }

    func testTheHomeStillSelectsAndDeletes() {
        let app = launch()
        let one = app.cells.containing(.staticText, identifier: nil)
            .matching(NSPredicate(format: "label CONTAINS 'Seeded Leaf 1'")).firstMatch
        XCTAssertTrue(app.staticTexts.byLabel("Seeded Leaf 1").waitForExistence(timeout: 8))
        app.buttons["selection-mode"].firstMatch.tap()
        (one.exists ? one : app.staticTexts.byLabel("Seeded Leaf 1")).tap()
        let delete = app.buttons["delete-selection"].firstMatch
        XCTAssertEqual(delete.label, "Delete (1)")
        app.staticTexts.byLabel("Seeded Shelf").tap()
        XCTAssertEqual(delete.label, "Delete (1)")
        keep("home-selecting", app)
        delete.tap()
        XCTAssertTrue(app.staticTexts["Delete 1 item?"].waitForExistence(timeout: 3))
    }
}
