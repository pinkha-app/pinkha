import XCTest

// The Customize Theme preview must lay the leaf out exactly as the leaf does.
//
// The author compared the two at the same settings and found a callout drawn
// as a plain paragraph and a paragraph gap a third of the leaf's. This test
// renders the same leaf — a callout, an empty block, three paragraphs — once
// in the leaf and once in the preview, in the real app, and compares the
// distance between consecutive blocks and the callout's inset.
//
// Two launches, because the sheet covers the leaf: the first measures the
// leaf, the second opens the sheet on appear (`--ui-test-reader-customize`)
// and measures the preview. The seeded content and settings are identical.

final class PreviewParityUITests: XCTestCase {

    private let blocks = ["Parity callout", "Parity one.", "Parity two.", "Parity three."]

    override func setUpWithError() throws {
        continueAfterFailure = true
    }

    private func launch(spacing: Double, sheet: Bool) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test-data", "--ui-test-preview-parity"]
            + (sheet ? ["--ui-test-reader-customize"] : [])
        app.launchEnvironment["PINKHA_UI_TEST_PARAGRAPH_SPACING"] = String(spacing)
        app.launch()
        let row = app.staticTexts.byLabel("Seeded Leaf 1")
        XCTAssertTrue(row.waitForExistence(timeout: 10), "seeded leaf never appeared")
        row.tap()
        return app
    }

    private func text(_ needle: String, in container: XCUIElement) -> XCUIElement {
        container.textViews.matching(NSPredicate(format: "value CONTAINS %@", needle)).firstMatch
    }

    /// Frames of the four text blocks, in screen points, keyed by text.
    private func frames(in container: XCUIElement) -> [String: CGRect] {
        var result: [String: CGRect] = [:]
        for needle in blocks {
            let element = text(needle, in: container)
            if element.exists { result[needle] = element.frame }
        }
        return result
    }

    private func attach(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    private func checkParity(spacing: Double) {
        // The leaf.
        let leafApp = launch(spacing: spacing, sheet: false)
        XCTAssertTrue(text("Parity three.", in: leafApp).waitForExistence(timeout: 10), "leaf not seeded")
        sleep(1)
        let leaf = frames(in: leafApp)
        let leafLeft = leafApp.frame.minX
        attach("parity-leaf-\(spacing)")
        leafApp.terminate()

        // The preview, same leaf, same settings.
        let sheetApp = launch(spacing: spacing, sheet: true)
        let preview = sheetApp.descendants(matching: .any)["reader-theme-preview"].firstMatch
        XCTAssertTrue(preview.waitForExistence(timeout: 10), "no preview")
        XCTAssertTrue(text("Parity callout", in: preview).waitForExistence(timeout: 10),
                      "the preview does not show the leaf's blocks")
        sleep(1)
        var shown = frames(in: preview)
        attach("parity-preview-\(spacing)")
        // The preview is bounded: scroll it to bring the later blocks in,
        // and keep each block's distance to the previous one.
        var distances: [String: CGFloat] = [:]
        func collect(_ f: [String: CGRect]) {
            for (previous, next) in zip(blocks, blocks.dropFirst()) {
                if let a = f[previous], let b = f[next], distances[next] == nil {
                    distances[next] = b.minY - a.minY
                }
            }
        }
        collect(shown)
        // Short drags, no fling: each one moves the list by a known amount.
        for _ in 0..<4 where distances.count < blocks.count - 1 {
            let from = preview.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.85))
            let to = preview.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45))
            from.press(forDuration: 0.1, thenDragTo: to, withVelocity: .slow,
                       thenHoldForDuration: 0.3)
            sleep(1)
            shown = frames(in: preview)
            collect(shown)
        }
        attach("parity-preview-scrolled-\(spacing)")
        let seen = shown.map { "\($0.key)@\(Int($0.value.minY))" }.sorted().joined(separator: ", ")
        let previewTexts = preview.textViews.allElementsBoundByIndex.map { "\($0.value ?? "")" }

        for (previous, next) in zip(blocks, blocks.dropFirst()) {
            guard let a = leaf[previous], let b = leaf[next] else {
                XCTFail("leaf is missing \(previous) or \(next)"); continue
            }
            guard let previewDistance = distances[next] else {
                XCTFail("preview is missing \(previous) → \(next); last seen: \(seen); texts: \(previewTexts)")
                continue
            }
            print("PARITY spacing \(spacing): \(previous) → \(next): leaf \(b.minY - a.minY) pt, preview \(previewDistance) pt")
            XCTAssertEqual(previewDistance, b.minY - a.minY, accuracy: 1,
                           "\(previous) → \(next) at paragraph spacing \(spacing)")
        }

        // The callout's text sits at the same inset from the page's edge.
        let calloutInPreview = text("Parity callout", in: preview)
        if let leafCallout = leaf["Parity callout"], calloutInPreview.exists {
            XCTAssertEqual(calloutInPreview.frame.minX - preview.frame.minX,
                           leafCallout.minX - leafLeft, accuracy: 1,
                           "callout inset at paragraph spacing \(spacing)")
            XCTAssertEqual(calloutInPreview.frame.width, leafCallout.width, accuracy: 1)
        }
        sheetApp.terminate()
    }

    func testPreviewMatchesTheLeafAtNoParagraphSpacing() { checkParity(spacing: 0) }
    func testPreviewMatchesTheLeafAtTheDefaultParagraphSpacing() { checkParity(spacing: 0.6) }
    func testPreviewMatchesTheLeafAtTheWidestParagraphSpacing() { checkParity(spacing: 1.5) }
}
