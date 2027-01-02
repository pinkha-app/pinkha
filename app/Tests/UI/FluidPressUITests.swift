import XCTest

/// What is pressed answers, and always lets the page scroll (#803).
final class FluidPressUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    func testALibraryRowOpensWhetherPressedLongOrShortAndNeverByAScroll() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-clean", "--ui-test-book"]
        app.launch()
        let row = app.staticTexts.matching(NSPredicate(format: "label == %@", "Page Two")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 15))

        let start = row.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        start.press(forDuration: 0.02, thenDragTo: start.withOffset(CGVector(dx: 0, dy: -180)))
        sleep(1)
        let title = app.textViews.matching(NSPredicate(format: "value == %@", "Page Two")).firstMatch
        XCTAssertFalse(title.exists, "a scroll opened the leaf")

        // Not 0.5 s and more: that is the row's menu.
        for duration in [0.3, 0.03] {
            XCTAssertTrue(row.waitForExistence(timeout: 5))
            row.press(forDuration: duration)
            XCTAssertTrue(title.waitForExistence(timeout: 6), "pressed \(duration) s, it did not open")
            sleep(1)
            app.navigationBars.buttons.firstMatch.tap()
            sleep(2)
        }

        row.press(forDuration: 1.2)
        XCTAssertTrue(app.menuItems.firstMatch.waitForExistence(timeout: 3) || app.collectionViews.buttons.count > 0)
    }
}
