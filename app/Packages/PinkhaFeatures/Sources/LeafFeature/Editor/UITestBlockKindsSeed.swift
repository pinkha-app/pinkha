import Foundation
import PinkhaFFI
import PinkhaCore
import UIKit

/// `--ui-test-every-block`: the opened leaf receives one block of every
/// kind, with nested bulleted and numbered lists. Used by the reorder and
/// multi-selection tests, and to look at every row at once. Same family as
/// `--ui-test-data` / `--ui-test-preview-parity`.
enum UITestBlockKindsSeed {
    static var isRequested: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-every-block")
            || isMarkdownRequested || areQuotesRequested || areFormulasRequested || areDiagramsRequested || areAsidesRequested
            || arePlacesRequested
    }
    private static var areQuotesRequested: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-quotes")
    }
    private static var areAsidesRequested: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-asides")
    }
    static var arePlacesRequested: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-places")
    }
    private static var areDiagramsRequested: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-diagrams")
    }
    private static var areFormulasRequested: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-formulas")
    }
    /// `--ui-test-markdown`: what Markdown adds, on its own. The other seed
    /// keeps its length, which the drag tests measure against the screen.
    private static var isMarkdownRequested: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-markdown")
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

    private static func plants() -> TableFfi {
        var table = TableFfi.blank(columns: 4, rows: 3)
        for (row, cells) in [["Plant", "Height", "Light", "Notes"],
                             ["Basil", "40 cm", "Full sun", "Pinch the flowers to keep the leaves coming"],
                             ["Mint", "60 cm", "Shade", "Spreads"]].enumerated() {
            for (column, text) in cells.enumerated() { table[row, column] = spans(text) }
        }
        return table
    }

    private static func markdownBlocks() -> [BlockFfi] {
        [block(.table(plants()))] + (1...6).map { block(.heading(level: $0, text: spans("Heading \($0)"))) } + [
            block(.text(spans("Run ") + [InlineTextFfi(content: "cargo test", styles: [.code])] + spans(" first."))),
            block(.code(language: "swift", text: "let answer = 42\n\nprint(answer)")),
        ]
    }

    /// `--ui-test-formulas`: in a text, in a table, alone, too wide for the
    /// page, and one nothing can draw.
    private static func formulaBlocks() -> [BlockFfi] {
        func formula(_ tex: String) -> InlineTextFfi { InlineTextFfi(content: tex, styles: [.math]) }
        var table = TableFfi.blank(columns: 2, rows: 2)
        table[0, 0] = spans("Name"); table[0, 1] = spans("Value")
        table[1, 0] = spans("Circle"); table[1, 1] = spans("Area ") + [formula("\\pi r^2")]
        return [
            block(.text(spans("The energy ") + [formula("E = mc^2")] + spans(" costs $5 or $10 a day, for a speed of ")
                        + [formula("\\frac{d}{t}")] + spans(" at most."))),
            block(.math(tex: "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}")),
            block(.table(table)),
            block(.math(tex: "\\sum_{i=1}^{n} i = 1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9 + \\cdots + n = \\frac{n(n+1)}{2}")),
            block(.text(spans("Not drawn: ") + [formula("\\ce{H2O}")])),
            block(.math(tex: "\\frac{1}{")),
            block(.text(spans("The last paragraph."))),
        ]
    }

    /// `--ui-test-diagrams`: one with a colour of its own, one wider than the
    /// page, one that is not a diagram.
    private static func diagramBlocks() -> [BlockFfi] {
        func diagram(_ source: String) -> BlockFfi { block(.code(language: "mermaid", text: source)) }
        return [
            diagram("flowchart TD\n A[Start] --> B{Good?}\n B -->|Yes| C[Keep]\n B -->|No| A\n style C fill:#ffff99"),
            block(.text(spans("Between two diagrams."))),
            diagram("sequenceDiagram\n Alice->>John: Hello John, how are you?\n John-->>Mary: She asks how I am\n Mary-->>Alice: He is well"),
            diagram("flowchart TD\n A -->"),
            block(.text(spans("The last paragraph."))),
        ]
    }

    /// `--ui-test-asides`: comments, a note in a text, and every state of a
    /// task.
    private static func asideBlocks() -> [BlockFfi] {
        func run(_ text: String, _ styles: InlineStyleFfi...) -> [InlineTextFfi] {
            [InlineTextFfi(content: text, styles: styles)]
        }
        func task(_ mark: String?, done: Bool = false, _ text: String) -> BlockFfi {
            BlockFfi(id: UUID().uuidString.lowercased(), content: .todo(done: done, text: spans(text)), taskMark: mark)
        }
        var table = TableFfi.blank(columns: 2, rows: 1)
        table[0, 0] = spans("Cell ") + run("hidden", .comment)
        table[0, 1] = spans("Cell") + run("a note", .note)
        return [
            block(.text(spans("The roses bloom in June") + run("not before the 10th", .note)
                        + spans(". ") + run("check the date", .comment) + spans(" Then they rest, with ")
                        + run("code", .code) + spans(" beside."))),
            block(.comment(text: "To rewrite before sending.\n\nAsk Alice.")),
            task(nil, "Water"), task("/", "Prune"), task(nil, done: true, "Weed"),
            task("-", done: true, "Mow"), task("?", "Compost"),
            block(.table(table)),
            block(.text(spans("The last paragraph."))),
        ]
    }

    /// The other leaf of `--ui-test-places`.
    static func breadBlocks() -> [BlockFfi] {
        (1...12).map { block(.text(spans("Before the dough, line \($0)."))) } + [
            block(.heading(level: 2, text: spans("The dough"))),
            block(.text(spans("Flour, water, salt."))),
            bullet("Knead for ten minutes", [bullet("by hand")]),
            block(.heading(level: 2, text: spans("The oven"))),
            block(.text(spans("Very hot."))),
        ]
    }

    /// `--ui-test-places`: a passage of another leaf, one of this leaf, one
    /// that is gone, a link to a heading, and a PDF.
    static func placeBlocks(bread: String, pdf: String) -> [BlockFfi] {
        let dough = "pinkha://leaf/\(bread)#The%20dough"
        return [
            block(.text(spans("See ") + [InlineTextFfi(content: "Bread > The dough", styles: [.link(dough)])])),
            block(.embed(url: dough)),
            block(.pdf(PDFFfi(file: pdf, page: 2, height: 260))),
            block(.embed(url: "pinkha://leaf/\(bread)#Gone")),
            block(.heading(level: 2, text: spans("Shopping list"))),
            block(.text(spans("Yeast."))),
            block(.heading(level: 2, text: spans("Again"))),
            block(.embed(url: "#Shopping%20list")),
        ]
    }

    static func writePDF() throws -> String {
        let source = FileManager.default.temporaryDirectory.appendingPathComponent("Seeded report.pdf")
        let page = CGRect(x: 0, y: 0, width: 420, height: 595)
        try UIGraphicsPDFRenderer(bounds: page).writePDF(to: source) { context in
            for number in 1...3 {
                context.beginPage()
                ("Page \(number)" as NSString).draw(at: CGPoint(x: 40, y: 40), withAttributes: [
                    .font: UIFont.boldSystemFont(ofSize: 40), .foregroundColor: UIColor.black])
                UIColor.systemBlue.setFill()
                context.fill(CGRect(x: 40, y: 120, width: 200, height: 60))
            }
        }
        return try ImageStorage.savePDF(from: source)
    }

    /// `--ui-test-quotes`: a quote holding a list, a heading and a quote, and
    /// a list that starts at 5.
    private static func quoteBlocks() -> [BlockFfi] {
        let five = BlockFfi(id: UUID().uuidString.lowercased(),
                            content: .numberedListItem(spans("Fifth step")), listStart: 5)
        return [
            block(.quote(icon: "", text: spans("What the gardener said:")), [
                bullet("Water in the evening", [bullet("never at noon")]),
                block(.heading(level: 3, text: spans("In winter"))),
                block(.quote(icon: "", text: spans("Nothing at all."))),
            ]),
            five,
            number("Sixth step"),
        ]
    }

    /// Lists first: they are what the reorder tests drag.
    static func blocks() -> [BlockFfi] {
        if isMarkdownRequested { return markdownBlocks() }
        if areQuotesRequested { return quoteBlocks() }
        if areFormulasRequested { return formulaBlocks() }
        if areAsidesRequested { return asideBlocks() }
        if areDiagramsRequested { return diagramBlocks() }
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
            block(.code(language: "swift", text: "let answer = 42")),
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
            var seeded = UITestBlockKindsSeed.blocks()
            if UITestBlockKindsSeed.arePlacesRequested {
                let bread = try api.createLeaf(title: "Bread")
                try insert(UITestBlockKindsSeed.breadBlocks(), in: bread)
                seeded = UITestBlockKindsSeed.placeBlocks(bread: bread, pdf: try UITestBlockKindsSeed.writePDF())
            }
            try insert(seeded, in: leafId)
        } catch { report(error) }
        load()
        if let photo = UITestImageSeed.heicPhoto() { await addImage(photo, afterId: nil) }
        undoMgr.removeAllActions()
    }

    private func insert(_ blocks: [BlockFfi], in leaf: String) throws {
        for (index, block) in blocks.enumerated() {
            let json = String(decoding: try JSONEncoder().encode(block), as: UTF8.self)
            try api.insertBlockTree(leafId: leaf, blockJson: json, parentId: nil, index: UInt32(index))
        }
    }
}
