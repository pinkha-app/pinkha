import Foundation
import PinkhaFFI
import PinkhaCore

/// `--ui-test-preview-parity`: the opened leaf receives a callout, an empty
/// block and three paragraphs, with the custom layout on and the paragraph
/// spacing read from `PINKHA_UI_TEST_PARAGRAPH_SPACING`. `PreviewParityUITests`
/// then measures the same blocks in the leaf and in the Customize Theme
/// preview. Same family as `--ui-test-data` / `--ui-test-reader-customize`.
enum UITestParitySeed {
    static var isRequested: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-preview-parity")
    }

    static var paragraphSpacing: Double {
        ProcessInfo.processInfo.environment["PINKHA_UI_TEST_PARAGRAPH_SPACING"]
            .flatMap(Double.init) ?? ReaderTypographyOverrides.defaultParagraphSpacing
    }

    static let callout = "Parity callout"
    static let paragraphs = ["Parity one.", "Parity two.", "Parity three."]
}

extension LeafViewModel {
    func seedPreviewParity(paragraphSpacing: Double) {
        guard blocks.isEmpty else { return }
        addBlock(type: .callout, initialSpans: [InlineTextFfi(content: UITestParitySeed.callout, styles: [])])
        addBlock(type: .text)
        for paragraph in UITestParitySeed.paragraphs {
            addBlock(type: .text, initialSpans: [InlineTextFfi(content: paragraph, styles: [])])
        }
        // `addBlock` focuses each new block; the keyboard would move the page.
        autoFocusId = nil
        autoFocusOffset = nil
        var settings = readerSettings
        settings.customLayoutEnabled = true
        settings.paragraphSpacing = paragraphSpacing
        saveReaderSettings(settings)
    }
}
