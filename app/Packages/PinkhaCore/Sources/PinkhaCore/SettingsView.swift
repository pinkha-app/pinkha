import PinkhaClayPot
import PinkhaFFI
import SwiftUI

/// What acts on the library as a whole, listed in Settings.
public enum LibraryTool: String, Identifiable, Sendable {
    case trash, backup, duplicates
    case notion, notionColors, bear, craftTextBundle, craftCombined
    public var id: String { rawValue }
}

/// The app's settings: a short list of subjects, each on its own page, then
/// the tools of the library. Opened by the gear of the Library, the menu of
/// Recents, and ⌘, on the Mac.
public struct SettingsView: View {
    @Environment(AppSettings.self) private var settings
    @Environment(PinkhaStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var path: [SettingsPage] = []
    @State private var tool: LibraryTool?
    @State private var showingRendering = false
    @State private var confirmingReset = false
    @State private var confirmingDeleteAll = false
    /// Settings → Rendering: the leaf's Customize Theme sheet, set on the
    /// app-wide default. Built by the caller because it lives in
    /// LeafFeature, a package PinkhaCore cannot depend on.
    private let renderingSheet: AnyView?
    /// The screen of a tool, for the same reason.
    private let toolScreen: ((LibraryTool) -> AnyView)?

    public init(renderingSheet: AnyView? = nil, toolScreen: ((LibraryTool) -> AnyView)? = nil) {
        self.renderingSheet = renderingSheet
        self.toolScreen = toolScreen
    }

    public var body: some View {
        // The path is held above `.id`: choosing Light or Dark rebuilds the
        // stack, and must not leave the page it was chosen on.
        NavigationStack(path: $path) {
            subjects
                .navigationTitle("Settings")
                .inlineNavigationTitle()
                .toolbar { done }
                .navigationDestination(for: SettingsPage.self) { page in
                    page.content
                        .navigationTitle(page.title)
                        .inlineNavigationTitle()
                        .toolbar { done }
                }
        }
        // The sheet inherits its colorScheme from the *presenting*
        // view, which is below the app root's `.preferredColorScheme`.
        // Without this line, flipping the picker repaints the rest
        // of the app but leaves this sheet stuck on whatever scheme
        // was current when it appeared.
        .macNeutralRowIcons()
        .preferredColorScheme(settings.appearance.colorScheme)
        // `.preferredColorScheme(nil)` (for `.system`) doesn't release
        // a previously-forced scheme inside a sheet — SwiftUI caches
        // the scheme on the sheet's host. A fresh identity rebuilds it.
        .id(settings.appearance)
        .pinkhaSoftScrollEdges()
        // Injected explicitly: an iOS 26 sheet does not reliably pass on
        // the environment of the view that presents it.
        .sheet(isPresented: $showingRendering) { renderingSheet?.environment(settings).pinkhaMacPageSheet() }
        // An import can be left by a swipe, past its own completion.
        .sheet(item: $tool, onDismiss: store.load) { tool in
            toolScreen?(tool).environment(settings)
        }
        .confirmationDialog(
            "Reset all settings to defaults?", isPresented: $confirmingReset, titleVisibility: .visible
        ) {
            Button("Reset", role: .destructive, action: settings.resetToDefaults)
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Your leaves are not touched.")
        }
        .deleteAllConfirmation(isPresented: $confirmingDeleteAll, store: store)
    }

    private var done: some ToolbarContent {
        ToolbarItem(placement: .barTrailing) {
            Button("Done") { dismiss() }.macGlassButton().tint(.primary)
        }
    }

    private var subjects: some View {
        PinkhaList {
            Section("Display") {
                link(.appearance)
                // A sheet, not a push: the Customize Theme sheet carries its
                // own chrome (✕ / ✓ around a pinned preview), the same one a
                // leaf presents.
                if renderingSheet != nil {
                    row("Rendering", systemImage: "textformat.size") { showingRendering = true }
                        .accessibilityIdentifier("settings-rendering")
                }
            }
            Section("Leaves") {
                link(.reading)
                link(.locking)
                link(.writing)
            }
            Section("Desk") { link(.recents) }
            if toolScreen != nil { library }
            Section {
                row("Reset settings", systemImage: "arrow.counterclockwise") { confirmingReset = true }
            }
            if AppUpdate.newest != nil { Section { link(.whatsNew) } }
            // The pot is drawn with the iPhone's kit: not in the native Mac app yet.
            #if canImport(UIKit)
            Section {
                NavigationLink {
                    ClayPotScreen()
                } label: {
                    Label("The clay pot", systemImage: "rotate.3d")
                }
                .pinkhaHoverRow()
                .accessibilityIdentifier("settings-clay-pot")
            }
            #endif
            #if DEBUG
            // Compiled out of release builds. Verbatim strings keep it out
            // of the string catalog.
            Section {
                NavigationLink {
                    TrashProbeView()
                } label: {
                    Label { Text(verbatim: "Trash probe (debug)") } icon: { Image(systemName: "trash.slash") }
                }
            } header: {
                Text(verbatim: "Diagnostics")
            }
            #endif
        }
        .tint(.primary)
    }

    @ViewBuilder
    private var library: some View {
        Section("Library") {
            row("Backup", systemImage: "externaldrive.badge.timemachine") { tool = .backup }
            row("Find duplicates", systemImage: "square.on.square") { tool = .duplicates }
            // The imports write to the classic library; Rust refuses them on
            // a vault (PHASE-2-VAULT-APP § 6.2).
            if !store.isVaultMode { imports }
            row("Notion colors", systemImage: "paintpalette") { tool = .notionColors }
                .accessibilityIdentifier("settings-notion-colors")
            link(.libraryInFiles)
            row("Compost", systemImage: "trash") { tool = .trash }
                .accessibilityIdentifier("settings-compost")
        }
        if !store.items.isEmpty {
            Section {
                Button(role: .destructive) { confirmingDeleteAll = true } label: {
                    // The list's own tint would otherwise colour the icon.
                    Label { Text("Delete all") } icon: { Image(systemName: "trash.slash").foregroundStyle(.red) }
                }
                .tint(.red)
                .pinkhaHoverRow()
            }
        }
    }

    private var imports: some View {
        Menu {
            Button { tool = .notion } label: { Label("Notion", image: "import.notion") }
            Menu {
                Button("TextBundle", systemImage: "doc.zipper") { tool = .craftTextBundle }
                Button("TextBundle + Realm", systemImage: "arrow.triangle.merge") { tool = .craftCombined }
            } label: {
                Label("Craft", image: "import.craft")
            }
            Button { tool = .bear } label: { Label("Bear", image: "import.bear") }
        } label: {
            Label("Import from…", systemImage: "square.and.arrow.down")
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
        }
        .accessibilityIdentifier("settings-import")
        .macMenuRow()
        .pinkhaHoverRow()
    }

    private func link(_ page: SettingsPage) -> some View {
        NavigationLink(value: page) { Label(page.title, systemImage: page.systemImage) }
            .accessibilityIdentifier("settings-\(page.rawValue)")
            .pinkhaHoverRow()
    }

    private func row(
        _ title: LocalizedStringKey, systemImage: String, action: @escaping () -> Void
    ) -> some View {
        Button(title, systemImage: systemImage, action: action)
            .pinkhaHoverRow()
    }
}

public extension View {
    /// Two steps before everything goes to the compost.
    func deleteAllConfirmation(isPresented: Binding<Bool>, store: PinkhaStore) -> some View {
        modifier(DeleteAllConfirmation(isPresented: isPresented, store: store))
    }
}

private struct DeleteAllConfirmation: ViewModifier {
    @Binding var isPresented: Bool
    let store: PinkhaStore
    @State private var confirmingAgain = false

    func body(content: Content) -> some View {
        content
            .alert("Delete all \(store.items.count) leaves?", isPresented: $isPresented) {
                Button("Delete All", role: .destructive) {
                    Task { @MainActor in
                        try? await Task.sleep(for: .milliseconds(300))
                        confirmingAgain = true
                    }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("This will remove all your leaves.")
            }
            .alert("Are you sure?", isPresented: $confirmingAgain) {
                Button("Yes, delete everything", role: .destructive) {
                    store.deleteAll()
                    store.deleteAllBooks()
                    store.deleteAllShelves()
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("This cannot be undone.")
            }
    }
}
