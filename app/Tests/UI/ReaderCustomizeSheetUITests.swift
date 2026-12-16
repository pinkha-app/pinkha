import XCTest

// Reaches the customize-theme sheet and captures it.
//
// The sheet sits behind the leaf's overflow menu, which is a UIKit
// `UIMenu` — ImportUITests already documents that nested overflow menus
// are not reliably automatable on the simulator. So the menu hop is
// replaced by `--ui-test-reader-customize`, which presents the sheet on
// appear; everything before it (tapping a seeded row) is an ordinary,
// reliable list tap.
//
// Without this path the sheet is unreachable by any automated check,
// and its parity with Apple Books could only ever be asserted from
// memory. The attachments let the rendering be compared against the
// reference captures in utilities/docs/books-reference/.

final class ReaderCustomizeSheetUITests: XCTestCase {

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    /// Appearance is driven by the simulator (`simctl ui booted appearance`)
    /// rather than a launch argument: the confirm button and the sliders
    /// follow the system appearance, so the real thing is what should be
    /// exercised, and it keeps the flag count in the app at one.
    private func openCustomizeSheet() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-reader-customize"]
        app.launch()

        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 10), "seeded leaf never appeared")
        row.tap()
        return app
    }

    private func attach(_ app: XCUIApplication, named name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    /// The title is the cheapest proof the sheet is actually presented
    /// rather than the screenshot having caught the editor.
    func testCustomizeSheetIsReachableAndRenders() {
        let app = openCustomizeSheet()
        XCTAssertTrue(app.staticTexts["Customize Theme"].waitForExistence(timeout: 10),
                      "customize sheet did not present")
        // A visible title alone did not catch the regression: the preview
        // widened the sheet while its centered title stayed on screen.
        for control in [app.buttons["Close"], app.buttons["Confirm"],
                        app.buttons["reader-font-picker"],
                        app.switches["Bold"], app.switches["Customize"]] {
            XCTAssertTrue(control.isHittable, "control is offscreen: \(control)")
            XCTAssertGreaterThanOrEqual(control.frame.minX, app.frame.minX)
            XCTAssertLessThanOrEqual(control.frame.maxX, app.frame.maxX)
        }
        attach(app, named: "customize-sheet")
    }

    /// §12.6: the "Customize" switch is what gates the four sliders.
    /// They live in the same card as the switch, below it — so flipping
    /// it must reveal them without any other navigation.
    func testCustomizeSwitchRevealsTheSliders() {
        let app = openCustomizeSheet()
        XCTAssertTrue(app.staticTexts["Customize Theme"].waitForExistence(timeout: 10))

        XCTAssertFalse(app.staticTexts["LINE SPACING"].exists,
                       "sliders were visible before the switch was turned on")
        app.switches["Customize"].tap()

        XCTAssertTrue(app.staticTexts["LINE SPACING"].waitForExistence(timeout: 3),
                      "the Customize switch did not reveal the sliders")
        for label in ["CHARACTER SPACING", "WORD SPACING", "MARGINS"] {
            XCTAssertTrue(app.staticTexts[label].exists, "missing slider: \(label)")
        }
        attach(app, named: "customize-sliders-on")
    }

    /// The preview is pinned above the controls: scrolling them to the very
    /// bottom must leave it where it was, on screen and hittable. Inside the
    /// scroll view it vanished while the slider that changes it was moving.
    func testPreviewStaysVisibleWhileTheControlsScroll() {
        let app = openCustomizeSheet()
        XCTAssertTrue(app.staticTexts["Customize Theme"].waitForExistence(timeout: 10))
        // The sliders make the controls long enough to scroll.
        app.switches["Customize"].tap()
        XCTAssertTrue(app.staticTexts["PARAGRAPH SPACING"].waitForExistence(timeout: 3))

        let preview = app.descendants(matching: .any)["reader-theme-preview"].firstMatch
        XCTAssertTrue(preview.waitForExistence(timeout: 3), "no preview")
        XCTAssertTrue(preview.isHittable, "preview not visible before scrolling")
        let before = preview.frame

        // PARAGRAPH SPACING is the second slider. Its two ends must move the
        // preview's second paragraph: the preview has two, and the gap is the
        // reader's.
        let paragraphs = preview.textViews
        XCTAssertGreaterThanOrEqual(paragraphs.count, 2, "the preview needs two paragraphs")
        let spacing = app.sliders.element(boundBy: 1)
        spacing.adjust(toNormalizedSliderPosition: 0)
        let tight = paragraphs.element(boundBy: 1).frame.minY
        attach(app, named: "customize-paragraph-spacing-min")
        spacing.adjust(toNormalizedSliderPosition: 1)
        let loose = paragraphs.element(boundBy: 1).frame.minY
        attach(app, named: "customize-paragraph-spacing-max")
        XCTAssertGreaterThan(loose - tight, 15,
                             "the paragraph spacing slider did not move the second paragraph")

        let controls = app.descendants(matching: .any)["reader-theme-controls"].firstMatch
        let reset = app.buttons["Reset Theme"]
        for _ in 0..<6 where !(reset.exists && reset.isHittable) {
            controls.swipeUp()
        }
        XCTAssertTrue(reset.isHittable, "could not scroll the controls to the bottom")

        XCTAssertTrue(preview.isHittable, "the preview scrolled away with the controls")
        XCTAssertEqual(preview.frame.minY, before.minY, accuracy: 1,
                       "the preview moved while the controls scrolled")
        XCTAssertTrue(app.frame.contains(preview.frame), "the preview left the screen")
        attach(app, named: "customize-controls-scrolled")
    }

    /// Books expands the font list inside the same card instead of
    /// pushing a screen or presenting a sheet. Tapping "Font" must
    /// therefore reveal font names while the sheet's own title stays on
    /// screen — a pushed screen would take the title away.
    func testFontPickerExpandsInPlace() {
        let app = openCustomizeSheet()
        XCTAssertTrue(app.staticTexts["Customize Theme"].waitForExistence(timeout: 10))

        app.buttons["reader-font-picker"].tap()

        XCTAssertTrue(app.staticTexts["Original"].waitForExistence(timeout: 3),
                      "font list did not expand in place")
        XCTAssertTrue(app.staticTexts["Customize Theme"].exists,
                      "sheet title disappeared — the picker pushed or presented "
                      + "instead of expanding inline")
        attach(app, named: "customize-font-expanded")
    }
}
