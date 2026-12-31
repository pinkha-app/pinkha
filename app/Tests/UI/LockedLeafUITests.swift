import XCTest

// The two « Locked leaves » settings (#532): a leaf locks itself once left,
// and a locked leaf shows in full text. Both are off unless asked for.

final class LockedLeafUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    /// One seed at a time: with both, the rows run down under the
    /// tab bar, and a tap on the last one changes tab.
    private func launch(seed: String = "--ui-test-data",
                        lockOnLeaving: Bool = false, fullText: Bool = false) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = [
            "--ui-test-clean", seed,
            "-pinkha.settings.bookPageTurn", "slide",
            "-pinkha.settings.readerLongPressFingerCount", "2",
            "-pinkha.settings.locksLeafOnLeaving", lockOnLeaving ? "YES" : "NO",
            "-pinkha.settings.readsLockedLeavesInFullText", fullText ? "YES" : "NO",
            // A leaf that keeps its card in Recents is not left yet.
            "-pinkha.settings.showsRecentsTab", "NO",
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
    private func exitFullText(_ app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Exit reader mode")).firstMatch
    }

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

        // The lock had brought full text on: it opens with it (#568).
        XCTAssertEqual(exitFullText(app).label, "Exit reader mode and unlock the leaf")
        exitFullText(app).tap()
        XCTAssertTrue(lock(app).waitForExistence(timeout: 4), "leaving full text did not unlock")
        XCTAssertFalse(exitFullText(app).waitForExistence(timeout: 1.5), "full text came back by itself")
        XCTAssertTrue(app.buttons["leaf-arrow.uturn.backward"].waitForExistence(timeout: 4), "unlocking did not bring the editor back")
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
        XCTAssertTrue(lock(app).waitForExistence(timeout: 4), "leaving full text did not unlock")
        goBack(app)
        XCTAssertTrue(app.staticTexts["Seeded Leaf 2"].firstMatch.waitForExistence(timeout: 5))
        XCTAssertFalse(exitFullText(app).exists)
        XCTAssertTrue(app.tabBars.firstMatch.exists)
        open("Seeded Leaf 1", in: app)
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 5), "the leaf did not lock again on the way out")
    }

    // MARK: - The transition (#568)

    private func launchLongLeaves(fullText: Bool = true, arguments: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = [
            "--ui-test-clean", "--ui-test-long-leaves",
            "-pinkha.settings.locksLeafOnLeaving", "NO",
            "-pinkha.settings.readsLockedLeavesInFullText", fullText ? "YES" : "NO",
        ] + arguments
        app.launch()
        return app
    }

    /// Two fingers held on the text: reader mode by hand, on or off.
    private func pressWithTwoFingers(_ app: XCUIApplication) throws {
        let window = app.windows.firstMatch.frame
        try MultiTouch.press([CGPoint(x: window.midX - 60, y: window.midY),
                              CGPoint(x: window.midX + 60, y: window.midY + 60)], for: 0.8)
    }

    /// A touch sent at once: XCUITest's own taps wait for the animation to
    /// end, and these tests are about what happens during it.
    private func touchNow(_ point: CGPoint) throws { try MultiTouch.press([point], for: 0.05) }

    private func drag(_ app: XCUIApplication, from: Double, to: Double) {
        let window = app.windows.firstMatch
        window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: from)).press(
            forDuration: 0.05,
            thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: to)),
            withVelocity: .slow, thenHoldForDuration: 0.3)
    }

    /// Where each paragraph on screen stands.
    private func paragraphPositions(_ app: XCUIApplication) -> [String: CGFloat] {
        let texts = app.textViews.matching(NSPredicate(format: "value BEGINSWITH %@", "Paragraph"))
        var positions: [String: CGFloat] = [:]
        for text in texts.allElementsBoundByIndex where text.isHittable {
            positions[text.value as? String ?? ""] = text.frame.minY
        }
        return positions
    }

    private func assertTheTextStaysPut(in app: XCUIApplication, _ place: String) throws {
        let before = paragraphPositions(app)
        XCTAssertGreaterThan(before.count, 3, place)
        for direction in ["in", "out"] {
            try pressWithTwoFingers(app)
            XCTAssertTrue(direction == "in" ? exitFullText(app).waitForExistence(timeout: 4)
                                            : exitFullText(app).waitForNonExistence(timeout: 4), place)
            assertSamePositions(before, paragraphPositions(app), "\(place), \(direction)")
        }
    }

    func testTheTextStaysPutAtTheTopScrolledAndAtTheEnd() throws {
        for leaf in ["Long Leaf", "Long Covered Leaf"] {
            let app = launchLongLeaves(fullText: false)
            open(leaf, in: app)
            XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
            // Locked: on an open leaf, a press also puts the cursor down.
            lock(app).tap()
            XCTAssertTrue(unlock(app).waitForExistence(timeout: 3))
            try assertTheTextStaysPut(in: app, "\(leaf), top")
            drag(app, from: 0.7, to: 0.3)
            try assertTheTextStaysPut(in: app, "\(leaf), scrolled")
            for _ in 0..<5 { app.swipeUp(velocity: .fast) }
            try assertTheTextStaysPut(in: app, "\(leaf), end")
            keep("\(leaf)-end")
        }
    }

    /// The cover and icon buttons leave with the lock, and their room with
    /// them: the text rises, all of it alike, and comes back down after.
    func testTheTextTakesTheRoomOfTheHeaderButtonsWhileLocked() {
        for leaf in ["Long Leaf", "Long Covered Leaf"] {
            let app = launchLongLeaves(fullText: false)
            open(leaf, in: app)
            XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
            let before = paragraphPositions(app)
            keep("\(leaf)-open")
            lock(app).tap()
            XCTAssertTrue(unlock(app).waitForExistence(timeout: 4))
            let rises = Set(before.compactMap { text, y in paragraphPositions(app)[text].map { (y - $0).rounded() } })
            keep("\(leaf)-locked")
            XCTAssertEqual(rises.count, 1, "\(leaf): the paragraphs moved apart \(rises)")
            XCTAssertGreaterThan(rises.first ?? 0, 15, "\(leaf): the room stayed")
            unlock(app).tap()
            XCTAssertTrue(lock(app).waitForExistence(timeout: 4))
            assertSamePositions(before, paragraphPositions(app), "\(leaf), unlocked")
        }
    }

    /// Further down, nobody sees the header: the words being read stay.
    func testTheTextStaysPutWhileTheLockClosesAndOpensFurtherDown() {
        for leaf in ["Long Leaf", "Long Covered Leaf"] {
            let app = launchLongLeaves()
            open(leaf, in: app)
            XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
            for _ in 0..<2 { app.swipeUp() }
            drag(app, from: 0.4, to: 0.5)
            XCTAssertTrue(lock(app).waitForExistence(timeout: 4))
            let before = paragraphPositions(app)
            lock(app).tap()
            XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
            assertSamePositions(before, paragraphPositions(app), "\(leaf), locked")
            exitFullText(app).tap()
            XCTAssertTrue(lock(app).waitForExistence(timeout: 4))
            assertSamePositions(before, paragraphPositions(app), "\(leaf), unlocked")
        }
    }

    private func assertSamePositions(_ before: [String: CGFloat], _ after: [String: CGFloat], _ moment: String) {
        for (text, y) in before {
            guard let moved = after[text] else { continue }
            XCTAssertEqual(moved, y, accuracy: 0.1, "\(moment): \(text.prefix(13)) moved")
        }
        XCTAssertGreaterThan(Set(before.keys).intersection(after.keys).count, 3, moment)
    }

    func testReaderModeAskedForByHandLeavesTheLockAlone() throws {
        let app = launchLongLeaves(fullText: false)
        open("Long Leaf", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        lock(app).tap()
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 3))
        try pressWithTwoFingers(app)
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        XCTAssertEqual(exitFullText(app).label, "Exit reader mode")
        XCTAssertFalse(unlock(app).exists, "a hidden bar is still read out")
        exitFullText(app).tap()
        XCTAssertTrue(unlock(app).waitForExistence(timeout: 4), "leaving reader mode touched the lock")
    }

    func testTheTwoFingerPressAlsoUnlocksWhatTheLockBroughtOn() throws {
        let app = launchLongLeaves()
        open("Long Leaf", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        lock(app).tap()
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        try pressWithTwoFingers(app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 4), "the press did not unlock")
        XCTAssertFalse(exitFullText(app).waitForExistence(timeout: 1.5), "full text came back by itself")
    }

    /// The gestures that once froze the app, in the middle of a transition.
    func testTogglesAndATabSwitchDuringTheTransition() throws {
        let app = launchLongLeaves()
        open("Long Leaf", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        let lockPoint = center(lock(app)), books = center(app.tabBars.buttons["Books"].firstMatch)
        lock(app).tap()
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        let exitPoint = center(exitFullText(app))

        for _ in 0..<6 {
            try touchNow(exitPoint)
            try touchNow(lockPoint)
            Thread.sleep(forTimeInterval: 0.75)
        }
        if !exitFullText(app).waitForExistence(timeout: 2) {
            lock(app).tap()
            XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        }

        // The bars are on their way back; the tab is tapped at once.
        try touchNow(exitPoint)
        Thread.sleep(forTimeInterval: 0.1)
        try touchNow(books)
        XCTAssertTrue(app.navigationBars["Books"].waitForExistence(timeout: 5), "the tab did not open")
        XCTAssertTrue(app.tabBars.buttons["Library"].firstMatch.isHittable)
        app.tabBars.buttons["Library"].firstMatch.tap()

        // And before the bars have left: full text must not follow the reader.
        XCTAssertTrue(lock(app).waitForExistence(timeout: 5))
        try touchNow(lockPoint)
        try touchNow(books)
        // A slow machine lands the second touch after the delay: the bars no
        // longer take it, and the leaf stays in full text.
        if app.navigationBars["Books"].waitForExistence(timeout: 3) {
            XCTAssertFalse(exitFullText(app).waitForExistence(timeout: 1.5))
            XCTAssertTrue(app.tabBars.buttons["Library"].firstMatch.isHittable)
        } else {
            XCTAssertTrue(exitFullText(app).exists)
        }
        keep("books-after-switch")
    }

    /// Scrolling hides the navigation bar on its own; the reader who then
    /// leaves full text asked for the controls, and gets them.
    func testTheControlsComeBackAfterScrollingInFullText() throws {
        let app = launchLongLeaves()
        open("Long Leaf", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        let library = center(app.tabBars.buttons["Library"].firstMatch)
        let books = center(app.tabBars.buttons["Books"].firstMatch)
        lock(app).tap()
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        drag(app, from: 0.7, to: 0.3)
        keep("full-text-scrolled")
        exitFullText(app).tap()
        XCTAssertTrue(lock(app).waitForExistence(timeout: 4))
        XCTAssertTrue(lock(app).isHittable, "the controls did not come back")
        keep("controls-back")

        // A tab switched from there, the bars still on their way back.
        lock(app).tap()
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        try touchNow(center(exitFullText(app)))
        try touchNow(library)
        Thread.sleep(forTimeInterval: 0.3)
        try touchNow(books)
        XCTAssertTrue(app.navigationBars["Books"].waitForExistence(timeout: 5), "the app stopped answering")
    }

    /// A page turned in full text: the next locked page keeps it, an open one
    /// brings the bars back, and neither turn unlocks anything.
    func testTurningPagesInFullText() {
        let app = launch(seed: "--ui-test-book", fullText: true)
        open("Page One", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        turn(app, from: 0.99, to: 0.2)
        XCTAssertTrue(title("Page Two", app).waitForExistence(timeout: 5))
        lock(app).tap()
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        turn(app, from: 0.01, to: 0.8)
        XCTAssertTrue(title("Page One", app).waitForExistence(timeout: 5))
        XCTAssertTrue(lock(app).waitForExistence(timeout: 4), "an open page kept full text")

        lock(app).tap()
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        turn(app, from: 0.99, to: 0.2)
        XCTAssertTrue(title("Page Two", app).waitForExistence(timeout: 5))
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4), "turning the page unlocked it")
        exitFullText(app).tap()
        XCTAssertTrue(lock(app).waitForExistence(timeout: 4))
        turn(app, from: 0.01, to: 0.8)
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4), "the page left behind was unlocked")
    }

    private func center(_ element: XCUIElement) -> CGPoint {
        CGPoint(x: element.frame.midX, y: element.frame.midY)
    }

    /// The bars come back with the Library, under the finger.
    func testSwipingBackOutOfFullText() {
        let app = launchLongLeaves()
        open("Long Leaf", in: app)
        lock(app).tap()
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        swipeBack(app, to: 0.3, holding: 0.5)
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4), "an abandoned swipe left full text")
        XCTAssertFalse(app.tabBars.buttons["Books"].exists, "an abandoned swipe brought the bars back")
        swipeBack(app, to: 0.9, holding: 0.1)
        XCTAssertTrue(app.buttons["Select"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.tabBars.buttons["Books"].firstMatch.isHittable)
        XCTAssertFalse(exitFullText(app).exists)
        open("Long Leaf", in: app)
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 5), "swiping back unlocked the leaf")
    }

    private func swipeBack(_ app: XCUIApplication, to end: Double, holding: TimeInterval) {
        let window = app.windows.firstMatch
        window.coordinate(withNormalizedOffset: CGVector(dx: 0.005, dy: 0.5)).press(
            forDuration: 0.05,
            thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: end, dy: 0.5)),
            withVelocity: .slow, thenHoldForDuration: holding)
    }

    /// The group of buttons turns into the exit button, and back: same place,
    /// same size, whatever the device, the orientation or the status bar.
    func testTheExitButtonStandsWhereLeafOptionsStood() {
        defer { XCUIDevice.shared.orientation = .portrait }
        // iPadOS moves the whole bar up when the status bar hides: the button
        // stays in its group, not at the same height (known limit, #568).
        let isPad = UIDevice.current.userInterfaceIdiom == .pad
        for hidesStatusBar in isPad ? ["NO"] : ["NO", "YES"] {
            let app = launchLongLeaves(arguments: ["-pinkha.settings.readerHidesStatusBar", hidesStatusBar])
            open("Long Leaf", in: app)
            for orientation in [UIDeviceOrientation.portrait, .landscapeLeft] {
                XCUIDevice.shared.orientation = orientation
                XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
                let options = app.buttons["Leaf options"].firstMatch.frame
                lock(app).tap()
                XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
                let exit = exitFullText(app).frame
                let place = "status bar hidden: \(hidesStatusBar), \(orientation.isLandscape ? "landscape" : "portrait")"
                // A lone item is a circle flush with the group's end, where
                // « … » had a wider cell: 4 pt between their centres.
                XCTAssertEqual(exit.midX, options.midX, accuracy: 4.5, place)
                XCTAssertEqual(exit.midY, options.midY, accuracy: 1, place)
                XCTAssertEqual(exit.width, options.width, accuracy: 1, place)
                XCTAssertGreaterThanOrEqual(min(exit.width, exit.height), 44, place)
                keep("exit-\(hidesStatusBar)-\(orientation.rawValue)")
                exitFullText(app).tap()
                XCTAssertTrue(lock(app).waitForExistence(timeout: 4))
            }
            app.terminate()
        }
    }

    /// The glass that is drawn, which the accessibility frame says nothing of.
    func testTheExitButtonIsACircle() throws {
        let previous = XCUIDevice.shared.appearance
        XCUIDevice.shared.appearance = .dark
        defer { XCUIDevice.shared.appearance = previous }
        let app = launchLongLeaves()
        open("Long Leaf", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        lock(app).tap()
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        Thread.sleep(forTimeInterval: 1)
        let button = exitFullText(app).frame
        let area = button.insetBy(dx: -6, dy: -6)
        let shot = XCUIScreen.main.screenshot().image
        let (pixels, width, _) = try greys(of: shot, in: area)
        let page = Int(pixels[0])
        let drawn = pixels.indices.filter { abs(Int(pixels[$0]) - page) > 8 }
        let columns = drawn.map { $0 % width }, rows = drawn.map { $0 / width }
        let scale = CGFloat(width) / area.width
        let glass = CGSize(
            width: CGFloat(try XCTUnwrap(columns.max()) - XCTUnwrap(columns.min()) + 1) / scale,
            height: CGFloat(try XCTUnwrap(rows.max()) - XCTUnwrap(rows.min()) + 1) / scale)
        XCTAssertEqual(glass.width, 44, accuracy: 1.5, "\(glass)")
        XCTAssertEqual(glass.height, 44, accuracy: 1.5, "\(glass)")
    }

    /// The glasses keep clear of the circle's edge, and the title its size,
    /// with a large system text.
    func testTheGlassesFitTheirCircleWithLargeText() throws {
        let previous = XCUIDevice.shared.appearance
        XCUIDevice.shared.appearance = .dark
        defer { XCUIDevice.shared.appearance = previous }
        let app = launchLongLeaves(arguments: [
            "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryXXL"])
        open("Long Leaf", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        lock(app).tap()
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        Thread.sleep(forTimeInterval: 1)
        keep("exit-large-text")
        let area = exitFullText(app).frame
        let (pixels, width, _) = try greys(of: XCUIScreen.main.screenshot().image, in: area)
        let columns = pixels.indices.filter { pixels[$0] > 200 }.map { $0 % width }
        let glyph = CGFloat(try XCTUnwrap(columns.max()) - XCTUnwrap(columns.min()) + 1)
            / (CGFloat(width) / area.width)
        XCTAssertEqual(glyph, 28, accuracy: 2)
    }

    /// In full text no bar stands at the bottom: the text dissolves over the
    /// last 60 pt only, and the end of the leaf scrolls clear of it.
    func testTheBottomBlurIsShortInFullText() throws {
        let app = launchLongLeaves()
        open("Long Leaf", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        lock(app).tap()
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        let edge = app.frame.maxY
        for moment in ["at rest", "scrolled"] {
            if moment == "scrolled" { drag(app, from: 0.7, to: 0.55) }
            Thread.sleep(forTimeInterval: 0.8)
            let shot = XCUIScreen.main.screenshot().image
            keep("bottom-\(moment)")
            let middle = Double(try sharpness(of: shot, from: 380, to: 460))
            let above = Double(try sharpness(of: shot, from: edge - 150, to: edge - 66))
            let last = Double(try sharpness(of: shot, from: edge - 30, to: edge))
            XCTAssertGreaterThan(above, middle * 0.8, "\(moment): the blur is as tall as the hidden bars")
            XCTAssertLessThan(last, middle * 0.6, "\(moment): the text is sharp at the edge")
        }
        for _ in 0..<12 { app.swipeUp(velocity: .fast) }
        Thread.sleep(forTimeInterval: 0.8)
        keep("bottom-end")
        let paragraphs = app.textViews.matching(NSPredicate(format: "value BEGINSWITH %@", "Paragraph"))
        let end = paragraphs.allElementsBoundByIndex.map(\.frame.maxY).max()
        XCTAssertLessThan(try XCTUnwrap(end), edge - 60, "the last line stays in the blur")
    }

    /// The text dissolves at the top whichever way it was last scrolled, on an
    /// open leaf whose bar has retracted as in full text (#568).
    func testTheTopStaysBlurredWhicheverWayTheLeafScrolls() throws {
        let app = launchLongLeaves()
        open("Long Leaf", in: app)
        XCTAssertTrue(lock(app).waitForExistence(timeout: 8))
        let bar = app.buttons["Leaf options"].firstMatch.frame
        func assertBlurred(_ moment: String) throws {
            Thread.sleep(forTimeInterval: 0.8)
            let shot = XCUIScreen.main.screenshot().image
            keep("blur-\(moment)")
            let top = try sharpness(of: shot, from: bar.minY, to: bar.midY)
            let middle = try sharpness(of: shot, from: 380, to: 460)
            XCTAssertLessThan(Double(top), Double(middle) * 0.6, "\(moment): the text under the bar is sharp")
        }
        drag(app, from: 0.7, to: 0.3)
        try assertBlurred("retracted")
        drag(app, from: 0.4, to: 0.6)
        lock(app).tap()
        XCTAssertTrue(exitFullText(app).waitForExistence(timeout: 4))
        try assertBlurred("full text at rest")
        drag(app, from: 0.7, to: 0.3)
        try assertBlurred("full text scrolled down")
        drag(app, from: 0.4, to: 0.6)
        try assertBlurred("full text scrolled up")
    }

    /// The strongest step in brightness between neighbouring pixels, between
    /// the back button and the others. Sharp text has steep edges.
    private func sharpness(of image: UIImage, from top: CGFloat, to bottom: CGFloat) throws -> Int {
        let area = CGRect(x: 90, y: top, width: 130, height: bottom - top)
        let (pixels, width, height) = try greys(of: image, in: area)
        var steepest = 0
        for y in 0..<height {
            for x in 1..<width {
                let index = y * width + x
                steepest = max(steepest, abs(Int(pixels[index]) - Int(pixels[index - 1])))
            }
        }
        return steepest
    }

    private func greys(of image: UIImage, in area: CGRect) throws -> (pixels: [UInt8], width: Int, height: Int) {
        let source = try XCTUnwrap(image.cgImage), scale = CGFloat(source.width) / image.size.width
        let pixelArea = area.applying(CGAffineTransform(scaleX: scale, y: scale)).integral
        let part = try XCTUnwrap(source.cropping(to: pixelArea))
        let width = part.width, height = part.height
        var pixels = [UInt8](repeating: 0, count: width * height)
        let context = try XCTUnwrap(CGContext(
            data: &pixels, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width,
            space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue))
        context.draw(part, in: CGRect(x: 0, y: 0, width: width, height: height))
        return (pixels, width, height)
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
