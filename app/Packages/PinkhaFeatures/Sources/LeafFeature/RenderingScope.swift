import Foundation

/// Whose rendering the Customize Theme sheet edits.
///
/// The sheet itself only reads from it what to show — its title, the line
/// that says what a change reaches, and the paragraphs of its preview. What
/// a change writes is decided by the caller that builds the sheet:
/// `LeafView` for a leaf, `DefaultRenderingSheet` for the app-wide default.
public enum RenderingScope: Equatable, Sendable {
    /// Settings → Rendering. No leaf: every change is the app-wide default
    /// (`AppSettings.theme` + `AppSettings.defaultReaderSettings`), which
    /// every leaf without its own rendering follows.
    case appDefault
    /// A leaf's « Aa » sheet. Changes are that leaf's own (`Leaf.theme` +
    /// `Leaf.reader_settings`) and detach it from the default. `excerpt` is
    /// its body text, paragraphs separated by blank lines.
    case leaf(excerpt: String)

    /// The leaf's own prose when it has enough of it; the sample passage
    /// otherwise — and always for the app-wide default, which has no leaf
    /// to quote.
    @MainActor var previewParagraphs: [String] {
        switch self {
        case .appDefault: ReaderThemePreview.sampleParagraphs
        case .leaf(let excerpt): ReaderThemePreview.paragraphs(fromLeafText: excerpt)
        }
    }

    /// « Rendering » from Settings: the name of the row just tapped.
    var title: LocalizedStringResource {
        switch self {
        case .appDefault: "Rendering"
        case .leaf: "Customize Theme"
        }
    }

    /// One line under the preview saying that a change reaches every leaf.
    /// A leaf's sheet needs none: what it changes is in front of the reader.
    var reach: LocalizedStringResource? {
        switch self {
        case .appDefault: "Every leaf uses this rendering unless you customized it from the leaf itself."
        case .leaf: nil
        }
    }
}
