#if DEBUG
import SwiftUI

/// What only the developer's builds have. Testers' and public builds are
/// compiled without this file's contents, so nothing there can reach it.
struct SuperUserSettingsPage: View {
    @Environment(PinkhaStore.self) private var store

    var body: some View {
        @Bindable var store = store
        PinkhaForm {
            Section {
                Picker("Open library", selection: $store.inventedLibrary) {
                    Text("My library").tag(InventedLibrary?.none)
                    Text("Demo library").tag(InventedLibrary?.some(.demo))
                    Text("Empty library").tag(InventedLibrary?.some(.empty))
                }
                .pickerStyle(.inline)
                .labelsHidden()
            } header: {
                Text("Open library")
            } footer: {
                Text("Your library is closed meanwhile, and nothing in it changes. The other two stay open, even after Pinkha is closed, until you come back to yours. Choosing one again starts it afresh: what you wrote there is lost.")
            }
            Section("This version") {
                LabeledContent("Version", value: Self.info("CFBundleShortVersionString"))
                LabeledContent("Build", value: Self.info("CFBundleVersion"))
            }
            if let log = Self.notionLog {
                Section {
                    ShareLink(item: log) { Label("Share the Notion import log", systemImage: "square.and.arrow.up") }
                } footer: {
                    Text("It holds the text of the imported pages.")
                }
            }
        }
        .tint(.primary)
        .onChange(of: store.inventedLibrary) { _, _ in Haptic.toggle() }
    }

    private static func info(_ key: String) -> String {
        Bundle.main.object(forInfoDictionaryKey: key) as? String ?? "—"
    }

    /// Written by the import, in these builds only.
    private static var notionLog: URL? {
        let log = URL.documentsDirectory.appending(path: "notion-debug.log")
        return FileManager.default.fileExists(atPath: log.path) ? log : nil
    }
}
#endif
