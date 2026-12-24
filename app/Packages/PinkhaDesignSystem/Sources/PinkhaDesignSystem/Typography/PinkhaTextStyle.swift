import SwiftUI
import PinkhaCore

// MARK: - Typography tokens
//
// The structural tokens go through `Font.pinkha`: the system text styles on
// iPhone and iPad, the user's chosen size on the Mac (`MacTextSize`).
//
// Named `Font` tokens over Apple's text-style + design-family API. Every
// token maps to a `Font.TextStyle` under the hood so **Dynamic Type scales
// automatically**. Never expose a `Font.system(size:)` from a token — that
// breaks accessibility.
//
// Custom serif (leaf body) uses `.serif` design so we get SF Pro Serif
// with DT support out of the box, no custom font shipping needed. Mono
// design is reserved for code blocks. `.rounded` is available if we ever
// want a friendlier headline moment (WWDC25 push toward bolder headlines).

public extension Font {

    // MARK: Structural styles
    /// Largest title — welcome screens, empty-state hero copy.
    @MainActor static var pinkhaLargeTitle: Font { .pinkha(.largeTitle).weight(.bold) }
    /// Section-header display (e.g. `Good morning.` on the Library home).
    @MainActor static var pinkhaTitle: Font { .pinkha(.title).weight(.bold) }
    /// Sheet titles, book names.
    @MainActor static var pinkhaTitle2: Font { .pinkha(.title2).weight(.semibold) }
    /// Card titles, sub-section headers.
    @MainActor static var pinkhaTitle3: Font { .pinkha(.title3).weight(.semibold) }
    /// Bold body text — form labels, list row primary.
    @MainActor static var pinkhaHeadline: Font { .pinkha(.headline) }
    /// Standard body copy.
    @MainActor static var pinkhaBody: Font { .pinkha(.body) }
    /// Secondary body (subtitles under a title).
    @MainActor static var pinkhaCallout: Font { .pinkha(.callout) }
    /// Metadata under a card (timestamps, tag counts).
    @MainActor static var pinkhaFootnote: Font { .pinkha(.footnote) }
    /// Smallest metadata — section separators, hint chips.
    @MainActor static var pinkhaCaption: Font { .pinkha(.caption) }

    // MARK: Reading styles (Leaf editor)
    /// Leaf body — SF Pro Serif at body size, best long-form reading feel.
    static let pinkhaLeafBody: Font = .system(.body, design: .serif)
    /// Leaf heading 1.
    static let pinkhaLeafH1: Font = .system(.title, design: .serif).weight(.bold)
    /// Leaf heading 2.
    static let pinkhaLeafH2: Font = .system(.title2, design: .serif).weight(.semibold)
    /// Leaf heading 3.
    static let pinkhaLeafH3: Font = .system(.title3, design: .serif).weight(.semibold)

    // MARK: Code
    /// Code block content — monospaced, DT-scaled at body size.
    static let pinkhaCode: Font = .system(.body, design: .monospaced)
    /// Inline code — footnote-scaled monospaced.
    static let pinkhaCodeInline: Font = .system(.footnote, design: .monospaced)

    // MARK: Section header (uppercase kerned label)
    /// Section-header style — matches the existing `SectionHeader` component.
    /// Section-header style. Aligns with the existing `SectionHeader`
    /// component (`.caption.weight(.semibold)` + kerning at the call site).
    /// Tighter than `.footnote` — matches the visual density that reads
    /// as an inline label rather than a paragraph heading.
    @MainActor static var pinkhaSectionHeader: Font { .pinkha(.caption).weight(.semibold) }
}
