import XCTest

/// « Lock a leaf while reading it » (#649).
final class ReadingLockUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    private func launch(delay: Int = 1000, fullText: Bool = false, _ arguments: String...) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-clean", "--ui-test-long-leaves",
                               "-pinkha.settings.locksLeafOnLeaving", "NO",
                               "-pinkha.settings.locksLeafWhileReading", "YES",
                               "-pinkha.settings.readingLockDelay", "\(delay)",
                               "-pinkha.settings.readsLockedLeavesInFullText", fullText ? "YES" : "NO"] + arguments
        app.launch()
        let row = app.staticTexts.byLabel("Long Leaf")
        XCTAssertTrue(row.waitForExistence(timeout: 20))
        row.tap()
        return app
    }

    private func lock(_ app: XCUIApplication) -> XCUIElement { app.buttons["Lock"].firstMatch }
    private func unlock(_ app: XCUIApplication) -> XCUIElement { app.buttons["Unlock"].firstMatch }
    private func hideKeyboard(_ app: XCUIApplication) -> XCUIElement { app.buttons["Hide Keyboard"] }

    private func doubleTapText(_ app: XCUIApplication) {
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.4, dy: 0.45)).doubleTap()
    }

    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name; shot.lifetime = .keepAlways; add(shot)
    }

    func testReadingLocksAndADoubleTapWrites() {
        let app = launch()
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 8), "reading did not lock the leaf")
        keep("locked")

        doubleTapText(app)
        XCTAssertTrue(hideKeyboard(app).waitForExistence(timeout: 5), "the double tap did not open the keyboard")
        XCTAssertTrue(lock(app).exists)
        keep("writing")
        Thread.sleep(forTimeInterval: 2.5)
        XCTAssertTrue(lock(app).exists, "locked under the keyboard")

        app.typeText("Zebra")
        let written = app.textViews.matching(NSPredicate(format: "value CONTAINS %@", "Zebra")).firstMatch
        XCTAssertTrue(written.waitForExistence(timeout: 3), "the caret was not where the finger pointed")
        XCTAssertEqual(written.frame.midY / app.frame.height, 0.45, accuracy: 0.15)

        hideKeyboard(app).tap()
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 5), "writing stopped and the leaf stays open")
    }

    func testAnOpenMenuHoldsTheLockBack() {
        let app = launch(delay: 2500)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 5))
        app.buttons["Leaf options"].firstMatch.tap()
        Thread.sleep(forTimeInterval: 4)
        keep("menu")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.9)).tap()
        XCTAssertTrue(lock(app).waitForExistence(timeout: 2), "locked under the menu")
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 8))
    }

    /// Touched every second or so for longer than the delay: the leaf stays
    /// open, then takes the whole delay again.
    func testEveryTouchStartsTheDelayAgain() {
        let app = launch(delay: 4000)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 5))
        // Downwards, from the top of the leaf: the bar and its lock stay.
        let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let to = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.6))
        let start = Date.now
        var touched = start
        while Date.now.timeIntervalSince(start) < 9 {
            from.press(forDuration: 0.05, thenDragTo: to)
            touched = .now
            XCTAssertTrue(lock(app).exists, "locked although the screen was touched")
        }
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 12), "it never locks once left alone")
        XCTAssertGreaterThan(Date.now.timeIntervalSince(touched), 3, "locked before the end of the delay")
    }

    func testTheReadersOwnLockIgnoresTheDoubleTap() {
        let app = launch(delay: 10_000)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 5))
        lock(app).tap()
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 3))
        doubleTapText(app)
        XCTAssertFalse(hideKeyboard(app).waitForExistence(timeout: 2))
        XCTAssertTrue(unlock(app).exists)
    }

    func testTheDoubleTapOpensAnyLockWhenAsked() {
        let app = launch(delay: 10_000, "-pinkha.settings.doubleTapOpensEveryLock", "YES")
        XCTAssertTrue(lock(app).waitForExistence(timeout: 5))
        lock(app).tap()
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 3))
        doubleTapText(app)
        XCTAssertTrue(hideKeyboard(app).waitForExistence(timeout: 5))
        XCTAssertFalse(unlock(app).exists)
        assertWritingLandsInsideTheLine(app)
    }

    /// The caret goes where the finger pointed, not to an end of the line.
    private func assertWritingLandsInsideTheLine(_ app: XCUIApplication) {
        app.typeText("Zebra")
        let written = app.textViews.matching(NSPredicate(format: "value CONTAINS %@", "Zebra")).firstMatch
        XCTAssertTrue(written.waitForExistence(timeout: 3))
        let text = written.value as? String ?? ""
        XCTAssertFalse(text.hasPrefix("Zebra") || text.hasSuffix("Zebra"), "the caret went to an end: \(text)")
    }

    func testUnlockingByHandLeavesTheLeafOpenUntilItIsScrolled() {
        let app = launch()
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 8))
        unlock(app).tap()
        XCTAssertTrue(lock(app).waitForExistence(timeout: 3))
        XCTAssertFalse(unlock(app).waitForExistence(timeout: 3), "it closed again under the reader's hand")
        // A touch is no scroll.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.6)).tap()
        XCTAssertFalse(unlock(app).waitForExistence(timeout: 3), "a touch closed it")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.7)).press(
            forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)))
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 6), "scrolling did not start the delay")
    }

    func testTheDoubleTapLeavesFullTextToo() {
        let app = launch(fullText: true)
        let exit = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Exit reader mode")).firstMatch
        XCTAssertTrue(exit.waitForExistence(timeout: 8), "a leaf locked by reading shows no full text")
        Thread.sleep(forTimeInterval: 0.6)
        keep("full-text")
        doubleTapText(app)
        XCTAssertTrue(hideKeyboard(app).waitForExistence(timeout: 5))
        XCTAssertFalse(exit.exists)
        keep("written-from-full-text")
        hideKeyboard(app).tap()
        XCTAssertTrue(exit.waitForExistence(timeout: 8), "full text did not come back")
    }
}
