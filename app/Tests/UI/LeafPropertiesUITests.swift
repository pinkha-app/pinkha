import XCTest

/// #673: the properties of a leaf show under its title and are edited from
/// there. `--ui-test-properties` seeds « Journal » and « Tempo » in it:
/// Publication, Topics and Summary filled, four other columns empty.
final class LeafPropertiesUITests: XCTestCase {

    override func setUpWithError() throws { continueAfterFailure = false }

    private func launch(_ extra: [String] = []) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-clean", "--ui-test-properties",
                               "-AppleLanguages", "(en)", "-AppleLocale", "en_US"] + extra
        app.launch()
        return app
    }

    private func picture(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    private func element(_ id: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    private func openTempo(in app: XCUIApplication) {
        let leaf = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label == 'Tempo' OR label BEGINSWITH 'Tempo,'")).firstMatch
        // An upright iPad opens with its list folded.
        let list = app.buttons.matching(
            NSPredicate(format: "label IN {'Show Sidebar', 'Afficher la barre latérale'}")).firstMatch
        if !leaf.waitForExistence(timeout: 6), list.exists { list.tap() }
        XCTAssertTrue(leaf.waitForExistence(timeout: 6), "no « Tempo »")
        leaf.tap()
        XCTAssertTrue(element("leaf-property-Publication", in: app).waitForExistence(timeout: 8), "no properties")
    }

    func testThePropertiesShowUnderTheTitleAndAreEditedInTheSheet() {
        let app = launch()
        openTempo(in: app)
        XCTAssertTrue(element("leaf-property-Publication", in: app).label.contains("2019"))
        XCTAssertFalse(element("leaf-property-Mood", in: app).exists)
        picture("leaf")

        element("leaf-properties-more", in: app).tap()
        XCTAssertTrue(app.navigationBars["Properties"].waitForExistence(timeout: 5))
        picture("sheet-medium")
        app.swipeUp()
        picture("sheet")
        app.buttons.matching(NSPredicate(format: "label == 'Silence'")).firstMatch.tap()
        app.navigationBars["Properties"].buttons["Done"].tap()
        let topics = element("leaf-property-Topics", in: app)
        expectation(for: NSPredicate(format: "label CONTAINS 'Silence'"), evaluatedWith: topics)
        waitForExpectations(timeout: 5)
        picture("leaf-edited")
    }

    func testAnOptionIsRenamedAndColouredFromTheLeaf() {
        let app = launch()
        openTempo(in: app)
        element("leaf-property-Topics", in: app).tap()
        XCTAssertTrue(app.navigationBars["Properties"].waitForExistence(timeout: 5))
        app.swipeUp()
        picture("pills")
        app.buttons.matching(NSPredicate(format: "label == 'Trust'")).firstMatch.press(forDuration: 1)
        XCTAssertTrue(app.navigationBars["Edit option"].waitForExistence(timeout: 5))
        let name = app.textFields["option-name"].firstMatch
        XCTAssertEqual(name.value as? String, "Trust")
        name.tap()
        name.typeText(" two")
        element("option-color-blue", in: app).tap()
        picture("option-editor")
        app.navigationBars["Edit option"].buttons["Done"].tap()
        XCTAssertTrue(app.navigationBars["Edit option"].waitForNonExistence(timeout: 5))
        picture("pills-edited")
        app.navigationBars["Properties"].buttons["Done"].tap()
        let topics = element("leaf-property-Topics", in: app)
        expectation(for: NSPredicate(format: "label CONTAINS 'Trust two'"), evaluatedWith: topics)
        waitForExpectations(timeout: 5)
        picture("leaf-pills")
    }

    func testDraggingAColumnOfTheBookChangesTheOrder() {
        let app = launch()
        let books = app.buttons.matching(NSPredicate(format: "label == 'Books'")).firstMatch
        XCTAssertTrue(books.waitForExistence(timeout: 10))
        books.tap()
        app.staticTexts["Journal"].firstMatch.tap()
        let options = app.buttons["Book options"].firstMatch
        XCTAssertTrue(options.waitForExistence(timeout: 5))
        options.tap()
        app.buttons["Properties…"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Properties"].waitForExistence(timeout: 5))
        app.swipeUp(velocity: .slow)
        app.swipeDown(velocity: .fast)
        let mood = app.staticTexts["Mood"].firstMatch, publication = app.staticTexts["Publication"].firstMatch
        XCTAssertGreaterThan(mood.frame.minY, publication.frame.minY)
        picture("columns-before")
        mood.press(forDuration: 1, thenDragTo: publication, withVelocity: .slow, thenHoldForDuration: 0.5)
        expectation(for: NSPredicate { _, _ in mood.frame.minY < publication.frame.minY }, evaluatedWith: nil)
        waitForExpectations(timeout: 5)
        picture("columns-after")
    }

    func testLargeTextStacksNamesAndValues() {
        let app = launch(["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"])
        openTempo(in: app)
        picture("leaf-large-text")
        element("leaf-property-Publication", in: app).tap()
        XCTAssertTrue(app.navigationBars["Properties"].waitForExistence(timeout: 5))
        picture("sheet-large-text")
    }

    func testALockedLeafShowsThemInPlaceAndChangesNothing() {
        let app = launch()
        openTempo(in: app)
        let row = element("leaf-property-Summary", in: app)
        let before = row.frame
        app.buttons["Lock"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Unlock"].firstMatch.waitForExistence(timeout: 5))
        // The room for an icon and a cover folds: up, never down.
        XCTAssertLessThanOrEqual(row.frame.minY, before.minY + 0.5)
        row.tap()
        XCTAssertTrue(app.navigationBars["Properties"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Silence"].exists)
        app.swipeUp()
        picture("sheet-locked")
    }

    func testALeafOfALockedBookStillChangesItsProperties() {
        let app = launch()
        let books = app.buttons.matching(NSPredicate(format: "label == 'Books'")).firstMatch
        XCTAssertTrue(books.waitForExistence(timeout: 10))
        books.tap()
        app.staticTexts["Journal"].firstMatch.tap()
        let lock = app.buttons["Lock"].firstMatch
        XCTAssertTrue(lock.waitForExistence(timeout: 5))
        lock.tap()
        XCTAssertTrue(app.buttons["Unlock"].firstMatch.waitForExistence(timeout: 5))
        app.staticTexts["Tempo"].firstMatch.tap()
        let more = element("leaf-properties-more", in: app)
        XCTAssertTrue(more.waitForExistence(timeout: 8))
        more.tap()
        XCTAssertTrue(app.navigationBars["Properties"].waitForExistence(timeout: 5))
        app.swipeUp()
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Listening'")).firstMatch.tap()
        picture("sheet-book-locked")
        app.navigationBars["Properties"].buttons["Done"].tap()
        let topics = element("leaf-property-Topics", in: app)
        expectation(for: NSPredicate(format: "label CONTAINS 'Listening'"), evaluatedWith: topics)
        waitForExpectations(timeout: 5)
        picture("leaf-pill-on-two-lines")
    }

    func testTheBookChoosesWhatItsLeavesShow() {
        let app = launch()
        let books = app.buttons.matching(NSPredicate(format: "label == 'Books'")).firstMatch
        XCTAssertTrue(books.waitForExistence(timeout: 10))
        books.tap()
        XCTAssertTrue(app.staticTexts["Journal"].firstMatch.waitForExistence(timeout: 8))
        app.staticTexts["Journal"].firstMatch.tap()
        let options = app.buttons["Book options"].firstMatch
        XCTAssertTrue(options.waitForExistence(timeout: 5))
        options.tap()
        let columns = app.buttons["Properties…"].firstMatch
        XCTAssertTrue(columns.waitForExistence(timeout: 5))
        columns.tap()
        XCTAssertTrue(app.navigationBars["Properties"].waitForExistence(timeout: 5))
        picture("book-columns")
        app.swipeUp()
        picture("book-in-leaves")
        XCTAssertTrue(app.switches["show-properties-in-leaves"].firstMatch.waitForExistence(timeout: 5))
    }

    func testTheRowsReadInFrench() {
        let app = launch(["-AppleLanguages", "(fr)", "-AppleLocale", "fr_FR"])
        openTempo(in: app)
        XCTAssertTrue(element("leaf-property-Publication", in: app).label.contains("lundi 30 septembre 2019"))
        XCTAssertTrue(element("leaf-properties-more", in: app).label.contains("de plus"))
        picture("leaf-french")
        element("leaf-properties-more", in: app).tap()
        XCTAssertTrue(app.navigationBars["Propriétés"].waitForExistence(timeout: 5))
        picture("sheet-french")
    }
}
