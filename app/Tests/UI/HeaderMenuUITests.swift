import XCTest

/// The cover and icon menus show what they offer: recent pictures, built-in
/// covers and icons are drawn, not only named.
final class HeaderMenuUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    private func openLeaf(_ title: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-long-leaves", "--ui-test-cover-menu"]
        app.launch()
        let leaf = app.staticTexts.byLabel(title)
        XCTAssertTrue(leaf.waitForExistence(timeout: 8))
        leaf.tap()
        return app
    }

    private func keep(_ name: String, _ app: XCUIApplication) {
        Thread.sleep(forTimeInterval: 0.8)
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testARecentCoverIsPickedByItsPicture() {
        let app = openLeaf("Long Leaf")
        let add = app.buttons["Add cover"].firstMatch
        XCTAssertTrue(add.waitForExistence(timeout: 8))
        add.tap()
        XCTAssertTrue(app.buttons["Nebula"].firstMatch.waitForExistence(timeout: 5))
        keep("cover-menu", app)
        XCTAssertTrue(app.buttons["Recent cover 1"].firstMatch.exists)
        XCTAssertFalse(app.buttons["Recent cover 6"].firstMatch.exists)
        app.buttons["Recent cover 1"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Change cover"].firstMatch.waitForExistence(timeout: 5))
        keep("cover-picked", app)
        XCTAssertTrue(app.descendants(matching: .any)["leaf-cover-ui-test-mist.jpg"].firstMatch.exists)
        app.buttons["Change cover"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Nebula"].firstMatch.waitForExistence(timeout: 5))
        keep("cover-menu-change", app)
    }

    func testRecentIconsAreDrawn() {
        let app = openLeaf("Long Leaf")
        let add = app.buttons["Add icon"].firstMatch
        XCTAssertTrue(add.waitForExistence(timeout: 8))
        add.tap()
        let book = app.buttons["book closed fill"].firstMatch
        XCTAssertTrue(book.waitForExistence(timeout: 5))
        keep("icon-menu", app)
        XCTAssertFalse(app.buttons["sf:book.closed.fill"].firstMatch.exists)
        book.tap()
        XCTAssertTrue(app.buttons["Change icon"].firstMatch.waitForExistence(timeout: 5))
        keep("icon-picked", app)
    }
}
