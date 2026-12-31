import XCTest

final class ClayPotUITests: XCTestCase {
    override func setUpWithError() throws { continueAfterFailure = false }

    private func keep(_ app: XCUIApplication, _ name: String) {
        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }

    /// The pot takes the finger for itself: dragging it down must not close
    /// the sheet it is in.
    func testTurnsUnderTheFingerWithoutClosingTheSheet() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-clay-pot"]
        app.launch()
        let pot = app.descendants(matching: .any)["clay-pot"]
        XCTAssertTrue(pot.waitForExistence(timeout: 20))
        sleep(1)
        keep(app, "home")

        let middle = pot.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45))
        let low = pot.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.75))
        middle.press(forDuration: 0.05, thenDragTo: low, withVelocity: .slow, thenHoldForDuration: 0.2)
        XCTAssertTrue(pot.exists && pot.isHittable, "the sheet closed under the finger")
        keep(app, "dragged down")

        low.press(forDuration: 0.05, thenDragTo: pot.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.1)),
                  withVelocity: .slow, thenHoldForDuration: 0.2)
        keep(app, "dragged up")

        pot.pinch(withScale: 2, velocity: 2)
        keep(app, "closer")

        pot.doubleTap()
        sleep(1)
        XCTAssertTrue(pot.isHittable)
        keep(app, "put back")
    }
}
