import XCTest

// Scroll every main screen under its bars, and leave a leaf for another tab.
//
// The soft scroll edge (`pinkhaSoftScrollEdges()`) is a rendering property,
// so it should not change any layout. This file is the guard that it stays
// that way. The leaf editor has frozen once at 100 % CPU in exactly this
// place: scrolling a leaf moves the navigation bar, the bar moves the safe
// area, and switching tabs from a leaf ran that loop with no frame boundary
// to stop it (CLAUDE.md, « Minimisation de la barre de navigation »).
//
// A frozen app never goes idle, and XCUITest waits for idle before every
// query, so each `waitForExistence` below doubles as the freeze check. The
// screenshots are kept: they are how the edge itself gets compared, before
// and after, in dark and light (`simctl ui <udid> appearance dark`).

final class ScrollEdgeSmokeUITests: XCTestCase {

    /// The demo library for full lists, and two long leaves to scroll.
    /// The app-wide theme is pinned through the argument domain so a theme
    /// stored by another run cannot leak in.
    private func launch(theme: String = "original") -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = [
            "--store-screenshots", "--ui-test-long-leaves",
            "-pinkha.settings.theme", theme,
            "-pinkha.settings.defaultReaderSettings", "none",
        ]
        app.launch()
        return app
    }

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    func testEveryTabAndALeafScrollUnderTheBarsWithoutFreezing() {
        let app = launch()

        let library = tab("Library", in: app)
        XCTAssertTrue(library.waitForExistence(timeout: 10), "app never showed its tabs")
        scrollAndCapture("library", in: app)

        selectTab("Books", in: app)
        let book = app.staticTexts.byLabel("Reading list").firstMatch
        XCTAssertTrue(book.waitForExistence(timeout: 5), "Books tab did not respond")
        capture("books", in: app)
        book.tap()
        XCTAssertTrue(app.staticTexts.byLabel("Piranesi").firstMatch.waitForExistence(timeout: 5),
                      "book did not open")
        scrollAndCapture("book", in: app)

        selectTab("Inbox", in: app)
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 5), "Inbox did not respond")
        scrollAndCapture("inbox", in: app)

        selectTab("Library", in: app)
        openLeaf("Long Covered Leaf", in: app)
        // The cover runs under the bar (`.ignoresSafeArea(.top)`).
        capture("leaf-cover-top", in: app)
        scrollAndCapture("leaf-cover", in: app)

        // The exact gesture that froze the app: a tab tapped from a scrolled
        // leaf, while its bar is minimised.
        selectTab("Books", in: app)
        XCTAssertTrue(app.staticTexts.byLabel("Piranesi").firstMatch.waitForExistence(timeout: 5),
                      "switching tabs from a scrolled leaf did not complete — the app froze")
        selectTab("Library", in: app)
        XCTAssertTrue(paragraph("Paragraph", in: app).waitForExistence(timeout: 5),
                      "coming back to the leaf did not complete")
    }

    /// The leaf's paper is a separate layer behind a transparent list: the
    /// edge must fade the text into that paper, not into a system tint.
    func testThemedLeafScrollsUnderTheBar() {
        for theme in ["calme", "tranquille"] {
            let app = launch(theme: theme)
            XCTAssertTrue(tab("Library", in: app).waitForExistence(timeout: 10))
            openLeaf("Long Leaf", in: app)
            scrollAndCapture("leaf-\(theme)", in: app)
            selectTab("Inbox", in: app)
            XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 5),
                          "switching tabs from a \(theme) leaf did not complete — the app froze")
            app.terminate()
        }
    }

    /// A sheet does not inherit the root's style: Settings applies its own.
    func testSettingsSheetScrollsUnderItsBar() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-settings"]
        app.launch()
        XCTAssertTrue(app.navigationBars.element(matching: NSPredicate(format: "identifier == %@", "Settings"))
                        .waitForExistence(timeout: 10), "Settings never opened")
        scrollAndCapture("settings", in: app)
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 5), "Settings froze")
    }

    // ── Helpers ──────────────────────────────────────────────────────────────

    private func tab(_ label: String, in app: XCUIApplication) -> XCUIElement {
        app.tabBars.buttons.element(matching: NSPredicate(format: "label == %@", label))
    }

    /// Scrolling down minimises the tab bar (`tabBarMinimizeBehavior`) to
    /// the selected tab alone, marked « Collapsed »: tapping it expands
    /// the bar, and the other tabs come back.
    private func selectTab(_ label: String, in app: XCUIApplication) {
        let button = tab(label, in: app)
        if !button.waitForExistence(timeout: 2) {
            app.tabBars.buttons.element(matching: NSPredicate(format: "value CONTAINS %@", "Collapsed")).tap()
        }
        XCTAssertTrue(button.waitForExistence(timeout: 5), "tab \(label) unreachable")
        button.tap()
    }

    /// Block text lives in editable text views, which expose it as a value.
    private func paragraph(_ prefix: String, in app: XCUIApplication) -> XCUIElement {
        app.textViews.element(matching: NSPredicate(format: "value BEGINSWITH %@", prefix)).firstMatch
    }

    private func openLeaf(_ title: String, in app: XCUIApplication) {
        // `firstMatch`: an opened leaf also shows in the Recent strip.
        let row = app.staticTexts.byLabel(title).firstMatch
        if !row.waitForExistence(timeout: 5) { app.swipeUp() }
        XCTAssertTrue(row.waitForExistence(timeout: 5), "\(title) never appeared")
        row.tap()
        XCTAssertTrue(paragraph("Paragraph 1.", in: app).waitForExistence(timeout: 10),
                      "\(title) did not open")
    }

    /// A slow drag of about half a screen: content passes under the
    /// navigation bar and stops there, which a fling would not guarantee.
    private func scrollAndCapture(_ name: String, in app: XCUIApplication) {
        let window = app.windows.firstMatch
        let from = window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.75))
        let to = window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3))
        from.press(forDuration: 0.05, thenDragTo: to, withVelocity: .slow, thenHoldForDuration: 0.1)
        capture(name, in: app)
    }

    private func capture(_ name: String, in app: XCUIApplication) {
        // Let the deceleration and the bar's minimisation settle.
        Thread.sleep(forTimeInterval: 1.2)
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
