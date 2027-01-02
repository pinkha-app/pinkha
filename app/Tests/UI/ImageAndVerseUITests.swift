import XCTest

// Resizing a picture, captioning it, closing a verse's comments, and choosing
// a cover — as the finger does it. Each test leaves screenshots, in dark.

final class ImageAndVerseUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func openLeaf(_ arguments: String...) -> XCUIApplication {
        let app = XCUIApplication()
        // The app's own setting outranks the simulator's.
        app.launchArguments = ["--ui-test-data", "-pinkha.settings.appearance", "dark"] + arguments
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 10), "seeded leaf never appeared")
        row.tap()
        return app
    }

    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    private func picture(in app: XCUIApplication) -> XCUIElement {
        app.images.matching(NSPredicate(format: "identifier BEGINSWITH 'image-block-'")).firstMatch
    }

    func testATallScreenshotFitsAndIsResizedByItsEdge() {
        let app = openLeaf("--ui-test-insert-screenshot")
        let picture = picture(in: app)
        XCTAssertTrue(picture.waitForExistence(timeout: 15), "the picture never showed")
        let before = picture.frame
        keep("screenshot-full")
        XCTAssertLessThanOrEqual(before.height, app.frame.height * 0.65 + 1)
        XCTAssertEqual(before.height / before.width, 2622.0 / 1206.0, accuracy: 0.02)

        let handle = app.descendants(matching: .any)["image-resize-handle"]
        XCTAssertTrue(handle.exists, "no handle to resize with")
        let grip = handle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        grip.press(forDuration: 0.1, thenDragTo: grip.withOffset(CGVector(dx: -100, dy: 0)),
                   withVelocity: .slow, thenHoldForDuration: 0.3)

        let after = picture.frame
        keep("screenshot-resized")
        XCTAssertEqual(before.width - after.width, 100, accuracy: 14, "the edge follows the finger")
        XCTAssertEqual(after.height / after.width, 2622.0 / 1206.0, accuracy: 0.02)
        XCTAssertFalse(app.buttons["Delete"].exists, "the row's swipe actions stayed out of it")
    }

    func testThePictureMenuSizesAndCaptions() {
        let app = openLeaf("--ui-test-insert-screenshot")
        let picture = picture(in: app)
        XCTAssertTrue(picture.waitForExistence(timeout: 15), "the picture never showed")
        let full = picture.frame.width

        picture.press(forDuration: 1.0)
        let small = app.buttons["Small"]
        XCTAssertTrue(small.waitForExistence(timeout: 5), "no sizes in the menu")
        keep("picture-menu")
        small.tap()
        let shrunk = expectation(for: NSPredicate { _, _ in picture.frame.width < full * 0.6 },
                                 evaluatedWith: nil)
        wait(for: [shrunk], timeout: 5)

        picture.press(forDuration: 1.0)
        let caption = app.buttons["Add a caption"]
        XCTAssertTrue(caption.waitForExistence(timeout: 5), "no caption entry")
        caption.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), "the caption is not being edited")
        keep("caption-asked-for")
    }

    func testAnOpenedCommentCloses() {
        let app = openLeaf("--ui-test-verse")
        let closed = app.links.matching(NSPredicate(format: "label CONTAINS '[…]'"))
        XCTAssertTrue(closed.firstMatch.waitForExistence(timeout: 10), "no closed comment: \(app.debugDescription)")
        XCTAssertEqual(closed.count, 2)
        let verse = { (state: String) in
            app.descendants(matching: .any).matching(NSPredicate(format: "value == %@", state)).firstMatch
        }
        XCTAssertTrue(verse("Comments collapsed").exists, "VoiceOver is not told the comments are closed")
        keep("comments-closed")

        closed.firstMatch.tap()
        let open = app.links.matching(NSPredicate(format: "label CONTAINS 'sans article'")).firstMatch
        XCTAssertTrue(open.waitForExistence(timeout: 5), "the comment did not open: \(app.debugDescription)")
        XCTAssertTrue(verse("1 of 2 comments expanded").exists, "VoiceOver is not told one is open")
        keep("comment-open")

        // On its words, not on a bracket.
        open.tap()
        XCTAssertTrue(open.waitForNonExistence(timeout: 5), "the comment did not close")
        XCTAssertEqual(closed.count, 2)
    }

    private func chooseBibleBlock(in app: XCUIApplication, from newBlock: String) {
        let entry = app.staticTexts.byLabel(newBlock)
        XCTAssertTrue(entry.waitForExistence(timeout: 10))
        entry.tap()
        let kind = app.buttons["pick-verse"]
        XCTAssertTrue(app.buttons["pick-text"].waitForExistence(timeout: 5), "no block list")
        for _ in 0..<8 where !(kind.exists && kind.isHittable) { app.swipeUp() }
        kind.tap()
    }

    func testAPassageIsReadBeforeItIsQuoted() {
        let app = openLeaf("--ui-test-verse")
        chooseBibleBlock(in: app, from: "New block")

        let first = app.buttons["verse-1"], second = app.buttons["verse-2"]
        XCTAssertTrue(second.waitForExistence(timeout: 5), "the text is not shown: \(app.debugDescription)")
        XCTAssertTrue(second.label.contains("informe"))
        XCTAssertTrue(first.isSelected)
        XCTAssertFalse(second.isSelected)
        second.tap()
        XCTAssertTrue(!first.isSelected && second.isSelected, "one touch does not take one verse")
        first.tap()
        XCTAssertTrue(first.isSelected && second.isSelected, "two touches do not take a range")
        keep("passage-picker")
    }

    /// No simulator has the ONT Bible app, which is the case shown here.
    func testWithoutTheBibleAppItsCardIsShown() {
        let app = openLeaf("--ui-test-verse")
        let source = app.buttons.matching(NSPredicate(format: "label ENDSWITH 'in La Bible ONT'")).firstMatch
        XCTAssertTrue(source.waitForExistence(timeout: 10), "no source line: \(app.debugDescription)")
        keep("verse")
        source.tap()
        XCTAssertTrue(app.buttons["View in the App Store"].waitForExistence(timeout: 5), "no card")
        XCTAssertTrue(app.buttons["Read on ontbible.com"].exists)
        keep("bible-card")
    }

    func testTheVerseMenuCollapsesEveryComment() {
        let app = openLeaf("--ui-test-verse")
        let closed = app.links.matching(NSPredicate(format: "label CONTAINS '[…]'"))
        XCTAssertTrue(closed.firstMatch.waitForExistence(timeout: 10), "no closed comment")
        closed.firstMatch.tap()
        let last = app.links.matching(NSPredicate(format: "label CONTAINS 'un seul verbe'")).firstMatch
        closed.firstMatch.tap()
        XCTAssertTrue(last.waitForExistence(timeout: 5), "the second comment did not open")

        app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'informe'")).firstMatch
            .press(forDuration: 1.0)
        let collapse = app.buttons["Collapse all comments"]
        XCTAssertTrue(collapse.waitForExistence(timeout: 5), "the menu does not offer it")
        keep("verse-menu")
        collapse.tap()
        XCTAssertTrue(last.waitForNonExistence(timeout: 5))
        XCTAssertEqual(closed.count, 2)
    }

    func testTheCoverPageOffersPhotosAndFiles() {
        let app = openLeaf()
        let cover = app.buttons["Add cover"]
        XCTAssertTrue(cover.waitForExistence(timeout: 5))
        cover.tap()
        XCTAssertTrue(app.buttons["Photos"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Files"].exists)
        keep("cover-page")
        app.buttons["Files"].tap()
        XCTAssertTrue(app.buttons["Nebula"].waitForNonExistence(timeout: 5), "the cover page stayed")
        XCTAssertTrue(app.buttons["Cancel"].waitForExistence(timeout: 10), "the Files picker did not open")
        keep("files-picker")
    }
}
