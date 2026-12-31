import XCTest

/// The Pinned section of the Library: a card per leaf (#723).
@MainActor
final class PinnedLeavesUITests: XCTestCase {
    func testPinnedLeavesAreCardsApartAndOpen() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-pinned"]
        app.launch()
        let wave = app.buttons.containing(NSPredicate(format: "label CONTAINS 'Pinned wave'")).firstMatch
        XCTAssertTrue(wave.waitForExistence(timeout: 20))
        // The name alone: a line of the list would add its date.
        XCTAssertTrue(wave.label.hasSuffix("Pinned wave"), wave.label)
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = "pinned"
        picture.lifetime = .keepAlways
        add(picture)
        wave.tap()
        XCTAssertTrue(wave.waitForNonExistence(timeout: 10))
    }
}
