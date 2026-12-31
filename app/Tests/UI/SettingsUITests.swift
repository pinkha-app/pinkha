import XCTest

/// Settings as a list of subjects, and the tools of the library in it.
@MainActor
final class SettingsUITests: XCTestCase {
    override func setUp() {
        super.setUp()
        continueAfterFailure = false
    }

    private func openSettings(_ extra: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-settings",
                               "-AppleLanguages", "(fr)", "-AppleLocale", "fr_FR"] + extra
        app.launch()
        XCTAssertTrue(app.navigationBars["Réglages"].waitForExistence(timeout: 20), "Settings did not open")
        return app
    }

    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }

    /// Lazy rows out of sight do not exist yet.
    private func reach(_ element: XCUIElement, in app: XCUIApplication) {
        for _ in 0..<6 where !(element.exists && element.isHittable) { app.swipeUp(velocity: .slow) }
        XCTAssertTrue(element.isHittable, "\(element) is out of reach")
    }

    func testAToolOfTheLibraryOpensOverSettings() {
        let app = openSettings()
        keep("settings")
        let compost = app.buttons["settings-compost"]
        reach(compost, in: app)
        keep("settings-library")
        app.buttons["settings-import"].tap()
        XCTAssertTrue(app.buttons["Bear"].waitForExistence(timeout: 5))
        keep("settings-import")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.12)).tap()
        XCTAssertTrue(app.buttons["Bear"].waitForNonExistence(timeout: 5))
        app.swipeUp()
        keep("settings-danger")
        compost.tap()
        XCTAssertTrue(app.navigationBars["Compost"].waitForExistence(timeout: 5))
    }

    func testTheColorsOfNotionHaveTheirScreen() {
        let app = openSettings()
        let row = app.buttons["settings-notion-colors"]
        reach(row, in: app)
        row.tap()
        XCTAssertTrue(app.navigationBars["Couleurs de Notion"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["notion-colors-bring"].exists)
        keep("notion-colors")
    }

    /// Light or Dark rebuilds the sheet: the reader must stay on the page.
    func testChoosingDarkStaysOnThePage() {
        let app = openSettings()
        app.buttons["settings-appearance"].tap()
        XCTAssertTrue(app.navigationBars["Apparence"].waitForExistence(timeout: 5))
        app.segmentedControls.buttons.element(boundBy: 2).tap()
        sleep(1)
        XCTAssertTrue(app.navigationBars["Apparence"].exists)
        keep("appearance")
        app.segmentedControls.buttons.element(boundBy: 0).tap()
    }

    func testTheCardsCanCloseAfterADelayOfOnesOwn() {
        let app = openSettings()
        app.buttons["settings-recents"].tap()
        app.buttons["recents-closing-mode"].tap()
        app.buttons["Une par une"].tap()
        let delay = app.buttons["recents-delay"]
        XCTAssertTrue(delay.waitForExistence(timeout: 5))
        keep("recents-one-by-one")
        delay.tap()
        let custom = app.buttons["Personnalisé"]
        reach(custom, in: app)
        custom.tap()
        XCTAssertTrue(app.pickerWheels.firstMatch.waitForExistence(timeout: 5))
        sleep(1)
        XCTAssertTrue(app.pickerWheels.firstMatch.isHittable, "the wheels are out of sight")
        XCTAssertEqual(app.pickerWheels.count, 3)
        keep("recents-wheels")
    }
}
