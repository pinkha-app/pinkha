import XCTest

/// The buttons of a tab's bar come out of those of the tab left (#754):
/// whatever the pace, each bar ends with its own buttons, and they work.
@MainActor
final class BarHandoverUITests: XCTestCase {
    func testEveryBarKeepsItsOwnButtons() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-shelf", "--ui-test-books"]
        app.launch()
        let settings = app.navigationBars.buttons["Settings"].firstMatch
        XCTAssertTrue(settings.waitForExistence(timeout: 20))
        let tab = { (name: String) in app.tabBars.buttons[name].firstMatch.tap() }

        for name in ["Books", "Library", "Desk", "Library", "Inbox", "Library", "Books", "Library"] { tab(name) }
        XCTAssertTrue(settings.waitForExistence(timeout: 5))
        XCTAssertEqual(app.navigationBars.buttons.matching(identifier: "Settings").count, 1)

        settings.tap()
        let done = app.buttons["Done"].firstMatch
        XCTAssertTrue(done.waitForExistence(timeout: 5), "the settings button no longer answers")
        done.tap()
        XCTAssertTrue(done.waitForNonExistence(timeout: 5))

        app.navigationBars.buttons["Select"].firstMatch.tap()
        XCTAssertTrue(settings.waitForNonExistence(timeout: 5), "selecting no longer changes the bar")
    }
}
