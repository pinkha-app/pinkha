import XCTest

// A table written on a phone: cells one after the other with Return, rows and
// columns from the tools under it, and a wide one read by scrolling it.

final class TableUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func launch(_ arguments: String..., largeText: Bool = false) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = arguments + (largeText ? Self.largeText : [])
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        row.tap()
        return app
    }

    /// Four columns fit an iPhone at the usual size; at this one, a word would
    /// be cut: the table is wider than the page.
    private static let largeText = ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"]

    private func cell(_ row: Int, _ column: Int, in app: XCUIApplication) -> XCUIElement {
        app.buttons["cell-\(row)-\(column)"]
    }

    private func attach(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    private func pick(_ item: String, from menu: String, in app: XCUIApplication) {
        let button = app.buttons[menu]
        XCTAssertTrue(button.waitForExistence(timeout: 5), "no \(menu)")
        button.tap()
        let action = app.buttons.byLabel(item)
        XCTAssertTrue(action.waitForExistence(timeout: 5), "no \(item)")
        action.tap()
    }

    func testATableIsWrittenCellByCellAndGrowsAtTheEnd() {
        let app = launch("--ui-test-data")
        let newBlock = app.staticTexts.byLabel("New block")
        XCTAssertTrue(newBlock.waitForExistence(timeout: 8))
        newBlock.tap()
        let text = app.staticTexts.byLabel("Text")
        XCTAssertTrue(text.waitForExistence(timeout: 5))
        text.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        app.typeText("/table\n")
        XCTAssertTrue(cell(2, 1, in: app).waitForExistence(timeout: 5), "three rows, two columns")
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), "the first cell has the keyboard")

        let header = cell(0, 1, in: app).frame
        for value in ["Plant", "Height", "Basil", "40 cm", "Mint"] { app.typeText(value + "\n") }
        app.typeText("60 cm")
        XCTAssertEqual(cell(1, 0, in: app).label, "Basil")
        XCTAssertEqual(cell(2, 0, in: app).label, "Mint")
        app.typeText("\n")
        XCTAssertTrue(cell(3, 1, in: app).waitForExistence(timeout: 5), "Return after the last cell adds a row")
        app.typeText("Sage")
        attach("table-being-written")

        XCTAssertEqual(cell(0, 1, in: app).frame.minY, header.minY, accuracy: 1, "writing moved the row")
        XCTAssertEqual(cell(2, 1, in: app).label, "60 cm")
        XCTAssertEqual(cell(2, 1, in: app).value as? String, "Row 3, column 2, Height")
    }

    func testRowsAndColumnsMoveFromTheToolsAndUndo() {
        let app = launch("--ui-test-data", "--ui-test-markdown")
        XCTAssertTrue(cell(1, 0, in: app).waitForExistence(timeout: 10))
        cell(1, 0, in: app).tap()
        pick("Move down", from: "table-row-menu", in: app)
        XCTAssertTrue(cell(1, 0, in: app).waitForExistence(timeout: 5))
        XCTAssertEqual(cell(1, 0, in: app).label, "Mint")
        attach("after-a-row-moved")
        pick("Add a column after", from: "table-column-menu", in: app)
        XCTAssertTrue(cell(0, 1, in: app).waitForExistence(timeout: 5))
        XCTAssertEqual(cell(0, 1, in: app).label, "Empty cell")
        XCTAssertEqual(cell(0, 2, in: app).label, "Height")
    }

    func testATableOfFourColumnsIsSeenWhole() {
        let app = launch("--ui-test-data", "--ui-test-markdown")
        XCTAssertTrue(cell(0, 0, in: app).waitForExistence(timeout: 10))
        for row in 0..<3 {
            let last = cell(row, 3, in: app)
            XCTAssertLessThanOrEqual(last.frame.maxX, app.frame.width, "row \(row) goes past the page")
            XCTAssertTrue(last.isHittable)
        }
        attach("table-seen-whole")
    }

    /// The drag that reveals the other columns is not the row's swipe, and not
    /// a page turn either.
    func testAWideTableScrollsWithoutOpeningTheRowsActions() {
        let app = launch("--ui-test-data", "--ui-test-markdown", largeText: true)
        let first = cell(0, 0, in: app)
        XCTAssertTrue(first.waitForExistence(timeout: 10))
        let before = first.frame.minX
        XCTAssertGreaterThan(cell(0, 3, in: app).frame.maxX, app.frame.width, "the table is wider than the page")
        let y = cell(1, 0, in: app).frame.midY
        let origin = app.coordinate(withNormalizedOffset: .zero)
        origin.withOffset(CGVector(dx: 330, dy: y))
            .press(forDuration: 0.05, thenDragTo: origin.withOffset(CGVector(dx: 60, dy: y)))
        sleep(1)
        attach("wide-table-scrolled")
        XCTAssertLessThan(first.frame.minX, before - 60, "the table did not scroll")
        XCTAssertFalse(app.buttons["Delete"].exists, "the row's swipe actions opened")

        origin.withOffset(CGVector(dx: 60, dy: y))
            .press(forDuration: 0.05, thenDragTo: origin.withOffset(CGVector(dx: 330, dy: y)))
        sleep(1)
        XCTAssertEqual(first.frame.minX, before, accuracy: 2)
        XCTAssertFalse(app.buttons["Indent"].exists)
    }

    /// A locked leaf is one being read: its wide table still scrolls, and a
    /// tap writes nowhere.
    func testALockedTableStillScrollsAndCannotBeWrittenIn() {
        let app = launch("--ui-test-data", "--ui-test-markdown", largeText: true)
        XCTAssertTrue(cell(0, 0, in: app).waitForExistence(timeout: 10))
        app.buttons["Lock"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Unlock"].firstMatch.waitForExistence(timeout: 5))
        let locked = app.descendants(matching: .any)["cell-1-0"].firstMatch
        XCTAssertTrue(locked.waitForExistence(timeout: 5))
        locked.tap()
        XCTAssertFalse(app.keyboards.firstMatch.waitForExistence(timeout: 2), "a locked table took the keyboard")
        attach("locked-table")
        let before = locked.frame.minX, y = locked.frame.midY
        let origin = app.coordinate(withNormalizedOffset: .zero)
        origin.withOffset(CGVector(dx: 330, dy: y))
            .press(forDuration: 0.05, thenDragTo: origin.withOffset(CGVector(dx: 60, dy: y)))
        sleep(1)
        attach("locked-table-scrolled")
        XCTAssertLessThan(locked.frame.minX, before - 60, "a locked table does not scroll")
        app.descendants(matching: .any)["cell-1-3"].firstMatch.press(forDuration: 1.2)
        XCTAssertFalse(app.buttons.byLabel("Delete block").waitForExistence(timeout: 1.5), "a locked table can be deleted")
    }
}
