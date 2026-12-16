import Testing
import Foundation
import PinkhaFFI
@testable import Pinkha

@Suite("Malformed JSON — decode robustness")
struct MalformedJSONTests {

    // Since PR "raw block mirrors": an unknown variant is kept, not thrown,
    // so that a leaf written by a newer core still opens. Only values that
    // are not shaped like a serde variant at all still throw.

    @Test func unknownInlineStyleIsKept() throws {
        let data = Data("\"Pasunestyle\"".utf8)
        let decoded = try JSONDecoder().decode(InlineStyleFfi.self, from: data)
        #expect(decoded == .unknown(.string("Pasunestyle")))
    }

    @Test func aNumberIsNotAnInlineStyle() {
        #expect(throws: DecodingError.self) {
            _ = try JSONDecoder().decode(InlineStyleFfi.self, from: Data("42".utf8))
        }
    }

    @Test func emptyJsonObjectThrowsForBlockContent() {
        let data = "{}".data(using: .utf8)!
        #expect(throws: DecodingError.self) {
            _ = try JSONDecoder().decode(BlockContentFfi.self, from: data)
        }
    }

    @Test func anObjectWithTwoKeysIsNotABlockContent() {
        let data = Data(#"{"Foo": 1, "Bar": 2}"#.utf8)
        #expect(throws: DecodingError.self) {
            _ = try JSONDecoder().decode(BlockContentFfi.self, from: data)
        }
    }

    @Test func malformedHeadingMissingLevelIsKeptVerbatim() throws {
        let data = Data(#"{"Heading": {"text": []}}"#.utf8)
        let decoded = try JSONDecoder().decode(BlockContentFfi.self, from: data)
        #expect(decoded == .unknown(.object(["Heading": .object(["text": .array([])])])))
    }

    @Test func malformedTodoMissingDoneIsKeptVerbatim() throws {
        let data = Data(#"{"Todo": {"text": []}}"#.utf8)
        let decoded = try JSONDecoder().decode(BlockContentFfi.self, from: data)
        #expect(decoded == .unknown(.object(["Todo": .object(["text": .array([])])])))
    }

    @Test func validDividerStringDecodes() throws {
        let data = "\"Divider\"".data(using: .utf8)!
        let decoded = try JSONDecoder().decode(BlockContentFfi.self, from: data)
        if case .divider = decoded {} else {
            Issue.record("expected .divider")
        }
    }

    @Test func validBreadcrumbStringDecodes() throws {
        let data = "\"Breadcrumb\"".data(using: .utf8)!
        let decoded = try JSONDecoder().decode(BlockContentFfi.self, from: data)
        if case .breadcrumb = decoded {} else {
            Issue.record("expected .breadcrumb")
        }
    }

    @Test func inlineTextMissingContentThrows() {
        let data = "{\"styles\":[]}".data(using: .utf8)!
        #expect(throws: DecodingError.self) {
            _ = try JSONDecoder().decode(InlineTextFfi.self, from: data)
        }
    }

    @Test func styleAliasFromRustOldFormat() throws {
        // The old format could serialize "style" instead of "styles" for InlineText.
        // Rust handles this via #[serde(alias = "style")] on the domain side. The Swift mirror
        // does not support this (serde alias has no direct Swift equivalent), but we leaf
        // the current behaviour: the Swift decoder requires "styles".
        let data = "{\"content\":\"x\",\"style\":[]}".data(using: .utf8)!
        #expect(throws: DecodingError.self) {
            _ = try JSONDecoder().decode(InlineTextFfi.self, from: data)
        }
    }
}
