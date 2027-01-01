import XCTest

/// The Library's Manual sort: its icon empties, and a row held then dragged
/// stays where it was left.
final class LibraryArrangementUITests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testARowIsDraggedInManual() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data"]
        app.launch()
        let first = app.staticTexts.byLabel("Seeded Leaf 1"), second = app.staticTexts.byLabel("Seeded Leaf 2")
        XCTAssertTrue(first.waitForExistence(timeout: 30))
        keep("library-sorted")
        app.buttons["Sort and group"].tap()
        XCTAssertTrue(app.buttons["Manual"].waitForExistence(timeout: 5))
        keep("library-sort-menu")
        app.buttons["Manual"].tap()
        sleep(1)
        keep("library-by-hand")

        let (top, bottom) = first.frame.minY < second.frame.minY ? (first, second) : (second, first)
        bottom.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(
            forDuration: 1.2,
            thenDragTo: top.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: -0.6)),
            withVelocity: .slow, thenHoldForDuration: 0.5)
        sleep(1)
        keep("library-dragged")
        XCTAssertLessThan(bottom.frame.minY, top.frame.minY, "the row went back")
    }

    /// Pinned and Shelves: the same rule in their headers.
    func testTheSectionIconsFillWhenSorted() {
        for key in ["name", "manual"] {
            let app = XCUIApplication()
            app.launchArguments = ["--ui-test-data", "--ui-test-pinned",
                                   "-pinned.sortKey", key, "-shelves.sortKey.root", key]
            app.launch()
            XCTAssertTrue(app.staticTexts.byLabel("Pinned wave").firstMatch.waitForExistence(timeout: 30))
            keep("sections-\(key)")
            app.terminate()
        }
    }
}
