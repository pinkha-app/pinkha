import XCTest

/// After an update, what it brings is shown once, and stays in Settings.
@MainActor
final class WhatsNewUITests: XCTestCase {
    func testShownOnceThenKeptInSettings() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-whats-new", "-whats-new.last-seen", "an older one"]
        app.launch()
        let goOn = app.buttons["whats-new-continue"].firstMatch
        XCTAssertTrue(goOn.waitForExistence(timeout: 30))
        XCTAssertTrue(goOn.isHittable)
        keepPicture("whats-new")
        goOn.tap()
        XCTAssertTrue(goOn.waitForNonExistence(timeout: 5))

        // Without the stand-in, the app reads what closing the page wrote.
        app.terminate()
        app.launchArguments = ["--ui-test-data", "--ui-test-whats-new"]
        app.launch()
        XCTAssertTrue(app.buttons["create-menu"].firstMatch.waitForExistence(timeout: 30))
        XCTAssertFalse(goOn.waitForExistence(timeout: 6))

        app.navigationBars.buttons["Settings"].firstMatch.tap()
        let row = app.buttons["settings-whatsNew"].firstMatch
        for _ in 0..<6 where !(row.exists && row.isHittable) { app.swipeUp() }
        row.tap()
        XCTAssertTrue(app.descendants(matching: .any)["whats-new-archive"].firstMatch.waitForExistence(timeout: 5))
        keepPicture("in-settings")
    }

    private func keepPicture(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}
