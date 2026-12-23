import XCTest

// The two « Locked leaves » settings (#532): a leaf locks itself once left,
// and a locked leaf shows in full text. Both are off unless asked for.

final class LockedLeafUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    /// One seed at a time: with both, the rows run down under the create
    /// bubble, and a tap on the last one creates a book.
    private func launch(seed: String = "--ui-test-data",
                        lockOnLeaving: Bool = false, fullText: Bool = false) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = [
            "--ui-test-clean", seed,
            "-pinkha.settings.bookPageTurn", "slide",
            "-pinkha.settings.locksLeafOnLeaving", lockOnLeaving ? "YES" : "NO",
            "-pinkha.settings.readsLockedLeavesInFullText", fullText ? "YES" : "NO",
        ]
        app.launch()
        return app
    }

    private func open(_ title: String, in app: XCUIApplication) {
        let row = app.staticTexts.matching(NSPredicate(format: "label == %@", title)).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20), "\(title) is not on the Library home")
        row.tap()
    }

    private func lock(_ app: XCUIApplication) -> XCUIElement { app.buttons["Lock"].firstMatch }
    private func unlock(_ app: XCUIApplication) -> XCUIElement { app.buttons["Unlock"].firstMatch }
    private func exitFullText(_ app: XCUIApplication) -> XCUIElement { app.buttons["Exit reader mode"] }

    private func goBack(_ app: XCUIApplication) {
        app.navigationBars.buttons.element(boundBy: 0).tap()
        // The home is back once its own bar is: a row tapped during the pop
        // is a tap on the leaf that leaves.
        XCTAssertTrue(app.buttons["Select"].waitForExistence(timeout: 5), "the Library home did not come back")
        XCTAssertTrue(app.buttons["Lock"].firstMatch.waitForNonExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Unlock"].firstMatch.waitForNonExistence(timeout: 5))
    }

    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name; shot.lifetime = .keepAlways; add(shot)
    }

    func testWithoutTheSettingsNothingLocksOrHides() {
        let app = launch()
        open("Seeded Leaf 1", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        goBack(app)
        open("Seeded Leaf 1", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8), "the leaf locked itself without being asked")
        lock(app).tap()
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 3))
        XCTAssertFalse(exitFullText(app).waitForExistence(timeout: 1.5))
    }

    func testGoingBackSwitchingTabAndBackgroundingLock() {
        let app = launch(lockOnLeaving: true)
        open("Seeded Leaf 1", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        goBack(app)
        open("Seeded Leaf 1", in: app)
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 8), "going back did not lock")

        unlock(app).tap()
        XCTAssertTrue(lock(app).waitForExistence(timeout: 3))
        app.tabBars.buttons["Books"].firstMatch.tap()
        XCTAssertTrue(lock(app).waitForNonExistence(timeout: 5))
        app.tabBars.buttons["Library"].firstMatch.tap()
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 5), "switching tab did not lock")

        unlock(app).tap()
        XCTAssertTrue(lock(app).waitForExistence(timeout: 3))
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 5), "the background did not lock")
    }

    func testTurningThePageLocksTheLeafLeftBehind() {
        let app = launch(seed: "--ui-test-book", lockOnLeaving: true)
        open("Page One", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        turn(app, from: 0.99, to: 0.2)
        XCTAssertTrue(title("Page Two", app).waitForExistence(timeout: 5))
        XCTAssertTrue(lock(app).waitForExistence(timeout: 3), "the leaf that arrives must stay open")
        turn(app, from: 0.01, to: 0.8)
        XCTAssertTrue(title("Page One", app).waitForExistence(timeout: 5))
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 3), "turning the page did not lock")
    }

    func testLockingEntersFullTextAndUnlockingLeavesIt() {
        let app = launch(fullText: true)
        open("Seeded Leaf 1", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        lock(app).tap()
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4), "locking did not enter full text")
        XCTAssertFalse(app.navigationBars.buttons["Unlock"].exists)
        keep("full-text")

        exitFullText(app).tap()
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 4))
        // The leaf is still locked: the reader asked for the controls, they stay.
        XCTAssertFalse(exitFullText(app).waitForExistence(timeout: 1.5))
        unlock(app).tap()
        XCTAssertTrue(app.buttons["Add block"].waitForExistence(timeout: 4), "unlocking did not bring the editor back")
        keep("unlocked")
    }

    func testALeafOpenedLockedShowsInFullTextAndTheLibraryDoesNot() {
        let app = launch(lockOnLeaving: true, fullText: true)
        open("Seeded Leaf 1", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        goBack(app)
        open("Seeded Leaf 1", in: app)
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 5), "a leaf opened locked is not in full text")
        keep("opened-locked")

        exitFullText(app).tap()
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 4))
        goBack(app)
        XCTAssertTrue(app.staticTexts["Seeded Leaf 2"].firstMatch.waitForExistence(timeout: 5))
        XCTAssertFalse(exitFullText(app).exists)
        XCTAssertTrue(app.tabBars.firstMatch.exists)
    }

    private func title(_ text: String, _ app: XCUIApplication) -> XCUIElement {
        app.textViews.matching(NSPredicate(format: "value == %@", text)).firstMatch
    }

    private func turn(_ app: XCUIApplication, from: Double, to: Double) {
        app.coordinate(withNormalizedOffset: CGVector(dx: from, dy: 0.6)).press(
            forDuration: 0.05,
            thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: to, dy: 0.6)),
            withVelocity: .slow, thenHoldForDuration: 0.4)
    }
}
