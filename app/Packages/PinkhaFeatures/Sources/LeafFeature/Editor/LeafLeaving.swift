import SwiftUI
import PinkhaCore

/// Whether the page on screen is only being glimpsed: a curl mounts the
/// arriving leaf as soon as it starts, and brings the first one back when
/// the finger lets the page fall.
///
/// A class, not a value handed down: the leaf that leaves reads it from its
/// `onDisappear`, after the last time its `body` ran.
@MainActor
@Observable
public final class PageGlimpse {
    var isActive = false
    public init() {}
}

extension LeafView {
    /// « Lock a leaf when leaving it »: called when anything takes the leaf
    /// off the screen — back, page turn, another tab, a sub-page — and when
    /// the app goes to the background. A curl that falls back has left
    /// nothing, and a leaf that keeps its card in Recents is not left yet:
    /// closing the card locks it.
    func lockIfLeft() {
        guard settings.locksLeafOnLeaving, glimpse?.isActive != true else { return }
        if settings.showsRecentsTab, recents?.holds(leaf: vm.leafId) == true { return }
        vm.lockOnLeaving()
    }

    /// What is being typed is written first: the leaf can come back whole
    /// from the Compost.
    func deleteAndLeave() {
        Haptic.warning()
        vm.markDeleted()
        let leaf = vm.leafId
        let store = store
        dismiss()
        store.delete(id: leaf)
    }
}

/// « Full text when locked »: reader mode, shortly after the leaf is locked
/// or opens locked, and the normal view back as soon as it is unlocked or
/// left.
struct FullTextWhenLockedModifier: ViewModifier {
    /// Long enough to see the lock close, or the leaf arrive. The author's
    /// choice (2026-12-23), after trying 250.
    static let delay: Duration = .seconds(1)

    let vm: LeafViewModel
    /// Set by `LeafPager`; `nil` for a leaf that turns no page.
    let glimpse: PageGlimpse?

    @Environment(AppSettings.self) private var settings
    @Environment(ReaderMode.self) private var readerMode

    private var isGlimpsed: Bool { glimpse?.isActive ?? false }

    /// What the `.task` below answers to: it starts over on any change.
    private struct Situation: Equatable {
        let locked: Bool
        let glimpsed: Bool
    }

    func body(content: Content) -> some View {
        content
            .onDisappear {
                // In a book the next page decides (`.task` below), so the
                // chrome does not flash between two locked leaves; the pager
                // speaks for the last one.
                if glimpse == nil { readerMode.leafLeft(vm.leafId) }
            }
            .onChange(of: vm.locked) { wasLocked, isLocked in
                if wasLocked, !isLocked { readerMode.leafUnlocked() }
            }
            .task(id: Situation(locked: vm.locked, glimpsed: isGlimpsed)) {
                guard !isGlimpsed else { return }
                guard vm.locked else {
                    readerMode.unlockedLeafArrived()
                    return
                }
                guard settings.readsLockedLeavesInFullText else { return }
                let unlock = { @MainActor [weak vm] in vm?.saveLocked(false) ?? () }
                readerMode.lockedLeafArrived(vm.leafId, unlock: unlock)
                try? await Task.sleep(for: Self.delay)
                guard !Task.isCancelled else { return }
                readerMode.activateAutomatically(for: vm.leafId, unlock: unlock)
            }
    }
}
