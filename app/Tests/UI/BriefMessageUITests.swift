import XCTest

/// The word after an action whose effect is not on screen, and its « Undo »
/// (#824).
final class BriefMessageUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    private func launch(appearance: String = "dark") -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = [
            "--ui-test-data", "--ui-test-shelf",
            "-AppleLanguages", "(fr)", "-AppleLocale", "fr_FR",
            "-pinkha.settings.appearance", appearance,
        ]
        app.launch()
        return app
    }

    private func keep(_ name: String, _ app: XCUIApplication) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// The capsule stands above the floating button, not over it.
    private func assertClearOfTheCreateButton(_ undo: XCUIElement, in app: XCUIApplication) {
        let create = app.buttons["Créer"].firstMatch
        XCTAssertTrue(create.exists)
        XCTAssertLessThanOrEqual(undo.frame.maxY, create.frame.minY)
    }

    func testALeafSwipedToTheCompostComesBack() {
        let app = launch(appearance: "parchment")
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        row.swipeLeft(velocity: .slow)
        app.buttons["Supprimer"].firstMatch.tap()

        let undo = app.buttons["brief-message-undo"]
        XCTAssertTrue(undo.waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Au compost"].exists)
        XCTAssertFalse(row.exists)
        keep("composted", app)
        assertClearOfTheCreateButton(undo, in: app)
        undo.tap()
        XCTAssertTrue(row.waitForExistence(timeout: 5))
    }

    func testALeafMovedToAShelfComesBack() {
        let app = launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 2")
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        row.press(forDuration: 1.2)
        app.buttons["Move to shelf…"].firstMatch.tap()
        app.buttons["Seeded Shelf"].firstMatch.tap()

        let undo = app.buttons["brief-message-undo"]
        XCTAssertTrue(undo.waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Déplacée vers « Seeded Shelf »"].exists)
        XCTAssertFalse(row.exists)
        keep("moved-to-a-shelf", app)
        assertClearOfTheCreateButton(undo, in: app)
        undo.tap()
        XCTAssertTrue(row.waitForExistence(timeout: 5))
    }
}
