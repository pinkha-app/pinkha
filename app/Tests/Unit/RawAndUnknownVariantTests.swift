import Testing
import UIKit
import PinkhaFFI
import PinkhaRichText
@testable import Pinkha

/// Parses JSON into Foundation objects so two encodings compare as values:
/// key order and `\/` escaping do not matter to serde, content does.
private func jsonObject(_ data: Data) throws -> NSObject {
    try #require(JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]) as? NSObject)
}

private func roundTrip<T: Codable>(_ type: T.Type, _ json: String) throws -> (T, Data) {
    let decoded = try JSONDecoder().decode(T.self, from: Data(json.utf8))
    return (decoded, try JSONEncoder().encode(decoded))
}

/// Markdown that must come back byte for byte: CRLF, tab, trailing spaces,
/// backslashes, quotes, slashes, non-Latin scripts and an emoji.
private let trickyMarkdown = "> [!warning] Titre\r\n> corps\t\\*pas d'italique\\*  \n| a | \"b\" |\n|---|---|\nhttps://x.y/z בְּרֵאשִׁית 🌿"

@Suite("Raw block and raw style — the Rust serde shape")
struct RawVariantCodableTests {

    @Test func rawBlockDecodesFromRustShape() throws {
        let json = try String(decoding: JSONEncoder().encode(["Raw": ["markdown": trickyMarkdown]]), as: UTF8.self)
        let decoded = try JSONDecoder().decode(BlockContentFfi.self, from: Data(json.utf8))
        #expect(decoded == .raw(markdown: trickyMarkdown))
    }

    @Test func rawBlockRoundTripsExactly() throws {
        let original = BlockContentFfi.raw(markdown: trickyMarkdown)
        let data = try JSONEncoder().encode(original)
        #expect(try jsonObject(data) == jsonObject(JSONEncoder().encode(["Raw": ["markdown": trickyMarkdown]])))
        let back = try JSONDecoder().decode(BlockContentFfi.self, from: data)
        guard case .raw(let markdown) = back else { Issue.record("expected .raw, got \(back)"); return }
        #expect(Array(markdown.utf8) == Array(trickyMarkdown.utf8), "byte for byte")
    }

    @Test func rawBlockHelpers() {
        let block = BlockContentFfi.raw(markdown: "$$x^2$$")
        #expect(block.plainText == "$$x^2$$", "searchable as its source")
        #expect(block.spansOrEmpty.isEmpty)
        #expect(block.withSpans([InlineTextFfi(content: "edit", styles: [])]) == block, "never rewritten")
        #expect(block.withText("edit") == block)
        #expect(block.isPreservedVerbatim)
        #expect(!BlockContentFfi.text([]).isPreservedVerbatim)
    }

    @Test func rawStyleIsABareString() throws {
        let (decoded, data) = try roundTrip(InlineTextFfi.self, ##"{"content":"#projet","styles":["Raw"]}"##)
        #expect(decoded.styles == [.raw])
        #expect(try jsonObject(data) == jsonObject(Data(##"{"content":"#projet","styles":["Raw"]}"##.utf8)))
    }

    @Test func rawStyleCombinesWithOthers() throws {
        let json = #"{"content":"[^1]","styles":["Bold","Raw",{"Color":"red"}]}"#
        let (decoded, data) = try roundTrip(InlineTextFfi.self, json)
        #expect(decoded.styles == [.bold, .raw, .color("red")])
        #expect(try jsonObject(data) == jsonObject(Data(json.utf8)))
    }
}

@Suite("Unknown variants — forward-compatible decoding")
struct UnknownVariantTests {

    @Test func unknownBlockWithPayloadIsKeptAndReencodedUnchanged() throws {
        let json = #"{"Table":{"header":true,"rows":[["a","b"],["c",""]],"width":3,"ratio":0.5,"note":null}}"#
        let (decoded, data) = try roundTrip(BlockContentFfi.self, json)
        guard case .unknown(let value) = decoded else { Issue.record("expected .unknown, got \(decoded)"); return }
        #expect(value.variantName == "Table")
        #expect(try jsonObject(data) == jsonObject(Data(json.utf8)))
    }

    @Test func unknownUnitBlockIsKept() throws {
        let (decoded, data) = try roundTrip(BlockContentFfi.self, #""PageBreak""#)
        #expect(decoded == .unknown(.string("PageBreak")))
        #expect(String(decoding: data, as: UTF8.self) == #""PageBreak""#)
    }

    @Test func largeIntegersAreNotRoundedThroughDouble() throws {
        let json = #"{"Future":{"n":18446744073709551615,"m":-9007199254740993}}"#
        let (decoded, data) = try roundTrip(BlockContentFfi.self, json)
        #expect(decoded == .unknown(.object(["Future": .object([
            "n": .uint(18_446_744_073_709_551_615),
            "m": .int(-9_007_199_254_740_993),
        ])])))
        let text = String(decoding: data, as: UTF8.self)
        #expect(text.contains("18446744073709551615"))
        #expect(text.contains("-9007199254740993"))
    }

    @Test func unknownBlockHasNoTextAndIsNeverRewritten() {
        let block = BlockContentFfi.unknown(.string("PageBreak"))
        #expect(block.plainText.isEmpty)
        #expect(block.spansOrEmpty.isEmpty)
        #expect(block.withSpans([InlineTextFfi(content: "x", styles: [])]) == block)
        #expect(block.isPreservedVerbatim)
    }

    @Test func unknownStylesAreKept() throws {
        let json = #"{"content":"x","styles":["Superscript",{"Highlight":"yellow"},"Italic"]}"#
        let (decoded, data) = try roundTrip(InlineTextFfi.self, json)
        #expect(decoded.styles == [.unknown(.string("Superscript")),
                                   .unknown(.object(["Highlight": .string("yellow")])),
                                   .italic])
        #expect(try jsonObject(data) == jsonObject(Data(json.utf8)))
    }

    @Test func aLeafWithNewerContentStillOpens() throws {
        let json = """
        {"id":"00000000-0000-0000-0000-000000000001","cover":null,"icon":null,
         "title":[{"content":"Vault","styles":[]}],
         "blocks":[
           {"id":"00000000-0000-0000-0000-000000000002","content":{"Raw":{"markdown":"> [!note]+ Pli\\n> texte"}},"children":[]},
           {"id":"00000000-0000-0000-0000-000000000003","content":{"Text":[{"content":"#tag","styles":["Raw","Underline"]},{"content":" x","styles":[{"Sparkle":2}]}]},"children":[]},
           {"id":"00000000-0000-0000-0000-000000000004","content":{"Table":{"rows":[]}},"children":[
             {"id":"00000000-0000-0000-0000-000000000005","content":"PageBreak","children":[]}
           ]}
         ]}
        """
        let leaf = try JSONDecoder().decode(LeafFfi.self, from: Data(json.utf8))
        #expect(leaf.blocks.count == 3)
        #expect(leaf.blocks[0].content == .raw(markdown: "> [!note]+ Pli\n> texte"))
        #expect(leaf.blocks[1].content.spansOrEmpty.first?.styles == [.raw, .underline])
        #expect(leaf.blocks[1].content.spansOrEmpty.last?.styles == [.unknown(.object(["Sparkle": .int(2)]))])
        #expect(leaf.blocks[2].content == .unknown(.object(["Table": .object(["rows": .array([])])])))
        #expect(leaf.blocks[2].children.first?.content == .unknown(.string("PageBreak")))

        // Blocks go back to Rust one by one; each must carry what it came with.
        for block in leaf.blocks {
            let back = try JSONDecoder().decode(BlockContentFfi.self, from: JSONEncoder().encode(block.content))
            #expect(back == block.content)
        }
    }
}

@Suite("Raw and unknown styles — spans ↔ NSAttributedString")
struct RawStyleAttributedTests {

    private let font = UIFont.systemFont(ofSize: 17)

    @Test func rawRunIsMonospaceAndSurvivesTheEditor() throws {
        let spans = [InlineTextFfi(content: "voir ", styles: []),
                     InlineTextFfi(content: "#projet", styles: [.raw])]
        let attr = spansToAttributed(spans, police: font)
        let rawFont = try #require(attr.attribute(.font, at: 6, effectiveRange: nil) as? UIFont)
        #expect(rawFont.fontDescriptor.symbolicTraits.contains(.traitMonoSpace))
        #expect(rawFont.pointSize == font.pointSize)
        let bodyFont = try #require(attr.attribute(.font, at: 0, effectiveRange: nil) as? UIFont)
        #expect(!bodyFont.fontDescriptor.symbolicTraits.contains(.traitMonoSpace))
        #expect(attributedToSpans(attr, police: font) == spans)
    }

    @Test func boldRawRunStaysBold() {
        let spans = [InlineTextFfi(content: "$x$", styles: [.bold, .raw])]
        let back = attributedToSpans(spansToAttributed(spans, police: font), police: font)
        #expect(back == spans)
    }

    @Test func rawRunInsideABoldHeadingIsNotReadAsBold() {
        let heading = UIFont.boldSystemFont(ofSize: 28)
        let spans = [InlineTextFfi(content: "#tag", styles: [.raw])]
        let back = attributedToSpans(spansToAttributed(spans, police: heading), police: heading)
        #expect(back == spans)
    }

    @Test func rawRunUsesTheDynamicLabelColour() throws {
        let attr = spansToAttributed([InlineTextFfi(content: "#x", styles: [.raw])], police: font)
        let colour = try #require(attr.attribute(.foregroundColor, at: 0, effectiveRange: nil) as? UIColor)
        #expect(colour == .label, "no hard-coded black or white: adapts to dark mode")
    }

    @Test func unknownStylesSurviveTheEditor() {
        let spans = [InlineTextFfi(content: "x²", styles: [.italic, .unknown(.string("Superscript")),
                                                          .unknown(.object(["Highlight": .string("yellow")]))])]
        let back = attributedToSpans(spansToAttributed(spans, police: font), police: font)
        #expect(back == spans)
    }
}
