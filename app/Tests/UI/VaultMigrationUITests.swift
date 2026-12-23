import XCTest

// The conversion of the classic library into files, driven like a user
// (PINKHA-CLOUD § 4). `--ui-test-data` seeds an ephemeral classic library;
// under it the settings convert into an ephemeral vault in the app's
// temporary folder, never into the simulator's Pinkha folder.

final class VaultMigrationUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    func testASeededLibraryConvertsAndOffersTheSwitch() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-settings"]
        app.launch()

        // Settings › Advanced › Library in files, near the bottom of the form.
        let entry = app.buttons["Library in files (beta)"]
        for _ in 0..<8 where !(entry.exists && entry.isHittable) {
            app.swipeUp()
        }
        XCTAssertTrue(entry.waitForExistence(timeout: 8))
        entry.tap()

        let convert = app.buttons["vault-migration-convert"]
        XCTAssertTrue(convert.waitForExistence(timeout: 10))
        let enabled = NSPredicate(format: "isEnabled == true")
        expectation(for: enabled, evaluatedWith: convert)
        waitForExpectations(timeout: 10)
        convert.tap()

        // The confirmation says what stays untouched, then runs.
        let confirm = app.buttons["Convert"]
        XCTAssertTrue(confirm.waitForExistence(timeout: 5))
        confirm.tap()

        XCTAssertTrue(app.buttons["vault-migration-switch"].waitForExistence(timeout: 60),
                      "a clean conversion offers the switch")
        let verdict = NSPredicate(format: "label CONTAINS %@", "Every item reads back identical")
        XCTAssertTrue(app.staticTexts.matching(verdict).firstMatch.exists)

        let report = XCTAttachment(screenshot: app.screenshot())
        report.name = "vault-migration-report"
        report.lifetime = .keepAlways
        add(report)
    }
}
