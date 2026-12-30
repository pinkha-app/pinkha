import XCTest

// A picture another device shared reaches this one late, as iCloud downloads
// it (#659). `--ui-test-vault-late-picture` opens a throwaway vault whose
// leaf names a picture still a placeholder; the real file lands a few
// seconds later. The leaf says it waits, then shows the picture by itself.

final class VaultLatePictureUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    func testALatePictureShowsUpWithoutReopeningTheLeaf() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-vault-late-picture", "-pinkha.settings.appearance", "dark"]
        app.launch()

        let row = app.staticTexts.byLabel("Late picture")
        XCTAssertTrue(row.waitForExistence(timeout: 20), "the vault's leaf never appeared")
        row.tap()

        let waiting = app.descendants(matching: .any)["image-waiting"]
        XCTAssertTrue(waiting.waitForExistence(timeout: 10),
                      "while iCloud downloads, the row says so instead of « not found »")
        keep("late-picture-waiting")

        let picture = app.images.matching(NSPredicate(format: "identifier BEGINSWITH 'image-block-'")).firstMatch
        XCTAssertTrue(picture.waitForExistence(timeout: 45), "the picture never arrived")
        XCTAssertFalse(waiting.exists)
        keep("late-picture-arrived")
    }

    private func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }
}
