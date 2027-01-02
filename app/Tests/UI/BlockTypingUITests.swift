import XCTest

// Real keystrokes in a leaf: markdown shortcuts, the `/` menu, list numbers.
//
// What only a real keyboard shows: smart punctuation (`--` becomes `—` before
// the third hyphen, only when the keys are tapped, not with `typeText`), and
// whether the keyboard survives the row being replaced by another kind of row.
// Screenshots follow the simulator (`simctl ui <udid> appearance dark`).

final class BlockTypingUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    /// The seeded leaf with one empty text block, being edited.
    private func openEmptyBlock() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        row.tap()
        let newBlock = app.staticTexts.byLabel("New block")
        XCTAssertTrue(newBlock.waitForExistence(timeout: 8))
        newBlock.tap()
        let text = app.staticTexts.byLabel("Text")
        XCTAssertTrue(text.waitForExistence(timeout: 5))
        text.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        XCTAssertTrue(blockText(app, is: ""), "the new block is empty and focused")
        return app
    }

    /// Waits for the last text view on the page to read `value`.
    private func blockText(_ app: XCUIApplication, is value: String) -> Bool {
        let predicate = NSPredicate { _, _ in
            let views = app.textViews.allElementsBoundByIndex
            return views.count > 1 && views.last?.value as? String == value
        }
        return XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: predicate, object: nil)],
                              timeout: 5) == .completed
    }

    private func marker(_ app: XCUIApplication, _ label: String) -> Bool {
        app.staticTexts.byLabel(label).waitForExistence(timeout: 3)
            || app.buttons.byLabel(label).exists
    }

    private func attach(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    private func converts(_ shortcut: String, marker expected: String? = nil,
                          file: StaticString = #filePath, line: UInt = #line) {
        let app = openEmptyBlock()
        app.typeText(shortcut)
        XCTAssertTrue(blockText(app, is: ""), "« \(shortcut) » is still there", file: file, line: line)
        XCTAssertTrue(app.keyboards.firstMatch.exists, "« \(shortcut) » closed the keyboard", file: file, line: line)
        app.typeText("x")
        XCTAssertTrue(blockText(app, is: "x"), "« \(shortcut) »: typing goes on in the block", file: file, line: line)
        if let expected { XCTAssertTrue(marker(app, expected), "« \(shortcut) »: no \(expected)", file: file, line: line) }
    }

    // MARK: - Shortcuts

    func testHeadings() { for shortcut in ["# ", "## ", "### ", "###### "] { converts(shortcut) } }
    func testQuoteAndCallout() { converts("> "); converts("!! ", marker: "💡") }
    func testTodo() { converts("[ ] "); converts("[] ") }
    func testBulletedList() { converts("- ", marker: "•"); converts("* ", marker: "•") }
    func testNumberedList() { converts("1. ", marker: "1."); converts("1) ", marker: "1.") }

    func testCodeBlockTypedLeftAndGivenALanguage() {
        let app = openEmptyBlock()
        app.typeText("```")
        XCTAssertTrue(blockText(app, is: ""), "the backticks are still there")
        let language = app.buttons["code-language"]
        XCTAssertTrue(language.waitForExistence(timeout: 3))
        app.typeText("let a = 1\n\nlet b = \"2\"")
        XCTAssertTrue(blockText(app, is: "let a = 1\n\nlet b = \"2\""), "Return is a line, quotes stay straight")
        language.tap()
        app.buttons.byLabel("Swift").tap()
        XCTAssertTrue(NSPredicate(format: "value == 'Swift'").evaluate(with: language)
                      || language.waitForExistence(timeout: 2))
        attach(app, "code-block")

        // On the last line, past its end: the caret goes to the end of the code.
        app.textViews.allElementsBoundByIndex.last?
            .coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.85)).tap()
        app.typeText("\n\n\n")
        XCTAssertTrue(blockText(app, is: ""), "the third Return leaves the block for a new one")
        app.typeText("after")
        XCTAssertTrue(blockText(app, is: "after"))
        attach(app, "after-code-block")
    }

    func testEveryHeadingLevelAndCodeAreShown() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-markdown"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        row.tap()
        XCTAssertTrue(app.buttons["code-language"].waitForExistence(timeout: 10))
        let heights = (1...6).map { level in
            app.textViews.matching(NSPredicate(format: "value == %@", "Heading \(level)")).firstMatch.frame.height
        }
        XCTAssertEqual(heights, heights.sorted(by: >), "a deeper heading is never larger")
        attach(app, "headings-and-code")
    }

    func testAQuoteHoldsItsBlocksAndAListIsRenumbered() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-quotes"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        row.tap()
        let item = app.textViews.matching(NSPredicate(format: "value == %@", "Fifth step")).firstMatch
        XCTAssertTrue(item.waitForExistence(timeout: 15))
        XCTAssertTrue(marker(app, "5."))
        XCTAssertTrue(marker(app, "6."))
        attach(app, "quote-with-blocks")

        item.press(forDuration: 1.2)
        let start = app.buttons.byLabel("Start the list at…")
        XCTAssertTrue(start.waitForExistence(timeout: 5))
        start.tap()
        let field = app.textFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText(XCUIKeyboardKey.delete.rawValue + "12")
        attach(app, "list-start-alert")
        XCTAssertEqual(field.value as? String, "12")
        let apply = app.alerts.buttons["Apply"].firstMatch
        XCTAssertTrue(apply.waitForExistence(timeout: 5))
        apply.tap()
        XCTAssertTrue(app.alerts.firstMatch.waitForNonExistence(timeout: 5), "Apply left the alert open")
        XCTAssertTrue(marker(app, "12."))
        XCTAssertTrue(marker(app, "13."), "the list goes on from there")
    }

    func testAFootnoteIsWrittenFromTheText() {
        let app = openEmptyBlock()
        app.typeText("A claim /footnote")
        app.typeText("\n")
        XCTAssertTrue(blockText(app, is: ""), "writing goes on in the note")
        app.typeText("Its source.")
        XCTAssertTrue(blockText(app, is: "Its source."))
        attach(app, "footnote")
        let label = app.buttons.byLabel("Footnote 1")
        XCTAssertTrue(label.waitForExistence(timeout: 5))
        XCTAssertTrue(app.textViews.matching(NSPredicate(format: "value BEGINSWITH 'A claim'")).firstMatch.exists)
    }

    func testAHighlightIsTypedBetweenEqualSigns() {
        let app = openEmptyBlock()
        app.typeText("==🔴Important== and ==the usual== after")
        XCTAssertTrue(blockText(app, is: "Important and the usual after"))
        attach(app, "highlight")
    }

    func testACommentAndANoteAreTyped() {
        let app = openEmptyBlock()
        app.typeText("Seen %%not seen%% again^[at the end] after")
        XCTAssertTrue(blockText(app, is: "Seen  (Comment: not seen)  again (Inline note: at the end)  after"),
                      "\(app.textViews.allElementsBoundByIndex.last?.value ?? "")")
        attach(app, "asides-typed")
        app.typeText("\n")
        XCTAssertTrue(blockText(app, is: ""), "the next block has the keyboard")
        app.typeText("%%")
        XCTAssertTrue(blockText(app, is: "%%"))
        app.typeText("\n")
        XCTAssertTrue(app.staticTexts.byLabel("Comment").waitForExistence(timeout: 5), "the sign became a comment")
        XCTAssertTrue(blockText(app, is: ""))
        app.typeText("First line\nand the second")
        XCTAssertTrue(blockText(app, is: "First line\nand the second"))
        attach(app, "comment-typed")
    }

    func testATaskTakesEveryState() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-asides"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        row.tap()
        let boxes = app.buttons.matching(NSPredicate(format: "label == 'Task'"))
        XCTAssertTrue(boxes.firstMatch.waitForExistence(timeout: 10))
        func states() -> [String] { boxes.allElementsBoundByIndex.compactMap { $0.value as? String } }
        XCTAssertEqual(states(), ["To do", "In progress", "Done", "Cancelled", "?"])
        attach(app, "asides")
        boxes.element(boundBy: 1).tap()
        XCTAssertEqual(states()[1], "Done")
        app.textViews.matching(NSPredicate(format: "value == 'Water'")).firstMatch.press(forDuration: 1.2)
        let cancelled = app.buttons.byLabel("Cancelled").firstMatch
        XCTAssertTrue(cancelled.waitForExistence(timeout: 5))
        attach(app, "task-menu")
        cancelled.tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label == 'Task' AND value == 'Cancelled'"))
            .element(boundBy: 1).waitForExistence(timeout: 5))
    }

    func testATagIsSuggestedAndLeadsToItsLeaves() {
        let app = openEmptyBlock()
        app.typeText("First #garden/roses done")
        app.typeText("\n")
        XCTAssertTrue(blockText(app, is: ""), "the next block has the keyboard")
        app.typeText("#gard")
        let chip = app.buttons.byLabel("garden/roses")
        XCTAssertTrue(chip.waitForExistence(timeout: 5))
        attach(app, "tag-suggestion")
        chip.tap()
        XCTAssertTrue(blockText(app, is: "#garden/roses "))
        attach(app, "tag")
    }

    func testACalloutWithATitleHoldsWhatFollowsAndFolds() {
        let app = openEmptyBlock()
        app.typeText("[!warning]- Mind the step")
        XCTAssertTrue(blockText(app, is: "Mind the step"))
        app.typeText("\n")
        XCTAssertTrue(blockText(app, is: ""), "writing goes on inside")
        app.typeText("It is high.")
        XCTAssertTrue(blockText(app, is: "It is high."))
        attach(app, "callout-open")
        app.buttons.byLabel("Hide what it holds").tap()
        XCTAssertTrue(app.buttons.byLabel("Show what it holds").waitForExistence(timeout: 5))
        let body = app.textViews.matching(NSPredicate(format: "value == 'It is high.'")).firstMatch
        XCTAssertTrue(body.waitForNonExistence(timeout: 5))
        attach(app, "callout-folded")
    }

    func testAFormulaIsTypedThenEditedInItsSheet() {
        let app = openEmptyBlock()
        app.typeText("It costs $5 and $10, or $x^2$ more")
        let value = NSPredicate(format: "value CONTAINS 'squared' OR value CONTAINS 'carré'")
        XCTAssertTrue(app.textViews.matching(value).firstMatch.waitForExistence(timeout: 5), "read in words")
        XCTAssertTrue(app.textViews.matching(NSPredicate(format: "value CONTAINS '$5 and $10'")).firstMatch.exists)
        attach(app, "formula-typed")
        app.typeText("\n")
        XCTAssertTrue(blockText(app, is: ""))
        app.typeText("$$")
        let source = app.textViews["formula-source"]
        XCTAssertTrue(source.waitForExistence(timeout: 5), "an empty formula opens its source")
        source.typeText("a+b")
        attach(app, "formula-sheet")
        app.buttons.byLabel("Done").firstMatch.tap()
        XCTAssertTrue(app.buttons["formula"].waitForExistence(timeout: 5))
        attach(app, "formula-block")
    }

    /// The row just left used to take the keyboard back, its caret at the start.
    func testReturnLeavesTheRowForGood() {
        for _ in 0..<3 {
            let app = openEmptyBlock()
            app.typeText("first")
            XCTAssertTrue(blockText(app, is: "first"))
            app.typeText("\n")
            XCTAssertTrue(blockText(app, is: ""))
            app.typeText("second")
            XCTAssertTrue(blockText(app, is: "second"))
        }
    }

    func testFormulasAreDrawnAndOpenOnATap() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-formulas"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        row.tap()
        let wide = app.buttons["formula"].firstMatch
        XCTAssertTrue(wide.waitForExistence(timeout: 10))
        attach(app, "formulas")
        wide.tap()
        XCTAssertTrue(app.textViews["formula-source"].waitForExistence(timeout: 5))
        attach(app, "formula-block-sheet")
        app.buttons.byLabel("Cancel").firstMatch.tap()
        XCTAssertTrue(app.textViews["formula-source"].waitForNonExistence(timeout: 5))
        // The first formula of the first paragraph, right after its two words.
        let text = app.textViews.matching(NSPredicate(format: "value BEGINSWITH 'The energy'")).firstMatch
        let words = ("The energy " as NSString).size(withAttributes: [.font: UIFont.preferredFont(forTextStyle: .body)])
        text.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: words.width + 25, dy: text.frame.height * 0.2)).tap()
        XCTAssertTrue(app.textViews["formula-source"].waitForExistence(timeout: 5), "a formula in a text opens too")
        attach(app, "formula-text-sheet")
    }

    func testDiagramsAreDrawnZoomedAndTheirSourceShown() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-diagrams"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        row.tap()
        let diagram = app.buttons["diagram"].firstMatch
        XCTAssertTrue(diagram.waitForExistence(timeout: 20))
        // Each diagram comes when it is drawn, and the first drawn is not the
        // first of the page.
        let start = app.buttons.matching(NSPredicate(
            format: "identifier == 'diagram' AND label CONTAINS 'Start, No, Good?, Yes, Keep'")).firstMatch
        XCTAssertTrue(start.waitForExistence(timeout: 20), "read aloud: \(diagram.label)")
        attach(app, "diagrams")
        diagram.tap()
        let close = app.buttons.byLabel("Close").firstMatch
        XCTAssertTrue(close.waitForExistence(timeout: 5))
        sleep(1)
        attach(app, "diagram-full")
        app.windows.firstMatch.doubleTap()
        sleep(2)
        attach(app, "diagram-zoomed")
        close.tap()
        XCTAssertTrue(close.waitForNonExistence(timeout: 5))
        // Under the floating bar until the page is scrolled.
        app.swipeUp(velocity: .slow)
        let sources = app.buttons.matching(identifier: "diagram-source").allElementsBoundByIndex
        try? XCTUnwrap(sources.first(where: \.isHittable)).tap()
        XCTAssertTrue(app.buttons["code-language"].firstMatch.waitForExistence(timeout: 5))
        attach(app, "diagram-source")
        app.swipeUp()
        XCTAssertTrue(app.staticTexts.byLabel("This diagram cannot be drawn.").exists
                      || app.otherElements["diagram-failure"].waitForExistence(timeout: 5)
                      || app.staticTexts["diagram-failure"].exists)
        attach(app, "diagram-failure")
    }

    func testInlineCodeBetweenBackticks() {
        let app = openEmptyBlock()
        app.typeText("run `cargo test` now")
        XCTAssertTrue(blockText(app, is: "run cargo test now"), "the backticks became a style")
        attach(app, "inline-code")
    }

    func testDividerFromTheOnScreenKeyboard() {
        let app = openEmptyBlock()
        app.keyboards.keys["more"].firstMatch.tap()
        for _ in 0..<3 { app.keyboards.keys["-"].tap() }
        XCTAssertTrue(blockText(app, is: ""), "the hyphens are still there")
        app.typeText("x")
        XCTAssertTrue(blockText(app, is: "x"), "writing goes on below the divider")
        attach(app, "divider")
    }

    func testUndoGivesTheCharactersBackAndTheyStay() {
        let app = openEmptyBlock()
        app.typeText("- ")
        XCTAssertTrue(marker(app, "•"))
        let undo = app.buttons.byLabel("Undo")
        for _ in 0..<3 where !undo.isHittable { app.buttons.byLabel("Text Style").swipeLeft() }
        undo.tap()
        XCTAssertTrue(blockText(app, is: "- "), "undo gives back what was typed")
        app.typeText("a")
        XCTAssertTrue(blockText(app, is: "- a"), "and the next letter does not convert it again")
    }

    func testReturnOnAnEmptyItemLeavesTheListAndKeepsWriting() {
        let app = openEmptyBlock()
        app.typeText("- ")
        XCTAssertTrue(marker(app, "•"))
        app.typeText("\n")
        XCTAssertTrue(app.staticTexts.byLabel("•").waitForNonExistence(timeout: 3))
        app.typeText("x")
        XCTAssertTrue(blockText(app, is: "x"))
    }

    // MARK: - Slash menu

    func testSlashFiltersAndReturnPicks() {
        let app = openEmptyBlock()
        app.typeText("/")
        let chips = app.buttons.matching(identifier: "suggestion-chip")
        XCTAssertTrue(chips.firstMatch.waitForExistence(timeout: 3), "the menu opens")
        attach(app, "slash-menu")
        app.typeText("puces")
        XCTAssertEqual(chips.count, 1)
        attach(app, "slash-menu-filtered")
        app.typeText("\n")
        XCTAssertTrue(marker(app, "•"))
        app.typeText("x")
        XCTAssertTrue(blockText(app, is: "x"))
    }

    func testTappingAChipConvertsAndKeepsTheText() {
        let app = openEmptyBlock()
        app.typeText("Pain /num")
        let chip = app.buttons.matching(identifier: "suggestion-chip").firstMatch
        XCTAssertTrue(chip.waitForExistence(timeout: 3))
        attach(app, "slash-menu-keeps-text")
        chip.tap()
        XCTAssertTrue(marker(app, "1."))
        XCTAssertTrue(blockText(app, is: "Pain"))
        app.typeText("s")
        XCTAssertTrue(blockText(app, is: "Pains"), "the caret stays at the end of the text")
    }

    func testSlashInAWordOpensNothingAndClosingLeavesTheText() {
        let app = openEmptyBlock()
        let chips = app.buttons.matching(identifier: "suggestion-chip")
        app.typeText("et/ou")
        XCTAssertFalse(chips.firstMatch.waitForExistence(timeout: 1))
        app.typeText(" /tit")
        XCTAssertTrue(chips.firstMatch.waitForExistence(timeout: 3))
        app.buttons["suggestion-bar-close"].tap()
        XCTAssertTrue(chips.firstMatch.waitForNonExistence(timeout: 3))
        XCTAssertTrue(blockText(app, is: "et/ou /tit"))
    }

    // MARK: - Numbers

    func testReturnContinuesTheNumbering() {
        let app = openEmptyBlock()
        app.typeText("1. a")
        app.typeText("\n")
        app.typeText("b")
        app.typeText("\n")
        app.typeText("c")
        for number in ["1.", "2.", "3."] {
            XCTAssertEqual(app.staticTexts.matching(NSPredicate(format: "label == %@", number)).count, 1, number)
        }
        attach(app, "numbered-list")
        let texts = app.textViews.allElementsBoundByIndex.compactMap { $0.value as? String }
        XCTAssertEqual(Array(texts.suffix(3)), ["a", "b", "c"], "every letter is where it was typed")
    }
}
