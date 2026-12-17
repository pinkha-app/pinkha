import SwiftUI
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem

/// Settings → Rendering: the Customize Theme sheet with no leaf
/// (`RenderingScope.appDefault`). Every change is the app-wide default,
/// which every leaf without its own rendering follows.
///
/// Lives in LeafFeature, not next to `SettingsView` in PinkhaCore, because
/// it is `ReaderThemeCustomizationSheet`; `SettingsView` receives it
/// ready-made from the Library and presents it.
public struct DefaultRenderingSheet: View {
    @Environment(AppSettings.self) private var settings
    @Environment(PinkhaStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    public init() {}

    public var body: some View {
        let editor = DefaultRenderingEditor(settings: settings)
        let theme = settings.theme
        let dark = editor.rendersDark(
            deviceIsDark: UITraitCollection.deviceUserInterfaceStyle == .dark)
        ReaderThemeCustomizationSheet(
            scope: .appDefault,
            fontFamily: editor.fontFamily,
            bold: editor.binding(\.bold),
            lineSpacing: editor.binding(\.lineSpacing),
            paragraphSpacing: editor.binding(\.paragraphSpacing),
            letterSpacing: editor.binding(\.letterSpacing),
            wordSpacing: editor.binding(\.wordSpacing),
            marginScale: editor.binding(\.marginScale),
            justify: editor.binding(\.justify),
            customLayoutEnabled: editor.binding(\.customLayoutEnabled),
            canReset: editor.canReset,
            // The paper a leaf following this default is painted with.
            previewBackground: theme.effectiveBackgroundColor(darkVariant: dark)
                ?? Color.pinkhaSurface(dark: dark),
            previewForeground: theme.effectiveForegroundColor(darkVariant: dark)
                ?? Color(uiColor: .label),
            themeFontFamily: theme.fontFamily,
            themeFontDisplayName: theme.fontDisplayName,
            fontScale: editor.binding(\.fontScale),
            readerTheme: theme,
            themeIsDarkVariant: dark,
            themeOptions: ReaderThemeOption.all,
            onSelectTheme: { editor.selectTheme($0) },
            applyToAllLeafCount: store.allLeaves.count,
            onApplyToAll: { editor.applyToAllLeaves(store: store) },
            onCommit: { dismiss() },
            onDiscard: { dismiss() },
            onReset: { editor.reset() }
        )
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
    }
}

/// What the sheet writes when it has no leaf: the app-wide default only —
/// `AppSettings.theme` and `AppSettings.defaultReaderSettings`, the same
/// storage a leaf without its own rendering reads. No leaf is touched
/// except by « Apply to all leaves ».
@MainActor
public struct DefaultRenderingEditor {
    public let settings: AppSettings

    public init(settings: AppSettings) {
        self.settings = settings
    }

    public func binding<Value>(_ keyPath: WritableKeyPath<LeafReaderSettings, Value>) -> Binding<Value> {
        let settings = settings
        return Binding(
            get: { settings.defaultReaderSettings[keyPath: keyPath] },
            set: { settings.defaultReaderSettings[keyPath: keyPath] = $0 }
        )
    }

    /// The picker's « System » is no font of its own: the theme's.
    public var fontFamily: Binding<String> {
        let settings = settings
        return Binding(
            get: { settings.defaultReaderSettings.fontFamily ?? "System" },
            set: { settings.defaultReaderSettings.fontFamily = $0 == "System" ? nil : $0 }
        )
    }

    /// Whether a leaf that follows the default renders its theme's dark
    /// palette — its appearance choice resolved as `LeafView` resolves it,
    /// so the preview and the swatches show what the leaves will. The
    /// ambient-light choice falls back to the app-wide appearance: Settings
    /// has no light sensor reading of its own.
    public func rendersDark(deviceIsDark: Bool) -> Bool {
        let appWideIsDark: Bool = switch settings.appearance {
        case .light: false
        case .dark: true
        case .system: deviceIsDark
        }
        return ReaderAppearance.parse(settings.defaultReaderSettings.themeAppearance)
            .effectiveDark(systemIsDark: deviceIsDark,
                           settingsIsDark: appWideIsDark,
                           ambientIsDark: appWideIsDark)
    }

    /// The theme IS the default here, so it is set app-wide, and brings its
    /// typography as it does from a leaf.
    public func selectTheme(_ choice: AppSettings.Theme) {
        settings.theme = choice
        settings.defaultReaderSettings =
            settings.defaultReaderSettings.withFactoryTypography(of: choice)
    }

    /// Same rule as a leaf's « Reset Theme »: the theme's factory typography,
    /// the light / dark choice kept.
    public var canReset: Bool {
        settings.defaultReaderSettings != factory
    }

    public func reset() {
        settings.defaultReaderSettings = factory
    }

    private var factory: LeafReaderSettings {
        RenderingDefaults.factorySettings(
            of: settings.theme, keepingAppearanceOf: settings.defaultReaderSettings)
    }

    /// The default already is what the sheet shows: it stays, and every
    /// leaf drops its own.
    @discardableResult
    public func applyToAllLeaves(store: PinkhaStore) -> UInt32? {
        RenderingDefaults.applyToAllLeaves(
            theme: settings.theme,
            readerSettings: settings.defaultReaderSettings,
            settings: settings, store: store)
    }
}
