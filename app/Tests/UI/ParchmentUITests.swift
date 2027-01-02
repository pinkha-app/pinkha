import XCTest

/// The whole app on parchment, and back (#812).
final class ParchmentUITests: XCTestCase {
    private func keep(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }

    private func walk(_ appearance: String) {
        let app = XCUIApplication()
        app.launchArguments = ["--store-screenshots", "-pinkha.settings.appearance", appearance]
        app.launch()
        XCTAssertTrue(app.staticTexts["Journal"].waitForExistence(timeout: 20))
        sleep(2)
        keep("\(appearance)-library")
        for tab in ["Desk", "Books"] {
            app.tabBars.buttons[tab].tap()
            sleep(2)
            keep("\(appearance)-\(tab)")
        }
        app.tabBars.buttons["Library"].tap()
        sleep(1)
        app.staticTexts["Five days in Lisbon"].firstMatch.tap()
        sleep(3)
        keep("\(appearance)-leaf")
    }

    func testEveryScreenOnParchment() { walk("parchment") }
    func testEveryScreenInTheLight() { walk("light") }

    func testChoosingParchmentInSettings() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-settings"]
        app.launch()
        let appearance = app.buttons["Appearance"].firstMatch
        XCTAssertTrue(appearance.waitForExistence(timeout: 20))
        appearance.tap()
        let parchment = app.buttons["Parchment"].firstMatch
        XCTAssertTrue(parchment.waitForExistence(timeout: 5))
        keep("choice-before")
        parchment.tap()
        sleep(2)
        keep("choice-after")
        app.buttons["System"].firstMatch.tap()
        sleep(2)
        keep("choice-back")
    }
}
