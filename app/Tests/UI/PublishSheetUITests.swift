import XCTest

// The Publish sheet sits behind the leaf's UIKit overflow menu, which UI
// tests cannot drive reliably (see ReaderCustomizeSheetUITests):
// `--ui-test-publish-sheet` presents it once the leaf is open, and
// `--ui-test-published` marks the leaf as published in an in-memory
// Keychain. No server is involved: a UI-test build has no API address, and
// the simulator has no App Attest.
//
// Run the suite once with the simulator in dark mode
// (`xcrun simctl ui <udid> appearance dark`) to capture the dark rendering.

final class PublishSheetUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func openSheet(published: Bool) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-publish-sheet"]
            + (published ? ["--ui-test-published"] : [])
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 10), "seeded leaf never appeared")
        row.tap()
        return app
    }

    private func attach(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testAnUnpublishedLeafExplainsAndSaysPublishingIsUnavailable() {
        let app = openSheet(published: false)
        XCTAssertTrue(app.navigationBars["Publish to the web"].waitForExistence(timeout: 10),
                      "publish sheet did not present")
        XCTAssertTrue(app.staticTexts["The page will be public to anyone with the link."].exists)
        XCTAssertTrue(app.descendants(matching: .any)["publish-unavailable"].exists,
                      "the sheet must say why it cannot publish here")
        XCTAssertFalse(app.buttons["publish-primary"].isEnabled,
                       "Publish must be disabled where publishing is unavailable")
        attach("publish-sheet-unpublished")
    }

    func testAPublishedLeafShowsItsLinkAndTheIndicator() {
        let app = openSheet(published: true)
        let url = app.descendants(matching: .any)["publish-url"]
        XCTAssertTrue(url.waitForExistence(timeout: 10), "published state did not show")
        XCTAssertTrue(app.buttons["publish-copy"].exists)
        XCTAssertTrue(app.buttons["publish-open"].exists)
        // At the `.medium` detent, without any scrolling, Unpublish is on
        // screen and inside the window (coordinator's point 6).
        let unpublish = app.buttons["publish-unpublish"]
        XCTAssertTrue(unpublish.exists)
        XCTAssertTrue(unpublish.isHittable, "Unpublish must be visible without scrolling")
        XCTAssertLessThanOrEqual(unpublish.frame.maxY, app.windows.firstMatch.frame.maxY)
        XCTAssertFalse(app.switches["publish-subpages"].exists,
                       "a leaf without sub-pages is not offered to publish them")
        attach("publish-sheet-published")

        app.buttons["Done"].tap()
        XCTAssertTrue(app.buttons["published-indicator"].waitForExistence(timeout: 5),
                      "a published leaf shows its indicator")
        attach("published-indicator")
    }
}
