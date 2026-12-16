import Foundation
import PinkhaCore
import PinkhaFFI

/// The rules the Customize Theme sheet shares between a leaf and
/// Settings → Rendering: which theme a choice stores, what a theme brings
/// with it, the text size grid, and « Apply to all leaves ».
@MainActor
public enum RenderingDefaults {

    /// Text size bounds and step — the same as the A− / A+ control of the
    /// « Themes & Settings » sheet, so the two never disagree on a value.
    public static let fontScaleRange: ClosedRange<Double> = 0.7...1.6
    public static let fontScaleStep: Double = 0.1

    /// `scale` kept in range and on the 0.1 grid. A stepped slider adds its
    /// steps in floating point: the sixth step from 0.7 is
    /// 1.2999999999999998, which would be stored as is and compared unequal
    /// to the 1.3 the A− / A+ of the other sheet writes.
    public static func snappedFontScale(_ scale: Double) -> Double {
        let snapped = (scale / fontScaleStep).rounded() * fontScaleStep
        let onGrid = (snapped * 10).rounded() / 10
        return min(fontScaleRange.upperBound, max(fontScaleRange.lowerBound, onGrid))
    }

    /// What « Reset Theme » restores: `theme`'s own typography on the
    /// factory settings. The light / dark choice is a separate axis (the
    /// sun / moon of the « Themes & Settings » sheet) and is kept from
    /// `current`.
    public static func factorySettings(of theme: AppSettings.Theme,
                                       keepingAppearanceOf current: LeafReaderSettings) -> LeafReaderSettings {
        var s = LeafReaderSettings().withFactoryTypography(of: theme)
        s.themeDarkVariant = current.themeDarkVariant
        s.themeAppearance = current.themeAppearance
        return s
    }

    /// What a leaf stores when the user picks `choice`: nothing (`nil`,
    /// « follow the app-wide theme ») when it IS the app-wide theme, its
    /// name otherwise.
    ///
    /// Storing `nil` for Original alone, as the grid used to, made Original
    /// unreachable from a leaf while the app-wide theme was another: the
    /// leaf inherited that theme again, and the tile tapped stayed unlit.
    public static func leafThemeKey(for choice: AppSettings.Theme,
                                    appTheme: AppSettings.Theme) -> String? {
        choice == appTheme ? nil : choice.rawValue
    }

    /// « Apply to all leaves »: `theme` and `readerSettings` — what the
    /// sheet shows — become the app-wide default, then every leaf drops
    /// its own theme and reader settings in one Rust call, so it follows
    /// that default. Returns how many leaves had their own (`nil` when the
    /// call failed; the store then holds the message).
    ///
    /// The default is set first: should the reset fail halfway (a vault is
    /// rewritten leaf by leaf), the leaves already reset follow what the
    /// user asked for, and the others keep theirs — nothing reverts to an
    /// older default.
    @discardableResult
    public static func applyToAllLeaves(theme: AppSettings.Theme,
                                        readerSettings: LeafReaderSettings,
                                        settings: AppSettings,
                                        store: PinkhaStore) -> UInt32? {
        settings.theme = theme
        settings.defaultReaderSettings = readerSettings
        return store.resetAllLeafRendering()
    }
}

extension LeafReaderSettings {
    /// The settings with `theme`'s own typography — its line spacing,
    /// weight, justification and whether its layout is customized — as
    /// Apple Books loads them when a theme is picked. The text size, the
    /// font and the appearance are the reader's, and stay.
    public func withFactoryTypography(of theme: AppSettings.Theme) -> LeafReaderSettings {
        var s = self
        s.lineSpacing = theme.defaultLineSpacing
        s.bold = theme.defaultBold
        s.justify = theme.defaultJustify
        s.customLayoutEnabled = theme.defaultCustomLayoutEnabled
        return s
    }
}

extension ReaderThemeOption {
    /// The theme this tile stands for. Original's key is `nil`.
    public var theme: AppSettings.Theme {
        key.flatMap(AppSettings.Theme.init(rawValue:)) ?? .original
    }
}
