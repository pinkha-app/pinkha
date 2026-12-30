import XCTest

/// The line being written stands clear of the keyboard, not flush with it.
final class CaretRoomUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    /// Room under the written paragraph, above the keyboard's own bar: the 72
    /// points kept under the caret, less a line when the caret is on the
    /// first of two.
    private let leastRoom: CGFloat = 50

    func testATappedParagraphStopsWellAboveTheKeyboard() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-clean", "--ui-test-long-leaves"]
        app.launch()
        let row = app.staticTexts.byLabel("Long Leaf")
        XCTAssertTrue(row.waitForExistence(timeout: 20))
        row.tap()
        XCTAssertTrue(app.buttons["leaf-arrow.uturn.backward"].waitForExistence(timeout: 10))
        app.swipeUp()

        for height in [0.74, 0.62] {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.4, dy: height)).tap()
            let hide = app.buttons["Hide Keyboard"]
            XCTAssertTrue(hide.waitForExistence(timeout: 5), "the keyboard did not show")
            Thread.sleep(forTimeInterval: 1)
            let written = app.textViews.matching(NSPredicate(format: "hasKeyboardFocus == true")).firstMatch
            XCTAssertTrue(written.exists)
            let room = hide.frame.minY - written.frame.maxY
            let shot = XCTAttachment(screenshot: app.screenshot())
            shot.name = "caret-\(height)-room-\(Int(room))"
            shot.lifetime = .keepAlways
            add(shot)
            XCTAssertGreaterThan(room, leastRoom, "tapped at \(height)")
            // Writing on keeps the same room.
            for _ in 0..<3 { app.keyboards.buttons["Return"].firstMatch.tap() }
            Thread.sleep(forTimeInterval: 1)
            let caretBlock = app.textViews.matching(NSPredicate(format: "hasKeyboardFocus == true")).firstMatch
            let roomAfterWriting = hide.frame.minY - caretBlock.frame.maxY
            XCTAssertGreaterThan(roomAfterWriting, leastRoom, "after three new lines, tapped at \(height)")
            hide.tap()
            XCTAssertTrue(hide.waitForNonExistence(timeout: 5))
        }
    }
}
