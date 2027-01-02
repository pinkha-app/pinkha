import XCTest

final class SuperUserUITests: XCTestCase {
    override func setUp() { continueAfterFailure = false }

    func testTheDemoLibraryStaysUntilTheRealOneIsChosen() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-settings"]
        app.launch()
        openSuperUser(in: app)
        app.buttons["Demo library"].tap()
        keep("super-user", of: app)
        app.buttons["Done"].tap()
        XCTAssertTrue(app.staticTexts.byLabel("Seeded Leaf 1").waitForNonExistence(timeout: 10), "the library is still open")
        sleep(1)
        XCTAssertGreaterThan(app.cells.count, 3, "the demo library is not there")
        keep("demo-library", of: app)

        app.terminate()
        app.launch()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 20))
        app.buttons["Done"].tap()
        sleep(1)
        XCTAssertFalse(app.staticTexts.byLabel("Seeded Leaf 1").exists, "closing Pinkha left the demo")
        XCTAssertGreaterThan(app.cells.count, 3)

        app.terminate()
        app.launch()
        openSuperUser(in: app)
        app.buttons["My library"].tap()
        app.buttons["Done"].tap()
        XCTAssertTrue(app.staticTexts.byLabel("Seeded Leaf 1").waitForExistence(timeout: 10), "the library is not back")
    }

    func testTheSwitchGoesBackWithoutARelaunch() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-settings"]
        app.launch()
        openSuperUser(in: app)
        app.buttons["Empty library"].tap()
        app.buttons["My library"].tap()
        app.buttons["Done"].tap()
        XCTAssertTrue(app.staticTexts.byLabel("Seeded Leaf 1").waitForExistence(timeout: 10))
    }

    private func openSuperUser(in app: XCUIApplication) {
        let row = app.buttons["settings-superUser"]
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 20))
        for _ in 0..<6 where !(row.exists && row.isHittable) { app.swipeUp() }
        row.tap()
        XCTAssertTrue(app.buttons["Demo library"].waitForExistence(timeout: 5))
    }

    private func keep(_ name: String, of app: XCUIApplication) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
