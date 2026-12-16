import XCTest

// Long-press a people emoji in the icon picker, choose a skin tone, and the
// leaf wears that toned emoji; the picker then shows the emoji in that tone.

final class SkinToneUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func openSeededLeaf() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data"]
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 8))
        row.tap()
        XCTAssertTrue(app.staticTexts.byLabel("New block").waitForExistence(timeout: 8))
        return app
    }

    private func openIconPicker(_ app: XCUIApplication, menu: String) {
        let iconMenu = app.buttons.byLabel(menu)
        XCTAssertTrue(iconMenu.waitForExistence(timeout: 5), "\(menu) menu")
        iconMenu.tap()
        let all = app.buttons.byLabel("All emojis")
        XCTAssertTrue(all.waitForExistence(timeout: 3))
        all.tap()
        XCTAssertTrue(app.navigationBars["Icon"].waitForExistence(timeout: 5))
    }

    /// Scrolls the lazy grid until the cell is materialised and on screen.
    private func catalogueCell(_ app: XCUIApplication, base: String) -> XCUIElement {
        let cell = app.buttons["icon-cell-\(base)"]
        for _ in 0..<15 where !(cell.exists && cell.isHittable) {
            app.scrollViews.firstMatch.swipeUp(velocity: .slow)
        }
        XCTAssertTrue(cell.exists && cell.isHittable, "\(base) never came into view")
        return cell
    }

    func testLongPressPicksASkinToneAndRemembersIt() {
        let app = openSeededLeaf()
        openIconPicker(app, menu: "Add icon")

        catalogueCell(app, base: "👋").press(forDuration: 0.8)
        let medium = app.buttons["skin-tone-3"]
        XCTAssertTrue(medium.waitForExistence(timeout: 3), "the tone palette opens")
        XCTAssertEqual(medium.label, "Medium skin tone", "VoiceOver names the tone")
        XCTAssertTrue(app.buttons["skin-tone-default"].exists, "yellow is offered too")
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = "skin-tone-palette"
        shot.lifetime = .keepAlways
        add(shot)
        medium.tap()

        let icon = app.descendants(matching: .any)["leaf-icon"]
        XCTAssertTrue(icon.waitForExistence(timeout: 5), "the sheet closed on the leaf")
        XCTAssertEqual(icon.value as? String, "👋🏽")

        openIconPicker(app, menu: "Change icon")
        let remembered = catalogueCell(app, base: "👋")
        XCTAssertEqual(remembered.label, "👋🏽", "the grid shows the last tone chosen")
        remembered.tap()
        XCTAssertTrue(icon.waitForExistence(timeout: 5))
        XCTAssertEqual(icon.value as? String, "👋🏽", "a short tap picks what the grid shows")
    }
}
