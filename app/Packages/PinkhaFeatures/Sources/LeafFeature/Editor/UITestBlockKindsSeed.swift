import Foundation
import PinkhaFFI
import PinkhaCore

/// `--ui-test-every-block`: the opened leaf receives one block of every
/// kind, with nested bulleted and numbered lists. Used by the reorder and
/// multi-selection tests, and to look at every row at once. Same family as
/// `--ui-test-data` / `--ui-test-preview-parity`.
enum UITestBlockKindsSeed {
    static var isRequested: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-every-block")
    }

    private static func spans(_ text: String) -> [InlineTextFfi] {
        [InlineTextFfi(content: text, styles: [])]
    }

    private static func block(_ content: BlockContentFfi, _ children: [BlockFfi] = []) -> BlockFfi {
        BlockFfi(id: UUID().uuidString.lowercased(), content: content, children: children)
    }

    private static func bullet(_ text: String, _ children: [BlockFfi] = []) -> BlockFfi {
        block(.bulletedListItem(spans(text)), children)
    }

    private static func number(_ text: String, _ children: [BlockFfi] = []) -> BlockFfi {
        block(.numberedListItem(spans(text)), children)
    }

    /// Lists first: they are what the reorder tests drag.
    static func blocks() -> [BlockFfi] {
        let verse = VersePassageFfi(
            bookTitle: "Sample", bookFrench: nil, unitNumber: 1,
            verses: [PassageVerseFfi(n: 1, runs: [
                .text("A seeded verse.", italic: false, strong: false, tone: .plain),
            ])],
            fingerprint: "seed")
        return [
            bullet("Fruit", [bullet("Apple", [bullet("Granny Smith")]), bullet("Pear")]),
            bullet("Vegetables"),
            number("First step", [number("A detail")]),
            number("Second step"),
            block(.heading(level: 2, text: spans("A heading"))),
            block(.text(spans("A paragraph long enough to wrap onto a second line, so its row is taller than the others."))),
            block(.todo(done: false, text: spans("An open task"))),
            block(.todo(done: true, text: spans("A finished task"))),
            block(.quote(icon: "", text: spans("A quote"))),
            block(.quote(icon: "💡", text: spans("A callout"))),
            block(.divider),
            block(.code(language: "swift", text: "let answer = 42\n\nprint(answer)")),
            block(.heading(level: 4, text: spans("A smaller heading"))),
            block(.heading(level: 5, text: spans("A fifth level"))),
            block(.heading(level: 6, text: spans("A sixth level"))),
            block(.text(spans("Run ") + [InlineTextFfi(content: "cargo test", styles: [.code])] + spans(" first."))),
            block(.verse(reference: "sample/sample-1?v=1", passage: verse)),
            block(.raw(markdown: "| a | b |\n|---|---|\n| 1 | 2 |")),
            block(.text(spans("The last paragraph."))),
        ]
    }
}

extension LeafViewModel {
    func seedEveryBlockKind() async {
        guard blocks.isEmpty else { return }
        do {
            for (index, block) in UITestBlockKindsSeed.blocks().enumerated() {
                let json = String(decoding: try JSONEncoder().encode(block), as: UTF8.self)
                try api.insertBlockTree(leafId: leafId, blockJson: json, parentId: nil, index: UInt32(index))
            }
        } catch { report(error) }
        load()
        if let photo = UITestImageSeed.heicPhoto() { await addImage(photo, afterId: nil) }
        undoMgr.removeAllActions()
    }
}
