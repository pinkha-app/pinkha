import XCTest

/// The « + » floats under the thumb of the chosen hand, clear of the tab bar (#745).
@MainActor
final class FloatingButtonsSideUITests: XCTestCase {
    func testRightByDefault() {
        let (button, screen) = launch(hand: nil)
        XCTAssertGreaterThan(button.midX, screen.midX)
    }

    func testLeftWhenChosen() {
        let (button, screen) = launch(hand: "left")
        XCTAssertLessThan(button.midX, screen.midX)
    }

    func testTheChoiceIsInTheAppearanceSettings() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-settings"]
        app.launch()
        let appearance = app.buttons["Appearance"].firstMatch
        XCTAssertTrue(appearance.waitForExistence(timeout: 20))
        appearance.tap()
        let left = app.buttons["Left-handed"].firstMatch
        for _ in 0..<4 where !(left.exists && left.isHittable) { app.swipeUp() }
        left.tap()
        XCTAssertTrue(left.isSelected)
        keepPicture("settings")
        app.buttons["Right-handed"].firstMatch.tap()
    }

    private func launch(hand: String?) -> (CGRect, CGRect) {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data"]
        if let hand { app.launchArguments += ["-pinkha.settings.handedness", hand] }
        app.launch()
        let button = app.buttons["create-menu"].firstMatch
        XCTAssertTrue(button.waitForExistence(timeout: 20))
        keepPicture(hand ?? "right")
        let tabBar = app.tabBars.firstMatch
        XCTAssertLessThan(button.frame.maxY + 12, tabBar.frame.minY)
        return (button.frame, app.windows.firstMatch.frame)
    }

    private func keepPicture(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}
