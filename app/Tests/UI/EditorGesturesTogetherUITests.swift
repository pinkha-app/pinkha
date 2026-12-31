import XCTest

// The gestures and modes of the leaf that were built apart and share one
// page: resizing a picture, selecting and moving blocks, turning pages into
// the next book, and locking a leaf on leaving it.

final class EditorGesturesTogetherUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    private func launch(_ arguments: String..., opening title: String) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-clean", "-pinkha.settings.appearance", "dark",
                               "-pinkha.settings.bookPageTurn", "slide"] + arguments
        app.launch()
        let row = app.staticTexts.byLabel(title)
        XCTAssertTrue(row.waitForExistence(timeout: 20), "\(title) never appeared")
        // Clear of the tab bar, which takes the tap on a row behind it.
        for _ in 0..<4 where row.frame.maxY > app.frame.height * 0.75 { app.swipeUp() }
        row.tap()
        XCTAssertTrue(text(title, in: app).waitForExistence(timeout: 10), "\(title) did not open")
        return app
    }

    private func text(_ value: String, in app: XCUIApplication) -> XCUIElement {
        app.textViews.matching(NSPredicate(format: "value == %@", value)).firstMatch
    }

    private func picture(in app: XCUIApplication) -> XCUIElement {
        app.images.matching(NSPredicate(format: "identifier BEGINSWITH 'image-block-'")).firstMatch
    }

    private func handle(in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any)["image-resize-handle"].firstMatch
    }

    private func drag(_ app: XCUIApplication, from start: CGPoint, to end: CGPoint) {
        let origin = app.coordinate(withNormalizedOffset: .zero)
        origin.withOffset(CGVector(dx: start.x, dy: start.y)).press(
            forDuration: 0.05,
            thenDragTo: origin.withOffset(CGVector(dx: end.x, dy: end.y)),
            withVelocity: .slow, thenHoldForDuration: 0.4)
    }

    private func turn(_ app: XCUIApplication, forward: Bool, at y: CGFloat? = nil) {
        let width = app.frame.width, y = y ?? app.frame.height * 0.6
        drag(app, from: CGPoint(x: forward ? width - 3 : 3, y: y),
             to: CGPoint(x: width * (forward ? 0.2 : 0.8), y: y))
    }

    private func enterSelection(_ app: XCUIApplication) {
        app.buttons["select-blocks"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["selection-count"].waitForExistence(timeout: 5))
    }

    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name; shot.lifetime = .keepAlways; add(shot)
    }

    /// At full width the handle comes within a few points of the band where a
    /// page turn starts.
    func testTheHandleResizesAndTheEdgeBesideItTurnsThePage() {
        let app = launch("--ui-test-book", "--ui-test-insert-heic", opening: "Page One")
        XCTAssertTrue(picture(in: app).waitForExistence(timeout: 15))
        XCTAssertTrue(handle(in: app).waitForExistence(timeout: 5))
        keep("full-width-in-a-book")

        turn(app, forward: true, at: picture(in: app).frame.midY)
        XCTAssertTrue(text("Page Two", in: app).waitForExistence(timeout: 5), "the edge beside the picture is dead")
        turn(app, forward: false)
        XCTAssertTrue(text("Page One", in: app).waitForExistence(timeout: 5))

        XCTAssertTrue(handle(in: app).waitForExistence(timeout: 10))
        let before = picture(in: app).frame
        drag(app, from: CGPoint(x: before.maxX - 4, y: before.midY),
             to: CGPoint(x: before.maxX - 104, y: before.midY))
        sleep(1)
        XCTAssertTrue(text("Page One", in: app).exists, "resizing turned the page")
        XCTAssertLessThan(picture(in: app).frame.width, before.width - 60, "the picture kept its size")
        XCTAssertFalse(app.buttons["Delete"].exists, "resizing opened the row's swipe actions")
    }

    func testInSelectionModeNothingResizesAndNoPageTurns() {
        let app = launch("--ui-test-book", "--ui-test-insert-heic", opening: "Page One")
        XCTAssertTrue(handle(in: app).waitForExistence(timeout: 15))
        enterSelection(app)
        XCTAssertTrue(handle(in: app).waitForNonExistence(timeout: 3), "the handle is still there")
        keep("picture-in-selection-mode")
        let width = picture(in: app).frame.width
        turn(app, forward: true)
        turn(app, forward: true, at: picture(in: app).frame.midY)
        sleep(1)
        XCTAssertTrue(app.staticTexts["selection-count"].exists, "the swipe left the mode")
        XCTAssertTrue(text("Page One", in: app).exists, "the page turned under the selection")
        XCTAssertEqual(picture(in: app).frame.width, width, accuracy: 1)

        app.buttons["Done"].firstMatch.tap()
        XCTAssertTrue(handle(in: app).waitForExistence(timeout: 3))
        turn(app, forward: true)
        XCTAssertTrue(text("Page Two", in: app).waitForExistence(timeout: 5), "pages no longer turn after the mode")
    }

    func testAPictureIsMovedLikeAnyBlock() {
        let app = launch("--ui-test-data", "--ui-test-every-block", opening: "Seeded Leaf 1")
        XCTAssertTrue(text("Fruit", in: app).waitForExistence(timeout: 10))
        sleep(1)
        enterSelection(app)
        for _ in 0..<5 where !picture(in: app).isHittable { app.swipeUp(velocity: .slow) }
        sleep(1)
        let last = text("The last paragraph.", in: app)
        XCTAssertGreaterThan(picture(in: app).frame.minY, last.frame.minY)
        let start = picture(in: app).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3))
        start.press(forDuration: 0.8,
                    thenDragTo: last.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.1)),
                    withVelocity: .slow, thenHoldForDuration: 1)
        sleep(1)
        keep("picture-moved")
        XCTAssertLessThan(picture(in: app).frame.minY, last.frame.minY, "the picture did not move")
        XCTAssertTrue(app.staticTexts["selection-count"].exists, "the viewer opened")
    }

    /// The leaf comes back locked: its blocks can no longer be edited, so
    /// neither can the selection.
    func testALeafLockedInTheBackgroundLeavesSelectionMode() {
        let app = launch("--ui-test-data", "--ui-test-every-block",
                         "-pinkha.settings.locksLeafOnLeaving", "YES", "-pinkha.settings.showsRecentsTab", "NO", opening: "Seeded Leaf 1")
        XCTAssertTrue(text("Fruit", in: app).waitForExistence(timeout: 10))
        sleep(1)
        enterSelection(app)
        text("Vegetables", in: app).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        XCTAssertEqual(app.staticTexts["selection-count"].label, "1 selected")
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(app.buttons["Unlock"].firstMatch.waitForExistence(timeout: 5), "the background did not lock")
        XCTAssertFalse(app.staticTexts["selection-count"].exists, "still selecting in a locked leaf")
        XCTAssertFalse(app.buttons["Delete selected blocks"].exists)
        keep("locked-from-the-background")
    }

    func testCrossingIntoTheNextBookLocksOnlyTheLeafLeftBehind() {
        let app = launch("--ui-test-chained-books", "--ui-test-linked-books",
                         "-pinkha.settings.locksLeafOnLeaving", "YES", "-pinkha.settings.showsRecentsTab", "NO", opening: "One End")
        let lock = app.buttons["Lock"].firstMatch, unlock = app.buttons["Unlock"].firstMatch
        XCTAssertTrue(lock.waitForExistence(timeout: 8))
        turn(app, forward: true)
        XCTAssertTrue(text("Two Start", in: app).waitForExistence(timeout: 5), "did not cross")
        XCTAssertTrue(lock.waitForExistence(timeout: 3), "the leaf that arrives must stay open")
        turn(app, forward: false)
        XCTAssertTrue(text("One End", in: app).waitForExistence(timeout: 5), "did not come back")
        XCTAssertTrue(unlock.waitForExistence(timeout: 3), "crossing did not lock")
        turn(app, forward: true)
        XCTAssertTrue(text("Two Start", in: app).waitForExistence(timeout: 5))
        XCTAssertTrue(unlock.waitForExistence(timeout: 3))
        turn(app, forward: true)
        XCTAssertTrue(text("Two End", in: app).waitForExistence(timeout: 5), "stuck in the book crossed into")
        XCTAssertTrue(lock.waitForExistence(timeout: 3))
    }

    func testOneBlockChangesTypeFromItsMenuAndKeepsItsText() {
        let app = launch("--ui-test-data", "--ui-test-every-block", opening: "Seeded Leaf 1")
        let block = text("Vegetables", in: app)
        XCTAssertTrue(block.waitForExistence(timeout: 10))
        sleep(1)
        let bulletX = block.frame.minX
        block.press(forDuration: 1)
        app.buttons["Change to"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Title 2"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Divider"].exists, "a divider would drop the text")
        keep("change-to")
        app.buttons["Title 2"].firstMatch.tap()
        sleep(1)
        XCTAssertTrue(block.exists, "the text is gone")
        XCTAssertNotEqual(block.frame.minX, bulletX, "the type did not change")
        app.buttons["Undo"].firstMatch.tap()
        sleep(1)
        XCTAssertEqual(block.frame.minX, bulletX, accuracy: 1)
    }

    /// Looking at a picture full screen covers the leaf without leaving it.
    func testLookingAtAPictureDoesNotLockTheLeaf() {
        let app = launch("--ui-test-data", "--ui-test-insert-heic",
                         "-pinkha.settings.locksLeafOnLeaving", "YES", "-pinkha.settings.showsRecentsTab", "NO", opening: "Seeded Leaf 1")
        XCTAssertTrue(picture(in: app).waitForExistence(timeout: 15))
        picture(in: app).tap()
        let close = app.buttons["Close"].firstMatch
        XCTAssertTrue(close.waitForExistence(timeout: 5), "the picture did not open")
        close.tap()
        XCTAssertTrue(close.waitForNonExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Lock"].firstMatch.waitForExistence(timeout: 5), "the viewer locked the leaf")
    }
}
