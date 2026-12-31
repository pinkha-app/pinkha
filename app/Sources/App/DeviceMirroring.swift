import SwiftUI
import LeafFeature
import PinkhaCore

/// When the Mac and the iPhone show each other what they show: on opening
/// the library, when its files change, every few seconds while in front, and
/// on leaving.
struct DeviceMirroring: ViewModifier {
    private static let interval: Duration = .seconds(5)

    let store: PinkhaStore
    let settings: AppSettings
    let tabManager: TabManager
    @Environment(\.scenePhase) private var scenePhase

    func body(content: Content) -> some View {
        content
            // A Mac window that is visible but not in front must follow too.
            .task(id: scenePhase != .background) {
                while scenePhase != .background, !Task.isCancelled {
                    mirror()
                    try? await Task.sleep(for: Self.interval)
                }
            }
            .onChange(of: store.vaultStatus) { mirror() }
            .onChange(of: store.vaultChange) { mirror() }
            .onChange(of: scenePhase) { _, phase in
                guard phase == .background else { return }
                mirror()
                // Stale from now on: the others go on without this device.
                store.mirrorIsCurrent = false
            }
            .onChange(of: store.mirroredPreferencesGeneration) {
                settings.reload()
                tabManager.reloadRecentlyViewed()
                store.forgetMirroredPreferences(recentStripKey: tabManager.recentlyViewedStorageKey)
            }
    }

    private func mirror() {
        store.mirrorDevices(recentStripKey: tabManager.recentlyViewedStorageKey)
    }
}
