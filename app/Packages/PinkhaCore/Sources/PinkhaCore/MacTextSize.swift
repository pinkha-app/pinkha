import SwiftUI
import UIKit

/// The size of the Mac's text, chosen with ⌘+ / ⌘− / ⌘0.
///
/// The Mac draws text at its own sizes — 13 pt body, 10 pt captions — and
/// has no Dynamic Type: `.dynamicTypeSize` does not scale text under
/// Catalyst, and scaling the window blurs it (both measured in #629). So
/// every text asks `Font.pinkha` / `UIFont.pinkha…`, which follow this
/// size on the Mac and keep the system's on iPhone and iPad.
///
/// The size is the body's, in points. The other styles keep their ratio to
/// the body in iOS's own scale (body 17), and nothing goes under
/// `smallest`: dates and captions stay readable.
@MainActor
@Observable
public final class MacTextSize {
    public static let shared = MacTextSize()

    /// Body sizes ⌘+ and ⌘− step through.
    public nonisolated static let bodySizes: [CGFloat] = [16, 17, 18, 20, 22, 25, 28, 32]
    /// Well above the Mac's 13 pt: what its author reads comfortably.
    public nonisolated static let defaultBody: CGFloat = 18
    /// No text under this, whatever its style.
    public nonisolated static let smallest: CGFloat = 14

    nonisolated static let defaultsKey = "pinkha.settings.macTextSize"

    public private(set) var body: CGFloat

    private let defaults: UserDefaults
    private let persists: Bool

    /// `--mac-text-size <points>` sets the size for one launch, without
    /// writing it: captures at several sizes leave the user's choice alone.
    init(defaults: UserDefaults = .standard, arguments: [String] = ProcessInfo.processInfo.arguments) {
        self.defaults = defaults
        if let i = arguments.firstIndex(of: "--mac-text-size"), i + 1 < arguments.count,
           let points = Double(arguments[i + 1]) {
            body = CGFloat(points)
            persists = false
        } else {
            let stored = defaults.double(forKey: Self.defaultsKey)
            body = Self.bodySizes.contains(CGFloat(stored)) ? CGFloat(stored) : Self.defaultBody
            persists = true
        }
    }

    public var canGrow: Bool { body < Self.bodySizes[Self.bodySizes.count - 1] }
    public var canShrink: Bool { body > Self.bodySizes[0] }
    public var isDefault: Bool { body == Self.defaultBody }

    /// A length drawn for iOS's body (17 pt) — an icon's frame, a row's
    /// padding — grown with the Mac's text so rows keep their proportions.
    /// The length itself on iPhone and iPad.
    public static func metric(_ length: CGFloat) -> CGFloat {
        guard UIDevice.current.userInterfaceIdiom == .mac else { return length }
        return (length * shared.body / 17).rounded()
    }

    public func grow() { set(Self.bodySizes.first { $0 > body } ?? body) }
    public func shrink() { set(Self.bodySizes.last { $0 < body } ?? body) }
    public func reset() { set(Self.defaultBody) }

    private func set(_ points: CGFloat) {
        body = points
        if persists { defaults.set(Double(points), forKey: Self.defaultsKey) }
    }

    /// A style's size at a given body size, never under `smallest`.
    nonisolated static func pointSize(for style: Font.TextStyle, body: CGFloat) -> CGFloat {
        max(smallest, (iOSSize(style) * body / 17).rounded())
    }

    /// iOS's sizes at its default text size (« Large »): the ratios the
    /// app's layouts were drawn with.
    nonisolated static func iOSSize(_ style: Font.TextStyle) -> CGFloat {
        switch style {
        case .largeTitle: 34
        case .title: 28
        case .title2: 22
        case .title3: 20
        case .headline, .body: 17
        case .callout: 16
        case .subheadline: 15
        case .footnote: 13
        case .caption: 12
        case .caption2: 11
        @unknown default: 17
        }
    }

    nonisolated static func weight(_ style: Font.TextStyle) -> Font.Weight {
        style == .headline ? .semibold : .regular
    }
}

extension Font {
    /// The app's text styles: the system's on iPhone and iPad, untouched;
    /// on the Mac, sized by `MacTextSize`. Read in a view's body, it
    /// redraws the view when the size changes.
    @MainActor
    public static func pinkha(_ style: Font.TextStyle) -> Font {
        guard UIDevice.current.userInterfaceIdiom == .mac else { return system(style) }
        let size = MacTextSize.pointSize(for: style, body: MacTextSize.shared.body)
        return .system(size: size, weight: MacTextSize.weight(style))
    }

    /// The system's own value for a style — `.body` itself, not an
    /// equivalent: iPhone and iPad must see exactly what they saw before.
    private static func system(_ style: Font.TextStyle) -> Font {
        switch style {
        case .largeTitle: .largeTitle
        case .title: .title
        case .title2: .title2
        case .title3: .title3
        case .headline: .headline
        case .subheadline: .subheadline
        case .body: .body
        case .callout: .callout
        case .footnote: .footnote
        case .caption: .caption
        case .caption2: .caption2
        @unknown default: .body
        }
    }
}

extension UIFont {
    /// `preferredFont(forTextStyle:)` on iPhone and iPad; on the Mac, the
    /// same style sized by `MacTextSize`.
    @MainActor
    public static func pinkhaPreferred(forTextStyle style: UIFont.TextStyle) -> UIFont {
        guard UIDevice.current.userInterfaceIdiom == .mac else { return preferredFont(forTextStyle: style) }
        let swiftUIStyle = Font.TextStyle(style)
        let size = MacTextSize.pointSize(for: swiftUIStyle, body: MacTextSize.shared.body)
        return .systemFont(ofSize: size, weight: swiftUIStyle == .headline ? .semibold : .regular)
    }
}

private extension Font.TextStyle {
    init(_ style: UIFont.TextStyle) {
        switch style {
        case .largeTitle: self = .largeTitle
        case .title1: self = .title
        case .title2: self = .title2
        case .title3: self = .title3
        case .headline: self = .headline
        case .subheadline: self = .subheadline
        case .callout: self = .callout
        case .footnote: self = .footnote
        case .caption1: self = .caption
        case .caption2: self = .caption2
        default: self = .body
        }
    }
}

extension View {
    /// The Mac's default font, for text that sets none: the body at
    /// `MacTextSize`. Nothing on iPhone and iPad — even `.font(.body)`
    /// would change the controls whose default style is not the body.
    @ViewBuilder
    public func pinkhaMacDefaultFont() -> some View {
        if UIDevice.current.userInterfaceIdiom == .mac {
            font(.pinkha(.body))
        } else {
            self
        }
    }
}

extension View {
    /// The Mac's default sheet is a small card of one size, whatever the
    /// window: too small for a screen with a preview. The iPhone and the iPad
    /// keep theirs.
    @ViewBuilder
    public func pinkhaMacPageSheet() -> some View {
        #if targetEnvironment(macCatalyst)
        presentationSizing(.page)
        #else
        self
        #endif
    }
}
