import XCTest

/// The Library's Manual sort: its icon empties, and a row held then dragged
/// stays where it was left.
final class LibraryArrangementUITests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testARowIsDraggedInManual() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data"]
        app.launch()
        let first = app.staticTexts.byLabel("Seeded Leaf 1"), second = app.staticTexts.byLabel("Seeded Leaf 2")
        XCTAssertTrue(first.waitForExistence(timeout: 30))
        keep("library-sorted")
        app.buttons["Sort and group"].tap()
        XCTAssertTrue(app.buttons["Manual"].waitForExistence(timeout: 5))
        keep("library-sort-menu")
        app.buttons["Manual"].tap()
        sleep(1)
        keep("library-by-hand")

        swapByHand(first, second)
        keep("library-dragged")
    }

    /// Drags the lower row above the other one, and checks that it stays.
    private func swapByHand(_ one: XCUIElement, _ other: XCUIElement, line: UInt = #line) {
        let (top, bottom) = one.frame.minY < other.frame.minY ? (one, other) : (other, one)
        bottom.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(
            forDuration: 1.2,
            thenDragTo: top.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: -0.6)),
            withVelocity: .slow, thenHoldForDuration: 0.5)
        sleep(2)
        XCTAssertLessThan(bottom.frame.minY, top.frame.minY, "the row went back", line: line)
    }

    /// #783: sorted and grouped, a row moved by hand makes the sort Manual.
    func testMovingARowMakesTheSortManual() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data"]
        app.launch()
        let first = app.staticTexts.byLabel("Seeded Leaf 1"), second = app.staticTexts.byLabel("Seeded Leaf 2")
        XCTAssertTrue(first.waitForExistence(timeout: 30))
        for choice in ["Name", "Updated"] {
            app.buttons["Sort and group"].tap()
            XCTAssertTrue(app.buttons[choice].firstMatch.waitForExistence(timeout: 5))
            // « Updated » is also a sort: the grouping is the last one.
            app.buttons.matching(identifier: choice).allElementsBoundByIndex
                .max { $0.frame.minY < $1.frame.minY }?.tap()
            sleep(1)
        }
        keep("moved-before")
        swapByHand(first, second)
        keep("moved-after")
        app.buttons["Sort and group"].tap()
        XCTAssertTrue(app.buttons["Manual"].waitForExistence(timeout: 5))
        keep("moved-menu")
        XCTAssertFalse(app.buttons["Ascending"].exists, "the sort is not Manual")
    }

    func testMovingAPinnedLeafMakesItsSortManual() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-pinned"]
        app.launch()
        let wave = app.staticTexts.byLabel("Pinned wave").firstMatch
        let scroll = app.staticTexts.byLabel("Pinned scroll").firstMatch
        XCTAssertTrue(wave.waitForExistence(timeout: 30))
        let header = app.buttons["Pinned"].firstMatch
        let menu = app.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: app.frame.width - 40, dy: header.frame.midY))
        menu.tap()
        XCTAssertTrue(app.buttons["Name"].firstMatch.waitForExistence(timeout: 5))
        app.buttons["Name"].firstMatch.tap()
        sleep(1)
        keep("pinned-before")
        swapByHand(wave, scroll)
        keep("pinned-after")
        menu.tap()
        XCTAssertTrue(app.buttons["Name"].firstMatch.waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Ascending"].exists, "the sort is not Manual")
    }

    func testALeafIsMovedInAShelf() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-shelf"]
        app.launch()
        let shelf = app.staticTexts.byLabel("Seeded Shelf")
        XCTAssertTrue(shelf.waitForExistence(timeout: 30))
        shelf.tap()
        let one = app.staticTexts.byLabel("Shelved One"), three = app.staticTexts.byLabel("Shelved Three")
        XCTAssertTrue(one.waitForExistence(timeout: 5))
        sleep(1)
        keep("shelf-before")
        swapByHand(one, three)
        keep("shelf-after")
    }

    /// The first move in a shelf that was sorted and never arranged (#787).
    func testTheFirstMoveInASortedShelfMovesTheLeaf() {
        for choice in ["Created", "Name"] {
            let app = XCUIApplication()
            app.launchArguments = ["--ui-test-data", "--ui-test-shelf"]
            app.launch()
            let shelf = app.staticTexts.byLabel("Seeded Shelf")
            XCTAssertTrue(shelf.waitForExistence(timeout: 30))
            shelf.tap()
            let leaves = ["Shelved One", "Shelved Two", "Shelved Three"].map { app.staticTexts.byLabel($0) }
            XCTAssertTrue(leaves[0].waitForExistence(timeout: 5))
            app.buttons["Sort and group"].firstMatch.tap()
            XCTAssertTrue(app.buttons[choice].firstMatch.waitForExistence(timeout: 5))
            app.buttons[choice].firstMatch.tap()
            sleep(1)
            let order = leaves.sorted { $0.frame.minY < $1.frame.minY }
            keep("first-\(choice)-before")
            order[0].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(
                forDuration: 0.6,
                thenDragTo: order[1].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 1.6)),
                withVelocity: .slow, thenHoldForDuration: 0.5)
            sleep(2)
            keep("first-\(choice)-after")
            XCTAssertGreaterThan(order[0].frame.minY, order[1].frame.minY, "\(choice): the leaf went back")
            app.terminate()
        }
    }

    func testALeafDroppedOnAShelfIsFiledThere() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-shelf"]
        app.launch()
        let shelf = app.staticTexts.byLabel("Seeded Shelf"), leaf = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(shelf.waitForExistence(timeout: 30))
        sleep(1)
        leaf.press(forDuration: 0.6, thenDragTo: shelf, withVelocity: .slow, thenHoldForDuration: 0.4)
        XCTAssertTrue(leaf.waitForNonExistence(timeout: 5), "the leaf is still at the root")
        keep("dropped")
        // Filing a leaf is not arranging the list.
        XCTAssertTrue(app.staticTexts.byLabel("Seeded Leaf 2").exists)
        shelf.tap()
        XCTAssertTrue(app.staticTexts.byLabel("Shelved One").waitForExistence(timeout: 5))
        XCTAssertTrue(leaf.exists, "the leaf is not in the shelf")
        keep("in-shelf")
        let inner = app.staticTexts.byLabel("Inner Shelf")
        leaf.press(forDuration: 0.6, thenDragTo: inner, withVelocity: .slow, thenHoldForDuration: 0.4)
        XCTAssertTrue(leaf.waitForNonExistence(timeout: 5), "the leaf is still in the outer shelf")
        inner.tap()
        XCTAssertTrue(leaf.waitForExistence(timeout: 5), "the leaf is not in the inner shelf")
    }

    /// Filing a pinned leaf keeps it pinned.
    func testAPinnedLeafDroppedOnAShelfIsFiledThere() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-pinned", "--ui-test-shelf"]
        app.launch()
        let shelf = app.staticTexts.byLabel("Seeded Shelf")
        let wave = app.staticTexts.matching(NSPredicate(format: "label == %@", "Pinned wave"))
        XCTAssertTrue(shelf.waitForExistence(timeout: 30))
        sleep(1)
        let card = wave.allElementsBoundByIndex.min { $0.frame.minY < $1.frame.minY }!
        card.press(forDuration: 0.6, thenDragTo: shelf, withVelocity: .slow, thenHoldForDuration: 0.4)
        sleep(2)
        keep("pinned-dropped")
        XCTAssertEqual(wave.count, 1, "only the pinned card stays")
        shelf.tap()
        XCTAssertTrue(app.staticTexts.byLabel("Shelved One").waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts.byLabel("Pinned wave").exists, "the leaf is not in the shelf")
    }

    /// Held over a shelf, a leaf opens it, then drops anywhere inside.
    func testALeafHeldOverAShelfOpensIt() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-shelf"]
        app.launch()
        let shelf = app.staticTexts.byLabel("Seeded Shelf"), leaf = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(shelf.waitForExistence(timeout: 30))
        sleep(1)
        leaf.press(forDuration: 0.6, thenDragTo: shelf, withVelocity: .slow, thenHoldForDuration: 3.5)
        sleep(2)
        keep("sprung")
        XCTAssertTrue(app.staticTexts.byLabel("Shelved One").exists, "the shelf did not open")
        XCTAssertTrue(app.staticTexts.byLabel("Inner Shelf").exists, "a second shelf opened by itself")
        XCTAssertTrue(leaf.exists, "the leaf is not in the shelf")
    }

    // ── Out of a shelf (#789) ─────────────────────────────────────────────

    func testALeafDroppedOnTheExitLeavesItsShelf() {
        let app = openedShelf()
        let leaf = app.staticTexts.byLabel("Shelved One")
        middle(leaf).press(forDuration: 0.6, thenDragTo: exit(of: app), withVelocity: .slow, thenHoldForDuration: 0.3)
        sleep(2)
        keep("exit-dropped")
        XCTAssertTrue(app.staticTexts.byLabel("Inner Shelf").exists, "the page changed")
        XCTAssertFalse(leaf.exists, "the leaf is still in its shelf")
        XCTAssertFalse(app.staticTexts["Take out to the Library"].exists, "the exit stays after the drag")
        back(app).tap()
        expectInLibrary("Shelved One", app)
    }

    func testALeafHeldOverTheExitGoesBackWithTheFinger() {
        let app = openedShelf()
        middle(app.staticTexts.byLabel("Shelved One")).press(
            forDuration: 0.6, thenDragTo: exit(of: app), withVelocity: .slow, thenHoldForDuration: 3.5)
        sleep(2)
        keep("exit-held")
        expectInLibrary("Shelved One", app)
    }

    /// One finger holds the leaf, another goes back.
    func testGoingBackWithAnotherFingerTakesTheLeafOut() throws {
        let app = openedShelf()
        let leaf = app.staticTexts.byLabel("Shelved One")
        let start = center(leaf), rest = farFrom(start)
        try MultiTouch.perform([
            .drag(start, to: rest, holdFor: 0.55, liftsAt: 7),
            .tap(center(back(app)), at: 4),
        ])
        sleep(2)
        keep("back-other-finger")
        expectInLibrary("Shelved One", app)
    }

    func testTheLibraryTabTakesTheLeafOutToo() throws {
        let app = openedShelf()
        let leaf = app.staticTexts.byLabel("Shelved One"), tab = app.tabBars.buttons["Library"].firstMatch
        XCTAssertTrue(tab.exists)
        let start = center(leaf), rest = farFrom(start)
        try MultiTouch.perform([
            .drag(start, to: rest, holdFor: 0.55, liftsAt: 7),
            .tap(center(tab), at: 4),
        ])
        sleep(2)
        keep("tab-other-finger")
        expectInLibrary("Shelved One", app)
    }

    /// One finger holds the leaf, another scrolls the list.
    func testTheListScrollsUnderAHeldLeaf() throws {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-shelf", "--ui-test-pinned", "--ui-test-long-leaves"]
        app.launch()
        let shelf = app.staticTexts.byLabel("Seeded Shelf")
        XCTAssertTrue(shelf.waitForExistence(timeout: 30))
        sleep(1)
        let leaf = app.staticTexts.byLabel("Long Covered Leaf")
        let before = shelf.frame.minY
        keep("scroll-before")
        let start = center(leaf), side = app.frame.width * 0.8
        try MultiTouch.perform([
            .drag(start, to: farFrom(start), holdFor: 0.55, liftsAt: 7),
            .swipe(CGPoint(x: side, y: app.frame.height * 0.55), to: CGPoint(x: side, y: app.frame.height * 0.2),
                   at: 4),
        ])
        sleep(2)
        keep("scroll-after")
        XCTAssertTrue(!shelf.exists || shelf.frame.minY < before - 20, "the list did not scroll")
    }

    private func openedShelf() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-shelf"]
        app.launch()
        let shelf = app.staticTexts.byLabel("Seeded Shelf")
        XCTAssertTrue(shelf.waitForExistence(timeout: 30))
        shelf.tap()
        XCTAssertTrue(app.staticTexts.byLabel("Shelved One").waitForExistence(timeout: 5))
        sleep(1)
        return app
    }

    private func expectInLibrary(_ title: String, _ app: XCUIApplication, line: UInt = #line) {
        XCTAssertTrue(app.staticTexts.byLabel("Seeded Leaf 1").waitForExistence(timeout: 5),
                      "the Library is not shown", line: line)
        XCTAssertTrue(app.staticTexts.byLabel(title).exists, "the leaf is not in the Library", line: line)
    }

    private func exit(of app: XCUIApplication) -> XCUICoordinate {
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.85))
    }

    private func middle(_ element: XCUIElement) -> XCUICoordinate {
        element.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
    }

    private func back(_ app: XCUIApplication) -> XCUIElement { app.navigationBars.buttons.firstMatch }

    /// Far enough for a drag to begin even when the menu opened first.
    private func farFrom(_ start: CGPoint) -> CGPoint { CGPoint(x: start.x, y: start.y - 190) }

    private func center(_ element: XCUIElement) -> CGPoint {
        CGPoint(x: element.frame.midX, y: element.frame.midY)
    }

    func testAShelfIsMovedByHand() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-shelf"]
        app.launch()
        let seeded = app.staticTexts.byLabel("Seeded Shelf")
        XCTAssertTrue(seeded.waitForExistence(timeout: 30))
        app.buttons["New Shelf"].firstMatch.tap()
        let name = app.alerts.textFields.firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        name.typeText("Zoo")
        app.alerts.buttons["Create"].tap()
        let zoo = app.staticTexts.byLabel("Zoo")
        XCTAssertTrue(zoo.waitForExistence(timeout: 5))
        let menu = app.coordinate(withNormalizedOffset: .zero).withOffset(
            CGVector(dx: app.frame.width - 40, dy: app.staticTexts.byLabel("Shelves").firstMatch.frame.midY))
        menu.tap()
        XCTAssertTrue(app.buttons["Name"].firstMatch.waitForExistence(timeout: 5))
        app.buttons["Name"].firstMatch.tap()
        sleep(1)
        keep("shelves-before")
        swapByHand(seeded, zoo)
        keep("shelves-after")
        menu.tap()
        XCTAssertTrue(app.buttons["Name"].firstMatch.waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Ascending"].exists, "the sort is not Manual")
    }

    /// Held long enough for the menu to open, then moved by one or two rows:
    /// the finger must not land on Delete.
    func testAShortMoveAfterALongHoldDeletesNothing() {
        for (place, names) in [("--ui-test-shelf", ["Shelved One", "Shelved Two"]),
                               ("--ui-test-pinned", ["Pinned wave", "Pinned scroll"])] {
            for (hold, rise) in [(0.7, 60.0), (1.0, 40.0), (1.0, 60.0), (1.0, 95.0), (1.5, 75.0),
                                 (0.7, -60.0), (1.0, -60.0), (1.0, -95.0), (1.0, -140.0), (1.0, -180.0)] {
                let app = XCUIApplication()
                app.launchArguments = ["--ui-test-data", place]
                app.launch()
                if place == "--ui-test-shelf" {
                    let shelf = app.staticTexts.byLabel("Seeded Shelf")
                    XCTAssertTrue(shelf.waitForExistence(timeout: 30))
                    shelf.tap()
                }
                let rows = names.map { app.staticTexts.byLabel($0).firstMatch }
                XCTAssertTrue(rows[0].waitForExistence(timeout: 30))
                sleep(1)
                let sorted = rows.sorted { $0.frame.minY < $1.frame.minY }
                let held = (rise > 0 ? sorted.last! : sorted.first!).frame
                let from = app.coordinate(withNormalizedOffset: .zero)
                    .withOffset(CGVector(dx: held.midX, dy: held.midY))
                from.press(forDuration: hold, thenDragTo: from.withOffset(CGVector(dx: 0, dy: -rise)),
                           withVelocity: .slow, thenHoldForDuration: 0.5)
                sleep(1)
                keep("short-\(place)-\(hold)-\(rise)")
                // An open menu is fine: nothing was chosen.
                if app.buttons["Rename"].exists { app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.05)).tap() }
                sleep(1)
                for row in rows { XCTAssertTrue(row.exists, "gone: \(place) \(hold) s, \(rise) pt") }
                app.terminate()
            }
        }
    }

    /// Pinned and Shelves: the same rule in their headers.
    func testTheSectionIconsFillWhenSorted() {
        for key in ["name", "manual"] {
            let app = XCUIApplication()
            app.launchArguments = ["--ui-test-data", "--ui-test-pinned",
                                   "-pinned.sortKey", key, "-shelves.sortKey.root", key]
            app.launch()
            XCTAssertTrue(app.staticTexts.byLabel("Pinned wave").firstMatch.waitForExistence(timeout: 30))
            keep("sections-\(key)")
            app.terminate()
        }
    }
}
