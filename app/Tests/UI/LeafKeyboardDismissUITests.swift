import XCTest

// The undo pill and the edit button come back to the bottom of the leaf once
// the keyboard is gone, however it was put away (#530), and the pill's two
// pinned buttons stay on screen while its tools scroll (#531).

final class LeafKeyboardDismissUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    private func launch(_ arguments: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-clean", "--ui-test-long-leaves"] + arguments
        app.launch()
        return app
    }

    private func editButton(_ app: XCUIApplication) -> XCUIElement { app.buttons["leaf-arrow.uturn.backward"] }
    private func hideButton(_ app: XCUIApplication) -> XCUIElement { app.buttons["Hide Keyboard"] }

    private func open(_ title: String, in app: XCUIApplication) {
        let row = app.staticTexts.matching(NSPredicate(format: "label == %@", title)).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20))
        row.tap()
        XCTAssertTrue(editButton(app).waitForExistence(timeout: 10))
    }

    private func edit(_ app: XCUIApplication, at dy: Double = 0.45) {
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.4, dy: dy)).tap()
        XCTAssertTrue(hideButton(app).waitForExistence(timeout: 5), "the keyboard did not show")
    }

    private func assertBackAtTheBottom(_ app: XCUIApplication, _ resting: CGFloat, after how: String) {
        XCTAssertTrue(editButton(app).waitForExistence(timeout: 5), "\(how): the edit button never came back")
        let settled = XCTNSPredicateExpectation(
            predicate: NSPredicate { [self] _, _ in abs(editButton(app).frame.maxY - resting) < 3 }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [settled], timeout: 4), .completed,
                       "\(how): the edit button rests at \(editButton(app).frame.maxY), not \(resting)")
    }

    func testTheEditButtonReturnsToTheBottomHoweverTheKeyboardLeaves() {
        let app = launch()
        open("Long Leaf", in: app)
        // Away from the top, where a drag down closes the leaf instead.
        app.swipeUp(); app.swipeUp()
        let resting = editButton(app).frame.maxY

        edit(app)
        hideButton(app).tap()
        assertBackAtTheBottom(app, resting, after: "Hide Keyboard")

        edit(app)
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.35)).press(
            forDuration: 0.02,
            thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95)),
            withVelocity: 300, thenHoldForDuration: 0)
        if hideButton(app).exists { hideButton(app).tap() }
        assertBackAtTheBottom(app, resting, after: "a drag")

        // From one block to another: UIKit counts the accessory twice for an
        // instant, which is the height the author's page was stuck at.
        edit(app)
        edit(app, at: 0.25)
        hideButton(app).tap()
        assertBackAtTheBottom(app, resting, after: "a move between blocks")

        XCUIDevice.shared.press(.home)
        app.activate()
        assertBackAtTheBottom(app, resting, after: "a trip to the background")
    }

    func testThePinnedButtonsStayWhileTheToolsScroll() {
        let app = launch()
        open("Long Leaf", in: app)
        edit(app)
        let lineBreak = app.buttons["Line Break"]
        let before = (lineBreak.frame, hideButton(app).frame)
        XCTAssertTrue(lineBreak.isHittable)
        XCTAssertTrue(hideButton(app).isHittable)
        XCTAssertLessThanOrEqual(before.1.maxX, app.frame.maxX)

        let indent = app.buttons["Indent"]
        XCTAssertFalse(indent.isHittable, "every tool fits: nothing scrolls, the test proves nothing")
        let tools = app.scrollViews["keyboard-pill-tools"]
        tools.swipeLeft(); tools.swipeLeft()
        XCTAssertTrue(indent.isHittable, "the last tool cannot be reached")
        XCTAssertEqual(lineBreak.frame, before.0)
        XCTAssertEqual(hideButton(app).frame, before.1)

        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "keyboard-pill"; shot.lifetime = .keepAlways; add(shot)
        hideButton(app).tap()
        XCTAssertTrue(editButton(app).waitForExistence(timeout: 5))
    }
}
