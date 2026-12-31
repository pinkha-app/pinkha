import XCTest

/// Scrolling a leaf gathers its top bar into the lock (#670), and the blur
/// behind it shrinks (#666). The pictures are kept: the blur is only seen
/// there.
final class BarGatheringUITests: XCTestCase {
    override func setUpWithError() throws { continueAfterFailure = false }

    func testTheBarGathersIntoALockThatAnswers() { followTheBar(in: "Long Leaf") }

    func testTheBarGathersOverACover() { followTheBar(in: "Long Covered Leaf") }

    private func followTheBar(in title: String) {
        let app = open(title)
        let options = app.buttons["Leaf options"], select = app.buttons["select-blocks"]
        XCTAssertTrue(options.waitForExistence(timeout: 10))
        keep(app, "\(title) 1 at the top")

        drag(app, from: 0.8, to: 0.2)
        XCTAssertTrue(options.waitForNonExistence(timeout: 3), "the bar did not gather")
        XCTAssertFalse(select.exists)
        XCTAssertEqual(app.buttons.matching(identifier: "Lock").count, 1, "the lock is there twice")
        let back = app.navigationBars.buttons["BackButton"]
        XCTAssertFalse(back.exists && back.isHittable, "the way back can still be touched")
        XCTAssertTrue(app.navigationBars.firstMatch.exists, "the bar left, and its safe area with it")
        keep(app, "\(title) 2 gathered")

        app.buttons["Lock"].tap()
        XCTAssertTrue(app.buttons["Unlock"].waitForExistence(timeout: 3))
        keep(app, "\(title) 3 locked")
        app.buttons["Unlock"].tap()
        XCTAssertTrue(app.buttons["Lock"].waitForExistence(timeout: 3))
        XCTAssertFalse(options.exists, "turning the lock spread the bar")
        XCTAssertFalse(back.exists && back.isHittable, "turning the lock brought the way back")

        drag(app, from: 0.3, to: 0.7)
        XCTAssertTrue(options.waitForExistence(timeout: 3), "scrolling up did not spread the bar")
        XCTAssertTrue(select.isHittable)
        XCTAssertTrue(back.isHittable)
        keep(app, "\(title) 4 spread again")
        // A bar that closes up moves the safe area, and the page with it: that
        // read as a scroll down, and gathered the bar again.
        XCTAssertTrue(options.exists, "the bar gathered again by itself")
    }

    /// Reopened where it was left, a leaf has rows above that were never drawn.
    /// Coming to them corrects their height, and moves the page's own count of
    /// how far it is: that is no scroll down, and the bar stays open.
    func testScrollingUpToRowsNeverDrawnOpensTheBarOnce() {
        let app = open("Uneven Leaf", "--ui-test-uneven-leaf")
        let options = app.buttons["Leaf options"]
        XCTAssertTrue(options.waitForExistence(timeout: 10))
        app.buttons["Lock"].tap()
        XCTAssertTrue(app.buttons["Unlock"].waitForExistence(timeout: 3))
        keep(app, "uneven 1 spread")
        for _ in 0..<8 { app.swipeUp(velocity: .fast) }
        XCTAssertTrue(options.waitForNonExistence(timeout: 3))
        keep(app, "uneven 2 gathered")
        let window = app.windows.firstMatch
        window.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.5)).press(
            forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)))
        let row = app.staticTexts.matching(NSPredicate(format: "label == %@", "Uneven Leaf")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        row.tap()
        XCTAssertTrue(options.waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1)
        drag(app, from: 0.5, to: 0.45)
        XCTAssertTrue(options.waitForNonExistence(timeout: 3))
        for _ in 0..<5 {
            window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3)).press(
                forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.7)),
                withVelocity: 150, thenHoldForDuration: 0.1)
            XCTAssertTrue(options.exists, "the bar gathered again while scrolling up")
        }
        keep(app, "uneven 3 spread again")
    }

    func testTheSwipeBackWorksWhileGathered() { swipeBack(from: 0.002, locked: false) }

    /// A locked leaf goes back from anywhere on the page.
    func testTheSwipeBackWorksWhileGatheredAndLocked() { swipeBack(from: 0.3, locked: true) }

    private func swipeBack(from start: CGFloat, locked: Bool) {
        let app = open("Long Leaf")
        XCTAssertTrue(app.buttons["Leaf options"].waitForExistence(timeout: 10))
        drag(app, from: 0.8, to: 0.2)
        XCTAssertTrue(app.buttons["Leaf options"].waitForNonExistence(timeout: 3))
        if locked {
            app.buttons["Lock"].tap()
            XCTAssertTrue(app.buttons["Unlock"].waitForExistence(timeout: 3))
        }
        let window = app.windows.firstMatch
        window.coordinate(withNormalizedOffset: CGVector(dx: start, dy: 0.5)).press(
            forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)))
        XCTAssertTrue(app.staticTexts["Long Covered Leaf"].firstMatch.waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons[locked ? "Unlock" : "Lock"].exists)
        keep(app, "library after the swipe")
    }

    func testFullTextIsLeftFromWhereTheLockStood() throws {
        let app = open("Long Leaf")
        XCTAssertTrue(app.buttons["Leaf options"].waitForExistence(timeout: 10))
        drag(app, from: 0.8, to: 0.2)
        XCTAssertTrue(app.buttons["Leaf options"].waitForNonExistence(timeout: 3))
        // Held on a text that can still be edited, two fingers select in it.
        app.buttons["Lock"].tap()
        XCTAssertTrue(app.buttons["Unlock"].waitForExistence(timeout: 3))
        let lock = app.buttons["Unlock"].frame
        let window = app.windows.firstMatch.frame
        try MultiTouch.press([CGPoint(x: window.midX - 60, y: window.midY),
                              CGPoint(x: window.midX + 60, y: window.midY + 60)], for: 0.8)
        let exit = app.buttons["Exit reader mode"]
        XCTAssertTrue(exit.waitForExistence(timeout: 4))
        XCTAssertEqual(exit.frame.midX, lock.midX, accuracy: 4)
        XCTAssertEqual(exit.frame.midY, lock.midY, accuracy: 4)
        keep(app, "full text, from the gathered bar")
        exit.tap()
        XCTAssertTrue(app.buttons["Leaf options"].waitForExistence(timeout: 4))
    }

    private func open(_ title: String, _ arguments: String...) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = [
            "--store-screenshots", "--ui-test-long-leaves",
            "-pinkha.settings.theme", "original", "-pinkha.settings.defaultReaderSettings", "none",
        ] + arguments
        app.launch()
        let row = app.staticTexts.matching(NSPredicate(format: "label == %@", title)).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 30))
        row.tap()
        return app
    }

    private func drag(_ app: XCUIApplication, from start: CGFloat, to end: CGFloat) {
        let window = app.windows.firstMatch
        window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: start)).press(
            forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: end)),
            withVelocity: 250, thenHoldForDuration: 0.3)
    }

    private func keep(_ app: XCUIApplication, _ name: String) {
        Thread.sleep(forTimeInterval: 1)
        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}
