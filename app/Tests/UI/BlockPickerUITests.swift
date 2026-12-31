import XCTest

// End-to-end flow through the block picker from a seeded leaf.

final class BlockPickerUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func openSeededDoc() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        row.tap()
        XCTAssertTrue(app.staticTexts.byLabel("New block").waitForExistence(timeout: 8))
        return app
    }

    func testTapAddBlockOpensPicker() {
        let app = openSeededDoc()
        app.staticTexts.byLabel("New block").tap()
        XCTAssertTrue(app.staticTexts.byLabel("Add a block").waitForExistence(timeout: 3))
    }

    func testThePickerGrowsToTheFullHeight() {
        let app = openSeededDoc()
        app.staticTexts.byLabel("New block").tap()
        let title = app.staticTexts.byLabel("Add a block")
        XCTAssertTrue(title.waitForExistence(timeout: 3))
        Thread.sleep(forTimeInterval: 1)
        let window = app.windows.firstMatch
        XCTAssertGreaterThan(title.frame.midY, window.frame.height * 0.4)
        keep(app, "picker half")
        title.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(
            forDuration: 0.1, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.05)))
        Thread.sleep(forTimeInterval: 1)
        XCTAssertLessThan(title.frame.midY, window.frame.height * 0.2)
        keep(app, "picker full")
    }

    private func keep(_ app: XCUIApplication, _ name: String) {
        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }

    /// Scrolls the picker until `label` is on screen.
    ///
    /// The picker's list is lazy, so a plain `.exists` only sees the rows
    /// materialised at the current scroll offset — which is why asserting
    /// every type up front failed for the entries further down.
    private func pickerRow(_ app: XCUIApplication, _ label: String) -> Bool {
        let row = app.staticTexts.byLabel(label)
        for _ in 0..<12 {
            if row.exists { return true }
            // A fast swipe goes past rows without ever showing them.
            app.swipeUp(velocity: .slow)
        }
        return row.exists
    }

    func testPickerShowsAllBlockTypes() {
        let app = openSeededDoc()
        app.staticTexts.byLabel("New block").tap()
        XCTAssertTrue(app.staticTexts.byLabel("Add a block").waitForExistence(timeout: 3))
        for label in ["Text", "Title 1", "To do", "Divider", "PDF"] {
            XCTAssertTrue(pickerRow(app, label), "block type '\(label)' not offered")
        }
    }

    func testAnEmptyBlockInvitesToWrite() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "-AppleLanguages", "(fr)", "-AppleLocale", "fr_FR"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        row.tap()
        let newBlock = app.staticTexts.byLabel("Nouveau bloc")
        XCTAssertTrue(newBlock.waitForExistence(timeout: 8))
        newBlock.tap()
        XCTAssertTrue(pickerRow(app, "Texte"))
        app.staticTexts.byLabel("Texte").tap()
        // The invitation leaves as soon as the caret is there.
        let hideKeyboard = app.buttons["Masquer le clavier"].firstMatch
        XCTAssertTrue(hideKeyboard.waitForExistence(timeout: 8))
        hideKeyboard.tap()
        let empty = app.textViews.matching(NSPredicate(format: "value == %@", "Écrivez ici…")).firstMatch
        XCTAssertTrue(empty.waitForExistence(timeout: 5))
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "empty-block"; shot.lifetime = .keepAlways; add(shot)
    }

    /// A picture never takes the caret: the block last written in used to
    /// decide where the button under the last block added.
    func testNewBlockGoesUnderAPictureAtTheEnd() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-every-block", "--ui-test-insert-heic",
                               "-pinkha.settings.appearance", "dark"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 20))
        row.tap()
        let first = app.textViews.matching(NSPredicate(format: "value == 'Fruit'")).firstMatch
        XCTAssertTrue(first.waitForExistence(timeout: 10))
        first.tap()
        // Under the keyboard, there is nothing left to swipe on.
        app.buttons["Hide Keyboard"].firstMatch.tap()
        sleep(1)
        let new = app.staticTexts.byLabel("New block")
        for _ in 0..<12 where !(new.exists && new.isHittable) { app.swipeUp() }
        new.tap()
        XCTAssertTrue(app.staticTexts.byLabel("Add a block").waitForExistence(timeout: 5))
        XCTAssertTrue(pickerRow(app, "Quote"))
        app.staticTexts.byLabel("Quote").tap()
        sleep(2)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "new-block-under-picture"
        shot.lifetime = .keepAlways
        add(shot)
        let picture = app.images.matching(NSPredicate(format: "identifier BEGINSWITH 'image-block-'")).firstMatch
        let focused = app.textViews.matching(NSPredicate(format: "hasKeyboardFocus == true")).firstMatch
        XCTAssertTrue(focused.waitForExistence(timeout: 5), "the new block does not have the caret")
        XCTAssertTrue(picture.exists)
        XCTAssertGreaterThan(focused.frame.minY, picture.frame.maxY - 1)
    }

    private func openLeafSheet(_ app: XCUIApplication) -> XCUIElement {
        let new = app.staticTexts.byLabel("New block")
        for _ in 0..<6 where !new.isHittable { app.swipeUp() }
        new.tap()
        XCTAssertTrue(app.staticTexts.byLabel("Add a block").waitForExistence(timeout: 5))
        // By its name in the code: the bar under the page has a « Leaf » too.
        let leaf = app.buttons["pick-leaf"]
        for _ in 0..<12 where !(leaf.exists && leaf.isHittable) { app.swipeUp(velocity: .slow) }
        leaf.tap()
        let field = app.textFields["leaf-insertion-name"]
        XCTAssertTrue(field.waitForExistence(timeout: 5), "the leaf sheet did not open")
        return field
    }

    private func attach(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testANewLeafAndAnExistingOneAreAddedFromThePicker() {
        let app = openSeededDoc()
        _ = openLeafSheet(app)
        sleep(1)
        attach("leaf-sheet")
        app.buttons["leaf-insertion-create"].firstMatch.tap()
        sleep(1)
        attach("leaf-created")
        XCTAssertTrue(app.staticTexts.byLabel("Untitled").waitForExistence(timeout: 5))

        _ = openLeafSheet(app)
        let existing = app.buttons.matching(identifier: "leaf-insertion-existing")
            .matching(NSPredicate(format: "label CONTAINS 'Seeded Leaf 2'")).firstMatch
        for _ in 0..<6 where !(existing.exists && existing.isHittable) { app.swipeUp(velocity: .slow) }
        existing.tap()
        sleep(1)
        attach("leaf-picked")
        XCTAssertTrue(app.staticTexts.byLabel("Seeded Leaf 2").waitForExistence(timeout: 5))
    }

    func testPickerCancelClosesIt() {
        let app = openSeededDoc()
        app.staticTexts.byLabel("New block").tap()
        XCTAssertTrue(app.staticTexts.byLabel("Add a block").waitForExistence(timeout: 3))
        app.buttons["Cancel"].tap()
        XCTAssertFalse(app.staticTexts.byLabel("Add a block").waitForExistence(timeout: 1))
    }
}
