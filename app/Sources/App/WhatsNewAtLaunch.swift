import PinkhaComposer
import PinkhaCore
import SwiftUI

extension EnvironmentValues {
    /// The opening screen has gone: something may now be shown over the app.
    @Entry var hasOpened = false
}

/// Shows what an update brings, once, the first time the app opens after it.
struct WhatsNewAtLaunch: ViewModifier {
    let composer: Composer
    let store: PinkhaStore
    let settings: AppSettings

    @Environment(\.hasOpened) private var hasOpened
    @State private var update: AppUpdate?
    private let memory = WhatsNewMemory()

    func body(content: Content) -> some View {
        content
            .task(id: hasOpened) {
                guard hasOpened, Self.mayInterrupt, await libraryIsKnown() else { return }
                guard let unread = memory.unread(AppUpdate.newest, hasUsedPinkhaBefore: !store.items.isEmpty) else {
                    return memory.markSeen(AppUpdate.newest)
                }
                // Told at the next launch instead: the reader is already busy,
                // or has worse news to read.
                guard isAtRest else { return }
                update = unread
            }
            .sheet(item: $update, onDismiss: { memory.markSeen(AppUpdate.newest) }) { update in
                WhatsNewPage(update: update) { self.update = nil }
                    .environment(settings)
                    .preferredColorScheme(settings.appearance.colorScheme)
                    .pinkhaMacPageSheet()
            }
    }

    /// A library in files opens after the app does.
    private func libraryIsKnown() async -> Bool {
        for _ in 0..<50 {
            if store.api != nil, !store.isVaultMode || !memory.isEmpty || !store.items.isEmpty { return true }
            try? await Task.sleep(for: .milliseconds(200))
            if Task.isCancelled { return false }
        }
        return false
    }

    private var isAtRest: Bool {
        if case .libraryVanished = store.launchVerdict { return false }
        guard case .root = composer.currentContext else { return false }
        return composer.pendingOpenLeaf == nil && !composer.showingSettings && !composer.showingBackup
            && !composer.showingCreateLeaf && store.errorMessage == nil
    }

    /// Tests and store pictures open on the app itself.
    private static var mayInterrupt: Bool {
        let arguments = ProcessInfo.processInfo.arguments
        if arguments.contains("--ui-test-whats-new") { return true }
        return !arguments.contains { $0.hasPrefix("--ui-test") || $0 == "--store-screenshots" }
            && ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil
    }
}
