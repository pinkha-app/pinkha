import Testing
import UIKit
import SwiftUI
import PinkhaCore
import PinkhaFFI
@testable import PinkhaRichText
@testable import LeafFeature
@testable import Pinkha

@Suite("Comments, notes in the text, states of a task")
struct AsideTests {
    private let font = UIFont.systemFont(ofSize: 17)

    private func run(_ text: String, _ styles: InlineStyleFfi...) -> InlineTextFfi {
        InlineTextFfi(content: text, styles: styles)
    }

    @Test func theyRoundTrip() {
        let spans = [run("a ", .underline), run("hidden", .comment), run(" b "), run("note", .bold, .note),
                     run("code", .code, .note), run("bright", .highlight("red"), .note)]
        #expect(attributedToSpans(spansToAttributed(spans, police: font), police: font) == spans)
    }

    @Test func aCommentIsNotAnUnderlinedText() {
        let shown = spansToAttributed([run("x", .comment)], police: font)
        #expect(!isUnderlined(shown.attributes(at: 0, effectiveRange: nil)))
    }

    /// What UIKit leaves of a run's attributes for the next letter.
    @Test func theyAreToldWithoutAttributesOfOurOwn() {
        for (style, aside) in [(InlineStyleFfi.comment, Aside.comment), (.note, .note)] {
            var attrs = spansToAttributed([run("x", style)], police: font).attributes(at: 0, effectiveRange: nil)
            attrs[.pinkhaNote] = nil
            #expect(Aside.of(attrs) == aside)
        }
        #expect(Aside.of([.backgroundColor: inlineCodeBackground]) == nil)
        for color in HighlightColor.allCases { #expect(Aside.of([.backgroundColor: color.band]) == nil) }
    }

    @Test func theLastSignClosesThem() {
        func typed(_ current: String) -> (String, Aside)? {
            typedAside(previous: String(current.dropLast()), current: current, caret: current.utf16.count)
                .map { ((current as NSString).substring(with: $0.content), $0.aside) }
        }
        #expect(typed("a %%b c%%")?.0 == "b c")
        #expect(typed("a %%b c%%")?.1 == .comment)
        #expect(typed("a^[b c]")?.0 == "b c")
        #expect(typed("a^[b c]")?.1 == .note)
        for text in ["%%%%", "%% %%", "100% of 20%%", "%%b%", "^[]", "^[ ]", "[b]"] { #expect(typed(text) == nil, "\(text)") }
    }

    @Test(arguments: [false, true])
    func aCommentIsReadableOnEveryTheme(isDark: Bool) throws {
        let traits = UITraitCollection(traitsFrom: [
            UITraitCollection(userInterfaceStyle: isDark ? .dark : .light),
            UITraitCollection(userInterfaceLevel: isDark ? .elevated : .base),
        ])
        for theme in AppSettings.Theme.allCases {
            let ink = theme.effectiveForegroundColor(darkVariant: isDark).map { UIColor($0) } ?? .label
            let paper = (theme.effectiveBackgroundColor(darkVariant: isDark).map { UIColor($0) } ?? .systemBackground)
                .resolvedColor(with: traits)
            let shown = ink.resolvedColor(with: traits).withAlphaComponent(Aside.commentStrength)
            let ratio = contrast(shown, on: paper)
            #expect(ratio >= 4.5, "\(theme) \(ratio)")
        }
    }

    @Test func theModelKeepsWhatIsInTheBox() throws {
        let json = #"{"id":"a","content":{"Todo":{"done":true,"text":[]}},"children":[],"task_mark":"-"}"#
        let block = try JSONDecoder().decode(BlockFfi.self, from: Data(json.utf8))
        #expect(block.taskMark == "-")
        #expect(String(decoding: try JSONEncoder().encode(block), as: UTF8.self).contains(#""task_mark":"-""#))
        #expect(EditableBlock(id: "a", content: block.content, spans: [], done: true).taskState == "x")
    }

    private func contrast(_ text: UIColor, on paper: UIColor) -> CGFloat {
        func parts(_ color: UIColor) -> [CGFloat] {
            var (red, green, blue, alpha) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
            color.getRed(&red, green: &green, blue: &blue, alpha: &alpha)
            return [red, green, blue, alpha]
        }
        func luminance(_ color: [CGFloat]) -> CGFloat {
            let linear = color.map { $0 <= 0.03928 ? $0 / 12.92 : pow(($0 + 0.055) / 1.055, 2.4) }
            return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
        }
        let (ink, ground) = (parts(text), parts(paper))
        let seen = (0..<3).map { ink[$0] * ink[3] + ground[$0] * (1 - ink[3]) }
        let (x, y) = (luminance(seen), luminance(Array(ground.prefix(3))))
        return (max(x, y) + 0.05) / (min(x, y) + 0.05)
    }
}
