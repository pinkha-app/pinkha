import SwiftUI
import PinkhaFFI
import PinkhaCore

/// Settings → Rendering: the rendering every leaf uses unless it has its
/// own. Same controls as a leaf's own sheet, bound to
/// `AppSettings.defaultReaderSettings` instead of to one leaf.
///
/// Lives in LeafFeature, not next to `SettingsView` in PinkhaCore, because
/// it reuses `ReaderThemeCustomizationSheet`; `SettingsView` receives it
/// ready-made from the Library.
public struct DefaultRenderingSettingsView: View {
    @Environment(AppSettings.self) private var settings
    @Environment(PinkhaStore.self) private var store
    @State private var showingTypography = false
    @State private var confirmingApplyToAll = false
    @State private var lastReset: UInt32?

    public init() {}

    public var body: some View {
        Form {
            Section {
                HStack(spacing: 12) {
                    Image(systemName: "textformat.size.smaller")
                        .foregroundStyle(.secondary)
                    Slider(value: binding(\.fontScale), in: 0.7...1.6, step: 0.1)
                        .tint(settings.accentColor)
                    Image(systemName: "textformat.size.larger")
                        .foregroundStyle(.secondary)
                }
                .accessibilityElement(children: .combine)
                .accessibilityLabel("Text size")
            } header: {
                Text("Text size")
            }

            Section {
                Button {
                    showingTypography = true
                } label: {
                    Label("Font & spacing", systemImage: "textformat")
                }
                .tint(.primary)
            } footer: {
                Text("Every leaf uses this rendering unless you customized it from the leaf itself.")
            }

            Section {
                Button(role: .destructive) {
                    confirmingApplyToAll = true
                } label: {
                    Label("Apply to all leaves", systemImage: "arrow.uturn.backward")
                }
            } footer: {
                if let lastReset {
                    Text("\(Int(lastReset)) leaves follow the default again.")
                } else {
                    Text("Leaves you customized one by one — their theme and their rendering — follow this default again. Each one can still be customized afterwards.")
                }
            }
        }
        .navigationTitle("Rendering")
        .navigationBarTitleDisplayMode(.inline)
        .confirmationDialog(
            "Apply the default rendering to every leaf?",
            isPresented: $confirmingApplyToAll,
            titleVisibility: .visible
        ) {
            Button("Apply to all leaves", role: .destructive) {
                lastReset = store.resetAllLeafRendering()
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Leaves you customized one by one lose their own rendering.")
        }
        .sheet(isPresented: $showingTypography) {
            typographySheet
                .presentationDetents([.large])
                .presentationDragIndicator(.visible)
        }
    }

    private var typographySheet: some View {
        let theme = settings.theme
        return ReaderThemeCustomizationSheet(
            fontFamily: Binding(
                get: { settings.defaultReaderSettings.fontFamily ?? "System" },
                set: { settings.defaultReaderSettings.fontFamily = $0 == "System" ? nil : $0 }
            ),
            bold: binding(\.bold),
            lineSpacing: binding(\.lineSpacing),
            paragraphSpacing: binding(\.paragraphSpacing),
            letterSpacing: binding(\.letterSpacing),
            wordSpacing: binding(\.wordSpacing),
            marginScale: binding(\.marginScale),
            justify: binding(\.justify),
            customLayoutEnabled: binding(\.customLayoutEnabled),
            leafPreviewText: "",
            canReset: settings.defaultReaderSettings != LeafReaderSettings(),
            previewBackground: theme.effectiveBackgroundColor(darkVariant: settings.themeDarkVariant)
                ?? Color(uiColor: .systemBackground),
            previewForeground: theme.effectiveForegroundColor(darkVariant: settings.themeDarkVariant)
                ?? Color(uiColor: .label),
            themeFontFamily: theme.fontFamily,
            themeFontDisplayName: theme.fontDisplayName,
            fontScale: binding(\.fontScale),
            readerTheme: theme,
            themeIsDarkVariant: settings.themeDarkVariant,
            themeOptions: ReaderThemeOption.all,
            // Here the theme IS the default: no leaf stores anything.
            onSelectTheme: { choice in
                settings.theme = choice
                settings.defaultReaderSettings =
                    settings.defaultReaderSettings.withFactoryTypography(of: choice)
            },
            applyToAllLeafCount: store.allLeaves.count,
            onApplyToAll: {
                RenderingDefaults.applyToAllLeaves(
                    theme: settings.theme,
                    readerSettings: settings.defaultReaderSettings,
                    settings: settings, store: store)
            },
            onCommit: { showingTypography = false },
            onDiscard: { showingTypography = false },
            onReset: { settings.defaultReaderSettings = LeafReaderSettings() }
        )
    }

    private func binding<Value>(_ keyPath: WritableKeyPath<LeafReaderSettings, Value>) -> Binding<Value> {
        Binding(
            get: { settings.defaultReaderSettings[keyPath: keyPath] },
            set: { settings.defaultReaderSettings[keyPath: keyPath] = $0 }
        )
    }
}
