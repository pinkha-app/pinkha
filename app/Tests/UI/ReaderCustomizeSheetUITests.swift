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

    /// The library is ephemeral under `--ui-test-data`, the app-wide
    /// rendering is not: it lives in `UserDefaults`, and an « Apply to All
    /// Leaves » of one run would set the next run's theme and size. The
    /// argument domain (`-key value`) shadows the stored values for this
    /// launch only: Original, and no stored default (a string is not the
    /// `Data` the app reads, so it falls back to `LeafReaderSettings()`).
    static let launchArguments = [
        "--ui-test-data", "--ui-test-reader-customize",
        "-pinkha.settings.theme", "original",
        "-pinkha.settings.defaultReaderSettings", "none",
    ]

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    /// Appearance is driven by the simulator (`simctl ui booted appearance`)
    /// rather than a launch argument: the confirm button and the sliders
    /// follow the system appearance, so the real thing is what should be
    /// exercised, and it keeps the flag count in the app at one.
    private func openCustomizeSheet() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = Self.launchArguments
        app.launch()
        openLeaf("Seeded Leaf 1", in: app)
        return app
    }

    /// Taps a seeded row; `--ui-test-reader-customize` then presents the
    /// customize sheet of that leaf on appear.
    private func openLeaf(_ title: String, in app: XCUIApplication) {
        // `firstMatch`: once opened, a leaf also shows in the Recent strip.
        let row = app.staticTexts.byLabel(title).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10), "\(title) never appeared")
        row.tap()
        XCTAssertTrue(app.staticTexts["Customize Theme"].waitForExistence(timeout: 10),
                      "customize sheet did not present for \(title)")
    }

    /// Confirm closes the customize sheet, Close the « Themes & Settings »
    /// one beneath, and the navigation bar's first button goes back to the
    /// Library.
    private func leaveLeaf(in app: XCUIApplication) {
        app.buttons["Confirm"].tap()
        let close = app.buttons["Close"].firstMatch
        XCTAssertTrue(close.waitForExistence(timeout: 5), "no Themes & Settings sheet")
        close.tap()
        let back = app.navigationBars.buttons.element(boundBy: 0)
        XCTAssertTrue(back.waitForExistence(timeout: 5), "no back button")
        back.tap()
    }

    /// Scrolls the controls by about a fifth of their height: a swipe goes
    /// a screen at a time and jumps over a slider it should stop on.
    private func nudgeUp(_ controls: XCUIElement) {
        let from = controls.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.75))
        let to = controls.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.55))
        from.press(forDuration: 0.05, thenDragTo: to)
    }

    private func element(_ id: String, in app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any)[id].firstMatch
    }

    /// The percentage's digits only: « 90 % » in French, « 90% » in English.
    private func textSize(in app: XCUIApplication) -> String {
        element("reader-text-size-value", in: app).label.filter(\.isNumber)
    }

    enum SliderEnd: CGFloat { case smallest = 0, largest = 1 }

    /// Drags the text size slider to one end: 70 % or 160 %. Only the ends
    /// are exact — `adjust(toNormalizedSliderPosition:)` lands a step off
    /// anywhere between on a SwiftUI slider, whose thumb inset is not in
    /// its maths.
    private func setTextSize(_ end: SliderEnd, in app: XCUIApplication) {
        let slider = app.sliders["reader-text-size"]
        XCTAssertTrue(slider.waitForExistence(timeout: 3), "no text size slider")
        slider.adjust(toNormalizedSliderPosition: end.rawValue)
    }

    /// Mean colour of a small square at the preview's top-left corner, where
    /// only the paper shows: the theme's background, measured on screen.
    private func paperColour(of preview: XCUIElement) -> [Double] {
        let image = preview.screenshot().image
        guard let cg = image.cgImage else { return [] }
        let side = 6
        var pixels = [UInt8](repeating: 0, count: side * side * 4)
        let context = CGContext(data: &pixels, width: side, height: side, bitsPerComponent: 8,
                                bytesPerRow: side * 4, space: CGColorSpaceCreateDeviceRGB(),
                                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        // Draw only the corner (4 pt in) into the 6×6 context.
        let scale = image.scale
        context?.draw(cg, in: CGRect(x: -4 * scale, y: -(CGFloat(cg.height) - CGFloat(side) - 4 * scale),
                                     width: CGFloat(cg.width), height: CGFloat(cg.height)))
        var sum = [0.0, 0.0, 0.0]
        for i in stride(from: 0, to: pixels.count, by: 4) {
            for c in 0..<3 { sum[c] += Double(pixels[i + c]) }
        }
        return sum.map { $0 / Double(side * side) }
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
        // The Themes and Text sections sit above it: bring it on screen.
        let spacing = app.sliders["reader-slider-paragraph"]
        let controls = app.descendants(matching: .any)["reader-theme-controls"].firstMatch
        for _ in 0..<12 where !spacing.isHittable { nudgeUp(controls) }
        XCTAssertTrue(spacing.isHittable, "paragraph spacing slider out of reach")
        spacing.adjust(toNormalizedSliderPosition: 0)
        let tight = paragraphs.element(boundBy: 1).frame.minY
        attach(app, named: "customize-paragraph-spacing-min")
        spacing.adjust(toNormalizedSliderPosition: 1)
        let loose = paragraphs.element(boundBy: 1).frame.minY
        attach(app, named: "customize-paragraph-spacing-max")
        XCTAssertGreaterThan(loose - tight, 15,
                             "the paragraph spacing slider did not move the second paragraph")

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

        // A font row is a button named after its font. Not « Original »:
        // the Original theme swatch carries that word too.
        XCTAssertTrue(app.buttons["Athelas"].waitForExistence(timeout: 3),
                      "font list did not expand in place")
        XCTAssertTrue(app.staticTexts["Customize Theme"].exists,
                      "sheet title disappeared — the picker pushed or presented "
                      + "instead of expanding inline")
        attach(app, named: "customize-font-expanded")
    }

    /// The author's request (#510): the size and the theme are changed in
    /// the sheet and seen in its preview; « Apply to All Leaves » then
    /// replaces what another leaf had customized on its own.
    func testSizeAndThemeChangeThePreviewAndApplyToAllReachesAnotherLeaf() {
        let app = XCUIApplication()
        app.launchArguments = Self.launchArguments
        app.launch()

        // Leaf 2 gets its own rendering first: smallest, Tranquille.
        openLeaf("Seeded Leaf 2", in: app)
        setTextSize(.smallest, in: app)
        element("reader-theme-swatch-tranquille", in: app).tap()
        XCTAssertEqual(textSize(in: app), "70")
        leaveLeaf(in: app)

        // Leaf 1: largest and Calme, both visible in the pinned preview.
        openLeaf("Seeded Leaf 1", in: app)
        let preview = element("reader-theme-preview", in: app)
        XCTAssertTrue(preview.waitForExistence(timeout: 3))
        let firstParagraph = preview.textViews.element(boundBy: 0)
        let heightBefore = firstParagraph.frame.height
        XCTAssertEqual(textSize(in: app), "100")
        setTextSize(.largest, in: app)
        XCTAssertEqual(textSize(in: app), "160")
        XCTAssertGreaterThan(firstParagraph.frame.height, heightBefore + 2,
                             "the text size did not reach the preview")
        attach(app, named: "customize-size-160")

        let paperBefore = paperColour(of: preview)
        let calme = element("reader-theme-swatch-calme", in: app)
        calme.tap()
        XCTAssertTrue(calme.isSelected, "the Calme swatch is not selected")
        let paperAfter = paperColour(of: preview)
        let moved = zip(paperBefore, paperAfter).map { abs($0 - $1) }.max() ?? 0
        XCTAssertGreaterThan(moved, 8, "the preview's paper did not change with the theme")
        attach(app, named: "customize-theme-calme")

        // Apply to all, behind its confirmation.
        let controls = element("reader-theme-controls", in: app)
        let apply = element("reader-apply-to-all", in: app)
        for _ in 0..<8 where !(apply.exists && apply.isHittable) {
            controls.swipeUp()
        }
        XCTAssertTrue(apply.isHittable, "could not reach Apply to All Leaves")
        apply.tap()
        let confirm = app.buttons["Apply to All"]
        XCTAssertTrue(confirm.waitForExistence(timeout: 5), "no confirmation")
        attach(app, named: "customize-apply-confirmation")
        confirm.tap()
        // Waited for, not read at once: the footer changes once the dialog
        // has gone, and a read right after the tap still saw the old text.
        let footer = element("reader-apply-to-all-footer", in: app)
        let counted = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "label BEGINSWITH '2 '"), object: footer)
        XCTAssertEqual(XCTWaiter().wait(for: [counted], timeout: 5), .completed,
                       "both customized leaves should have been reset: \(footer.label)")
        leaveLeaf(in: app)

        // Leaf 2 lost its own rendering: it shows the applied one.
        openLeaf("Seeded Leaf 2", in: app)
        XCTAssertEqual(textSize(in: app), "160", "leaf 2 kept its own size")
        XCTAssertTrue(element("reader-theme-swatch-calme", in: app).isSelected,
                      "leaf 2 kept its own theme")
        attach(app, named: "customize-other-leaf-follows")
    }

    /// #512: Settings → Rendering lands directly on the Customize Theme
    /// sheet — no intermediate screen. With no leaf, its preview shows the
    /// sample passage and moves with the size; the size set there is the
    /// default a leaf without its own rendering then opens with.
    func testSettingsRenderingOpensTheSheetOnTheDefault() {
        let app = XCUIApplication()
        // `--ui-test-settings` opens Settings at launch; the leaf opened at
        // the end still presents its customize sheet on appear.
        app.launchArguments = Self.launchArguments + ["--ui-test-settings"]
        app.launch()

        let row = app.buttons["settings-rendering"]
        XCTAssertTrue(row.waitForExistence(timeout: 10), "no Rendering row in Settings")
        for _ in 0..<4 where !row.isHittable { app.swipeUp() }
        row.tap()

        let preview = element("reader-theme-preview", in: app)
        XCTAssertTrue(preview.waitForExistence(timeout: 5), "Rendering did not open the sheet")
        XCTAssertTrue(preview.isHittable, "the preview is not visible")
        XCTAssertTrue(element("reader-scope-reach", in: app).exists,
                      "the sheet does not say it sets the default for every leaf")
        XCTAssertFalse(app.staticTexts["Customize Theme"].exists,
                       "the sheet opened from Settings carries a leaf's title")
        let firstParagraph = preview.textViews.element(boundBy: 0)
        XCTAssertTrue((firstParagraph.value as? String)?.hasPrefix("On the day") ?? false,
                      "with no leaf, the preview shows the sample passage")
        attach(app, named: "settings-rendering-sheet")

        let slider = app.sliders["reader-text-size"]
        let controls = element("reader-theme-controls", in: app)
        for _ in 0..<6 where !slider.isHittable { nudgeUp(controls) }
        XCTAssertEqual(textSize(in: app), "100")
        let heightBefore = firstParagraph.frame.height
        setTextSize(.largest, in: app)
        XCTAssertEqual(textSize(in: app), "160")
        XCTAssertGreaterThan(firstParagraph.frame.height, heightBefore + 2,
                             "the text size did not reach the preview")
        XCTAssertTrue(preview.isHittable, "the preview left the screen")
        attach(app, named: "settings-rendering-size-160")

        // Confirm goes back to Settings itself, not to an intermediate screen.
        app.buttons["Confirm"].tap()
        XCTAssertTrue(row.waitForExistence(timeout: 5), "Confirm did not go back to Settings")
        app.buttons["Done"].tap()

        // A leaf without its own rendering opens on the new default.
        openLeaf("Seeded Leaf 1", in: app)
        XCTAssertEqual(textSize(in: app), "160", "the leaf did not follow the default")
        attach(app, named: "settings-rendering-leaf-follows")
    }
}
