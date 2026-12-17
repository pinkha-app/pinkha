import Foundation

/// Whose rendering the Customize Theme sheet edits.
///
/// The sheet itself only reads from it what to say — its title and the line
/// that says what a change reaches. What a change writes is decided by the
/// caller that builds the sheet: `LeafView` for a leaf,
/// `DefaultRenderingSheet` for the app-wide default. What the preview shows
/// is a `ReaderPreviewContent`, also passed by the caller.
public enum RenderingScope: Equatable, Sendable {
    /// Settings → Rendering. No leaf: every change is the app-wide default
    /// (`AppSettings.theme` + `AppSettings.defaultReaderSettings`), which
    /// every leaf without its own rendering follows.
    case appDefault
    /// A leaf's « Aa » sheet. Changes are that leaf's own (`Leaf.theme` +
    /// `Leaf.reader_settings`) and detach it from the default.
    case leaf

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
