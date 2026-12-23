import XCTest

/// One step in, one step back: a shelf is left the first time it is asked to.
final class ShelfBackUITests: XCTestCase {

    private var app: XCUIApplication!

    override func setUpWithError() throws {
        continueAfterFailure = true
        app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-shelf"]
        app.launch()
    }

    private var home: XCUIElement { app.buttons["New Shelf"].firstMatch }
    private var shelfRow: XCUIElement { app.staticTexts.byLabel("Seeded Shelf") }

    private func openShelf() {
        XCTAssertTrue(shelfRow.waitForExistence(timeout: 8))
        shelfRow.tap()
        XCTAssertTrue(app.buttons["New sub-shelf"].firstMatch.waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1)
    }

    private func back() {
        app.navigationBars.buttons["BackButton"].firstMatch.tap()
        Thread.sleep(forTimeInterval: 1.5)
    }

    private func swipeBack() {
        let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.0, dy: 0.5))
        from.press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5)))
        Thread.sleep(forTimeInterval: 1.5)
    }

    private func assertHome(_ how: String) {
        XCTAssertTrue(home.exists && home.isHittable, "still in the shelf: \(how)")
        if !(home.exists && home.isHittable) { back() }
    }

    func testAShelfIsLeftInOneStep() {
        openShelf(); back(); assertHome("button")
        openShelf(); swipeBack(); assertHome("swipe")

        // From the row's bare part, where only the list hears the tap.
        XCTAssertTrue(shelfRow.waitForExistence(timeout: 5))
        shelfRow.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 180, dy: 10)).tap()
        Thread.sleep(forTimeInterval: 1.5)
        back(); assertHome("tapped beside the name")

        shelfRow.doubleTap()
        Thread.sleep(forTimeInterval: 1.5)
        back(); assertHome("double tap")
    }

    func testAShelfIsLeftInOneStepAfterALeaf() {
        openShelf()
        app.staticTexts.byLabel("Shelved One").tap()
        XCTAssertTrue(app.staticTexts.byLabel("New block").waitForExistence(timeout: 8))
        Thread.sleep(forTimeInterval: 1)
        back(); back(); assertHome("after a leaf, button")

        openShelf()
        app.staticTexts.byLabel("Shelved One").tap()
        XCTAssertTrue(app.staticTexts.byLabel("New block").waitForExistence(timeout: 8))
        Thread.sleep(forTimeInterval: 1)
        swipeBack(); swipeBack(); assertHome("after a leaf, swipe")
    }

    func testAnInnerShelfIsLeftInOneStep() {
        openShelf()
        app.staticTexts.byLabel("Inner Shelf").tap()
        XCTAssertTrue(app.staticTexts["No leaves in this shelf yet."].waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1)
        back()
        XCTAssertTrue(app.staticTexts.byLabel("Shelved One").exists, "still in the inner shelf")
        back(); assertHome("from an inner shelf")
    }

    /// The home's selection mode still leaves the shelves out.
    func testAShelfCannotBeTickedOnTheHome() {
        XCTAssertTrue(shelfRow.waitForExistence(timeout: 8))
        app.buttons["selection-mode"].firstMatch.tap()
        let delete = app.buttons["delete-selection"].firstMatch
        XCTAssertTrue(delete.waitForExistence(timeout: 3))
        shelfRow.tap()
        XCTAssertFalse(delete.isEnabled)
        app.buttons["selection-mode"].firstMatch.tap()
        openShelf(); back(); assertHome("after selecting")
    }
}
