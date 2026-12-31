import XCTest

/// Leaving a leaf, and finding one's way in it: the back swipe and the back
/// button in full text, the title of the bar.
final class LeafNavigationUITests: XCTestCase {

    private let innerTitle = "Inner Leaf, whose name is far too long for the bar of a telephone"
    private let looseTitle = "Loose Leaf, whose name is far too long for the bar of a telephone"

    override func setUpWithError() throws { continueAfterFailure = false }

    private func launch(_ arguments: String...) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-clean", "-pinkha.settings.bookPageTurn", "slide",
                               "-pinkha.settings.readerLongPressFingerCount", "2",
                               "-pinkha.settings.locksLeafOnLeaving", "NO",
                               "-pinkha.settings.readsLockedLeavesInFullText", "NO"] + arguments
        app.launch()
        return app
    }

    private func open(_ title: String, in app: XCUIApplication) {
        let row = app.staticTexts.byLabel(title).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20), "\(title) is not on screen")
        row.tap()
        // No lock in the bar when it opens in full text.
        XCTAssertTrue(app.navigationBars.buttons["BackButton"].firstMatch.waitForExistence(timeout: 8))
        XCTAssertTrue(app.buttons["Select"].waitForNonExistence(timeout: 5))
    }

    /// Locked first: on an open leaf, a press also puts the caret down.
    private func enterFullText(_ app: XCUIApplication) throws {
        app.buttons["Lock"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Unlock"].firstMatch.waitForExistence(timeout: 4))
        let window = app.windows.firstMatch.frame
        try MultiTouch.press([CGPoint(x: window.midX - 60, y: window.midY),
                              CGPoint(x: window.midX + 60, y: window.midY + 60)], for: 0.8)
        XCTAssertTrue(app.buttons["Exit reader mode"].waitForExistence(timeout: 4))
        Thread.sleep(forTimeInterval: 0.6)
    }

    private func swipe(_ app: XCUIApplication, from start: Double, to end: Double, velocity: XCUIGestureVelocity = 900) {
        let window = app.windows.firstMatch
        window.coordinate(withNormalizedOffset: CGVector(dx: start, dy: 0.5)).press(
            forDuration: 0.02,
            thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: end, dy: 0.5)),
            withVelocity: velocity, thenHoldForDuration: 0)
    }

    private func title(_ text: String, _ app: XCUIApplication) -> XCUIElement {
        app.textViews.matching(NSPredicate(format: "value == %@", text)).firstMatch
    }

    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    private func assertOuterLeaf(_ app: XCUIApplication, _ how: String) {
        XCTAssertTrue(app.staticTexts.byLabel(innerTitle).waitForExistence(timeout: 5), "\(how) did not go back")
        XCTAssertTrue(title("Outer Leaf", app).exists, "\(how) went back too far")
    }

    func testBackFromALeafInsideALeafInFullText() throws {
        let app = launch("--ui-test-nested-leaves")
        open("Outer Leaf", in: app)
        for (how, back) in [
            ("the edge swipe", { self.swipe(app, from: 0.01, to: 0.85) }),
            ("the swipe from the middle", { self.swipe(app, from: 0.4, to: 0.95) }),
            ("the back button", { app.navigationBars.buttons["BackButton"].firstMatch.tap() }),
        ] as [(String, () -> Void)] {
            app.staticTexts.byLabel(innerTitle).tap()
            XCTAssertTrue(title(innerTitle, app).waitForExistence(timeout: 5))
            if !app.buttons["Exit reader mode"].exists { try enterFullText(app) }
            keep("full-text-inner")
            back()
            assertOuterLeaf(app, how)
        }
        swipe(app, from: 0.01, to: 0.85)
        XCTAssertTrue(app.buttons["Select"].waitForExistence(timeout: 5), "back to the Library")
    }

    /// A leaf created here, a link, and a link as the Notion import writes it.
    func testLeafBlocksTellALeafFromALink() {
        let app = launch("--ui-test-nested-leaves")
        open("Outer Leaf", in: app)
        XCTAssertTrue(app.images["Leaf in this leaf"].waitForExistence(timeout: 5))
        XCTAssertEqual(app.images.matching(identifier: "Leaf in this leaf").count, 1)
        XCTAssertEqual(app.images.matching(identifier: "Link to a leaf").count, 2)
        keep("leaf-blocks")
        app.images["Link to a leaf"].firstMatch.tap()
        XCTAssertTrue(title("Loose Leaf, whose name is far too long for the bar of a telephone", app)
            .waitForExistence(timeout: 5))
    }

    /// The left edge turns to the page before; with none before, it goes back.
    /// Away from the edge, a swipe always goes back.
    func testInABookTheEdgeGoesBackFromTheFirstPage() throws {
        let app = launch("--ui-test-book")
        open("Page One", in: app)
        try enterFullText(app)
        swipe(app, from: 0.99, to: 0.2)
        XCTAssertTrue(title("Page Two", app).waitForExistence(timeout: 5))
        swipe(app, from: 0.01, to: 0.85)
        XCTAssertTrue(title("Page One", app).waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 0.6)
        swipe(app, from: 0.01, to: 0.85)
        XCTAssertTrue(app.buttons["Select"].waitForExistence(timeout: 5), "the first page keeps its reader")
        // The home is there before the pop is over.
        XCTAssertTrue(app.buttons["Lock"].firstMatch.waitForNonExistence(timeout: 5))

        open("Page Two", in: app)
        swipe(app, from: 0.4, to: 0.95)
        XCTAssertTrue(app.buttons["Select"].waitForExistence(timeout: 5), "the middle of a page does not go back")
    }

    /// The rows of an open leaf answer a right swipe too: theirs starts
    /// further in than the way back.
    func testTheEdgeOfAnOpenLeafGoesBack() {
        let app = launch("--ui-test-nested-leaves")
        for (start, velocity) in [(0.01, 900), (0.09, 900), (0.01, 2500)] as [(Double, XCUIGestureVelocity)] {
            open("Outer Leaf", in: app)
            swipe(app, from: start, to: 0.85, velocity: velocity)
            XCTAssertTrue(app.buttons["Select"].waitForExistence(timeout: 5), "from \(start) at \(velocity)")
            XCTAssertTrue(app.buttons["Lock"].firstMatch.waitForNonExistence(timeout: 5))
        }
        open("Outer Leaf", in: app)
        app.staticTexts.byLabel(innerTitle).firstMatch.tap()
        XCTAssertTrue(title(innerTitle, app).waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 0.6)
        swipe(app, from: 0.01, to: 0.85)
        assertOuterLeaf(app, "the edge swipe on an open leaf")

        Thread.sleep(forTimeInterval: 0.6)
        swipe(app, from: 0.4, to: 0.62)
        XCTAssertTrue(app.buttons["Indent"].waitForExistence(timeout: 3), "the rows lost their own swipe")
    }

    private func swipeHome(_ app: XCUIApplication) {
        swipe(app, from: 0.01, to: 0.85)
        XCTAssertTrue(app.buttons["Select"].waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1)
    }

    /// The card's leaf is on screen, in the Library.
    private func openCard(_ title: String, in app: XCUIApplication) {
        app.tabBars.buttons["Desk"].firstMatch.tap()
        let card = app.buttons.matching(NSPredicate(format: "identifier == 'tab-card' AND label == %@", title)).firstMatch
        XCTAssertTrue(card.waitForExistence(timeout: 6))
        Thread.sleep(forTimeInterval: 1)
        card.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        Thread.sleep(forTimeInterval: 2.5)
        keep("card-\(title)")
        XCTAssertTrue(app.tabBars.buttons["Library"].firstMatch.isSelected)
        XCTAssertTrue(self.title(title, app).isHittable, "the Library does not show \(title)")
    }

    func testALeafLeftByASwipeOpensAgain() {
        let app = launch("--ui-test-nested-leaves")
        open("Outer Leaf", in: app)
        swipeHome(app)
        open("Outer Leaf", in: app)
        Thread.sleep(forTimeInterval: 1.5)
        XCTAssertTrue(title("Outer Leaf", app).isHittable, "it closed by itself")
    }

    func testACardOpensALeafLeftByASwipe() {
        let app = launch("--ui-test-nested-leaves")
        open("Outer Leaf", in: app)
        swipeHome(app)
        openCard("Outer Leaf", in: app)
    }

    /// The card follows the page turns: it opens on the page left there.
    func testACardOpensThePageItWasTurnedTo() {
        let app = launch("--ui-test-book")
        open("Page One", in: app)
        swipe(app, from: 0.99, to: 0.15)
        XCTAssertTrue(title("Page Two", app).waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1)
        openCard("Page Two", in: app)
    }

    /// The Library shows a sub-page over the leaf the card asks for.
    func testACardOpensItsLeafFromUnderASubPage() {
        let app = launch("--ui-test-nested-leaves")
        open("Outer Leaf", in: app)
        app.staticTexts.byLabel(innerTitle).tap()
        XCTAssertTrue(title(innerTitle, app).waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1)
        openCard("Outer Leaf", in: app)
        openCard(innerTitle, in: app)
        openCard("Outer Leaf", in: app)
        app.navigationBars.buttons["BackButton"].firstMatch.tap()
        XCTAssertTrue(app.buttons["create-menu"].waitForExistence(timeout: 5), "a page was left under the leaf")
    }

    func testACardOpensALeafOfAShelfLeftBySwipes() {
        let app = launch("--ui-test-data", "--ui-test-shelf")
        let shelf = app.staticTexts.byLabel("Seeded Shelf").firstMatch
        XCTAssertTrue(shelf.waitForExistence(timeout: 20))
        shelf.tap()
        let leaf = app.staticTexts.byLabel("Shelved One").firstMatch
        XCTAssertTrue(leaf.waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1)
        leaf.tap()
        XCTAssertTrue(title("Shelved One", app).waitForExistence(timeout: 8))
        Thread.sleep(forTimeInterval: 1)
        swipe(app, from: 0.01, to: 0.85)
        XCTAssertTrue(app.buttons["New sub-shelf"].firstMatch.waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1)
        swipe(app, from: 0.01, to: 0.85)
        XCTAssertTrue(app.buttons["New sub-shelf"].firstMatch.waitForNonExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1)
        openCard("Shelved One", in: app)
    }

    /// Nothing else answers a left swipe on a locked page.
    func testALockedPageTurnsFromItsMiddle() {
        let app = launch("--ui-test-book")
        open("Page One", in: app)
        app.buttons["Lock"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Unlock"].firstMatch.waitForExistence(timeout: 4))
        swipe(app, from: 0.6, to: 0.05)
        XCTAssertTrue(title("Page Two", app).waitForExistence(timeout: 5))
        swipe(app, from: 0.6, to: 0.05)
        XCTAssertFalse(title("Page Three", app).waitForExistence(timeout: 2), "an open page turned under its rows")
    }

    func testALongTitleStaysClearOfTheButtonsAndLeadsToTheTop() {
        for size in ["UICTContentSizeCategoryL", "UICTContentSizeCategoryXXL", "UICTContentSizeCategoryAccessibilityL"] {
            for name in [looseTitle, innerTitle] {
                let app = launch("--ui-test-nested-leaves", "-UIPreferredContentSizeCategoryName", size)
                if name == innerTitle { open("Outer Leaf", in: app) }
                open(name, in: app)
                let top = title(name, app).frame.minY
                app.swipeUp()
                app.swipeDown(velocity: 200)
                let bubble = app.buttons["leaf-bar-title"].firstMatch
                Thread.sleep(forTimeInterval: 1)
                keep("title-\(name.prefix(5))-\(size)")
                XCTAssertTrue(bubble.waitForExistence(timeout: 5))
                XCTAssertLessThanOrEqual(bubble.frame.maxX, app.buttons["Lock"].firstMatch.frame.minX, size)
                XCTAssertGreaterThanOrEqual(
                    bubble.frame.minX, app.navigationBars.buttons.element(boundBy: 0).frame.maxX, size)
                XCTAssertGreaterThan(bubble.frame.width, 44, "nothing left of the title")
                bubble.tap()
                let back = XCTNSPredicateExpectation(
                    predicate: NSPredicate { [self] _, _ in abs(title(name, app).frame.minY - top) < 2 }, object: nil)
                XCTAssertEqual(XCTWaiter.wait(for: [back], timeout: 5), .completed, "\(size): not back at the top")
                app.terminate()
            }
        }
    }
}
