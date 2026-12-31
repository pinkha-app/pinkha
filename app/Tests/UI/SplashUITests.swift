import XCTest

final class SplashUITests: XCTestCase {
    override func setUpWithError() throws { continueAfterFailure = false }

    private func openedApp(_ arguments: [String]) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data"] + arguments
        app.launch()
        return app
    }

    /// The splash leaves by itself once the light has passed.
    func testTheAppOpensAfterTheRayOfLight() {
        let app = openedApp(["--ui-test-splash"])
        let tab = app.tabBars.buttons.firstMatch
        XCTAssertTrue(tab.waitForExistence(timeout: 20))
        let isReachable = XCTNSPredicateExpectation(predicate: NSPredicate(format: "isHittable == true"), object: tab)
        XCTAssertEqual(XCTWaiter.wait(for: [isReachable], timeout: 10), .completed)
        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = "after the splash"
        picture.lifetime = .keepAlways
        add(picture)
    }
}
