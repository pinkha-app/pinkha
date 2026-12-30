import XCTest

// Selection mode of the leaf editor: how one enters it, moving blocks, and
// acting on several at once. `--ui-test-every-block` seeds one block of every
// kind, with nested lists first.

final class BlockSelectionUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    // MARK: - Helpers

    private func openLeaf() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-every-block",
                               "-pinkha.settings.appearance", "dark",
                               // Left by another test, these move the rows
                               // and the edge the list scrolls from.
                               "-pinkha.settings.theme", "original",
                               "-pinkha.settings.defaultReaderSettings", "none"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 20), "seeded leaf never appeared")
        row.tap()
        XCTAssertTrue(block("Fruit", in: app).waitForExistence(timeout: 10), "blocks not seeded")
        sleep(1)
        return app
    }

    private func block(_ text: String, in app: XCUIApplication) -> XCUIElement {
        app.textViews.matching(NSPredicate(format: "value == %@", text)).firstMatch
    }

    private func marks(in app: XCUIApplication) -> XCUIElementQuery {
        app.descendants(matching: .any).matching(identifier: "select-block")
    }

    private func enterSelection(_ app: XCUIApplication) {
        app.buttons["select-blocks"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["selection-count"].waitForExistence(timeout: 5),
                      "selection mode did not open")
    }

    private func attach(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// The texts of the leaf from top to bottom, as laid out on screen.
    private func order(of texts: [String], in app: XCUIApplication) -> [String] {
        texts.filter { block($0, in: app).exists }
            .sorted { block($0, in: app).frame.minY < block($1, in: app).frame.minY }
    }

    private func drag(_ from: String, below to: String, in app: XCUIApplication) {
        let start = block(from, in: app).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let end = block(to, in: app).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95))
        start.press(forDuration: 0.8, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 1)
        sleep(1)
    }

    // MARK: - Entering the mode (#536)

    /// Two fingers held on the page toggle reader mode. They landed on two
    /// blocks, and each block's text view saw a one-finger long press.
    func testTwoFingersHeldOnTwoBlocksDoNotSelect() throws {
        let app = openLeaf()
        let first = block("Vegetables", in: app).frame
        let second = block("A heading", in: app).frame
        try MultiTouch.press([CGPoint(x: first.midX - 40, y: first.midY),
                              CGPoint(x: second.midX + 40, y: second.midY)], for: 1)
        sleep(1)
        attach("two-fingers-held")
        XCTAssertEqual(marks(in: app).count, 0, "the two-finger press entered selection mode")
    }

    func testOneFingerHeldOpensTheBlockMenu() {
        let app = openLeaf()
        block("Fruit", in: app).press(forDuration: 1)
        XCTAssertTrue(app.buttons["Change to"].waitForExistence(timeout: 5))
        XCTAssertEqual(marks(in: app).count, 0)
        // The menu lifts the row as a drag does: its children must not stay
        // folded once it is closed.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.12)).tap()
        sleep(1)
        XCTAssertGreaterThan(block("Apple", in: app).frame.height, 10, "the children stayed folded")
    }

    // MARK: - Moving (#537)

    func testAHeldBlockMovesWithItsChildrenAndOneUndoPutsThemBack() {
        let app = openLeaf()
        let lists = ["Fruit", "Apple", "Granny Smith", "Pear", "Vegetables",
                     "First step", "A detail", "Second step"]
        enterSelection(app)
        attach("selection-mode")
        drag("Fruit", below: "First step", in: app)
        attach("after-moving-a-parent")
        XCTAssertFalse(app.buttons["Change to"].exists, "the block menu opened instead of the drag")
        let moved = order(of: lists, in: app)
        XCTAssertNotEqual(moved.first, "Fruit", "nothing moved")
        let start = moved.firstIndex(of: "Fruit") ?? 0
        XCTAssertEqual(Array(moved[start..<min(start + 4, moved.count)]),
                       ["Fruit", "Apple", "Granny Smith", "Pear"], "the children did not follow")

        app.buttons["Undo"].firstMatch.tap()
        sleep(1)
        XCTAssertEqual(order(of: lists, in: app), lists)
    }

    func testDraggingASelectedBlockMovesTheWholeSelection() {
        let app = openLeaf()
        enterSelection(app)
        tap("Vegetables", in: app)
        tap("A detail", in: app)
        XCTAssertEqual(app.staticTexts["selection-count"].label, "2 selected")
        drag("Vegetables", below: "A heading", in: app)
        attach("after-moving-a-selection")
        let moved = order(of: ["Vegetables", "A detail", "Second step", "A heading"], in: app)
        XCTAssertEqual(Array(moved.suffix(2)), ["Vegetables", "A detail"])
    }

    /// Held just above the tab bar, the list scrolls under the finger.
    /// Over the bar the finger has left the list, and the drop is refused.
    func testTheListScrollsWhileABlockIsHeldAtTheEdge() {
        let app = openLeaf()
        enterSelection(app)
        let start = block("Vegetables", in: app).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let edge = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.88))
        start.press(forDuration: 0.8, thenDragTo: edge, withVelocity: .slow, thenHoldForDuration: 3)
        sleep(1)
        attach("after-autoscroll")
        XCTAssertFalse(block("Fruit", in: app).isHittable, "the list did not scroll")
    }

    // MARK: - Acting on several blocks (#538)

    private func tap(_ text: String, in app: XCUIApplication) {
        block(text, in: app).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
    }

    func testSeveralBlocksChangeTypeAndColourThenUndo() {
        let app = openLeaf()
        enterSelection(app)
        tap("Fruit", in: app)
        XCTAssertEqual(app.staticTexts["selection-count"].label, "4 selected",
                       "a block is selected with its children")
        attach("bar-with-a-selection")
        let bulletX = block("Pear", in: app).frame.minX

        app.buttons["Change to"].firstMatch.tap()
        attach("change-to-menu")
        app.buttons["Title 2"].firstMatch.tap()
        sleep(1)
        attach("changed-to-title")
        XCTAssertNotEqual(block("Pear", in: app).frame.minX, bulletX, "the type did not change")

        app.buttons["Color"].firstMatch.tap()
        app.buttons["Red"].firstMatch.tap()
        app.buttons["Background"].firstMatch.tap()
        app.buttons["Blue"].firstMatch.tap()
        sleep(1)
        attach("coloured")

        for _ in 0..<3 { app.buttons["Undo"].firstMatch.tap() }
        sleep(1)
        XCTAssertEqual(block("Pear", in: app).frame.minX, bulletX, accuracy: 1)
        XCTAssertFalse(app.buttons["Undo"].firstMatch.isEnabled, "one step per action")
    }

    func testCopiedBlocksArePastedUnderAnotherOne() {
        let app = openLeaf()
        enterSelection(app)
        tap("Fruit", in: app)
        app.buttons["Copy"].firstMatch.tap()
        let copied = app.staticTexts["selection-copied"]
        XCTAssertTrue(copied.waitForExistence(timeout: 3))
        XCTAssertEqual(copied.label, "4 blocks copied")
        attach("copied")
        app.buttons["Done"].firstMatch.tap()
        sleep(1)

        tap("Vegetables", in: app)
        sleep(1)
        app.buttons["Paste"].firstMatch.tap()
        sleep(2)
        attach("pasted")
        XCTAssertEqual(app.textViews.matching(NSPredicate(format: "value == 'Fruit'")).count, 2)
        XCTAssertEqual(app.textViews.matching(NSPredicate(format: "value == 'Granny Smith'")).count, 2)
    }

    func testTheMenuOfABlockCopiesIt() {
        let app = openLeaf()
        block("Vegetables", in: app).press(forDuration: 1)
        let copy = app.buttons["Copy"].firstMatch
        XCTAssertTrue(copy.waitForExistence(timeout: 5))
        attach("block-menu")
        copy.tap()
        tap("Fruit", in: app)
        sleep(1)
        app.buttons["Paste"].firstMatch.tap()
        sleep(2)
        XCTAssertEqual(app.textViews.matching(NSPredicate(format: "value == 'Vegetables'")).count, 2)
    }

    func testBlocksThatCannotChangeTypeAreCountedAndKept() {
        let app = openLeaf()
        enterSelection(app)
        app.swipeUp(velocity: .slow)
        app.swipeUp(velocity: .slow)
        sleep(1)
        attach("lower-blocks")
        let verse = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'A seeded verse'")).firstMatch
        XCTAssertTrue(verse.waitForExistence(timeout: 5))
        verse.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        tap("The last paragraph.", in: app)
        XCTAssertEqual(app.staticTexts["selection-count"].label, "2 selected")
        app.buttons["Change to"].firstMatch.tap()
        app.buttons["To do"].firstMatch.tap()
        let skipped = app.staticTexts["selection-skipped"]
        XCTAssertTrue(skipped.waitForExistence(timeout: 3))
        XCTAssertEqual(skipped.label, "1 block left unchanged")
        attach("skipped")
        XCTAssertTrue(verse.exists)
    }
}
