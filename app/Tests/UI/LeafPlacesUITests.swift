import XCTest

/// Passages of other leaves, links to a heading, and PDFs. Screenshots follow
/// the simulator (`simctl ui <udid> appearance dark`).
final class LeafPlacesUITests: XCTestCase {
    private let app = XCUIApplication()

    override func setUpWithError() throws {
        continueAfterFailure = false
        app.launchArguments = ["--ui-test-data", "--ui-test-places"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        row.tap()
    }

    private func attach(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testAPassageIsShownAndOpensWhereItIs() {
        let passages = app.buttons.matching(identifier: "leaf-section")
        XCTAssertTrue(passages.firstMatch.waitForExistence(timeout: 10))
        let label = passages.firstMatch.label
        XCTAssertTrue(label.hasPrefix("Bread") && label.contains("Knead for ten minutes"), label)
        XCTAssertFalse(label.contains("Very hot"), "it ends at the next heading")
        attach("places")
        passages.firstMatch.tap()
        let heading = app.textViews.matching(NSPredicate(format: "value == 'The dough'")).firstMatch
        XCTAssertTrue(heading.waitForExistence(timeout: 5))
        XCTAssertTrue(heading.isHittable, "the leaf opens at the passage")
        attach("places-opened")
    }

    func testAPDFIsReadFullScreen() {
        let pdf = app.buttons["pdf-block"]
        XCTAssertTrue(pdf.waitForExistence(timeout: 10))
        XCTAssertEqual(pdf.label, "PDF, Seeded report")
        let shown = NSPredicate(format: "value == 'Page 2 of 3'")
        XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: shown, object: pdf)], timeout: 5),
                       .completed)
        pdf.tap()
        let close = app.buttons["Close"]
        XCTAssertTrue(close.waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1)
        attach("pdf-reader")
        close.tap()
        XCTAssertTrue(pdf.waitForExistence(timeout: 5))
        app.swipeUp()
        attach("places-end")
    }
}
