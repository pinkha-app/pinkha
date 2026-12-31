import SwiftUI
import PinkhaFFI

// ── Safari-style tab manager ───────────────────────────────────────────────

/// Holds the user's currently-open leaves the way Safari holds its
/// tabs : each tab carries a long-lived `LeafViewModel`, so its
/// in-memory state (title draft, scroll-driven preferences, undo
/// history, pending burst, etc.) survives navigation pops and tab
/// switches. Opening the same doc twice reuses its tab and brings it
/// to the front of the list (MRU ordering).
///
/// Closing happens via the switcher (swipe-left on a card) or
/// explicitly through `close(leafId:)` — back-navigation in the editor
/// does NOT close the tab, matching Safari's behaviour.
///
/// The open-tab list persists across app launches in `UserDefaults`,
/// but VMs are only constructed lazily as docs are first opened in
/// the current session, so cold launches don't pay the cost of
/// instantiating every persisted tab up-front.
@MainActor
@Observable
public final class TabManager {
    /// Observed list of open tabs — driven by the switcher and the
    /// few other views that need to react to opens/closes. Mutated
    /// **asynchronously** (via `Task @MainActor`) to avoid triggering
    /// an Observation feedback loop : NavigationLink eagerly
    /// constructs its destination during view body evaluation, which
    /// is the exact moment any synchronous mutation to an observed
    /// property would re-publish and re-render again, etc.
    public private(set) var openTabs: [LeafTab] = []

    /// In-process VM cache. Returns the same VM for the same leafId on
    /// every call within a session, so back/forward navigation reuses
    /// the same in-memory state. `@ObservationIgnored` — reads from
    /// view body don't trigger re-renders and we don't want SwiftUI
    /// to dirty-mark this map.
    @ObservationIgnored private var vmCache: [String: LeafViewModel] = [:]

    /// MRU list of every leafId the user has *opened* this session (or
    /// across sessions thanks to `persist()`). Unlike `openTabs`, an
    /// entry stays here after the tab is closed — the home's "Recent"
    /// strip reads it so the user sees what they actually consulted
    /// recently, not what was most recently modified.
    public private(set) var recentlyViewed: [String] = []
    @ObservationIgnored private let recentlyViewedCapacity = 50

    /// Which library the lists belong to: `nil` for the classic one,
    /// `vault.<key>` for a vault. Each keeps its own persisted lists — a
    /// leaf id of one library means nothing in the other.
    @ObservationIgnored private var libraryScope: String?
    private var persistenceKey: String { scoped("com.pinkha.openTabs.v1") }
    private var recentlyViewedKey: String { scoped("com.pinkha.recentlyViewed.v1") }
    /// Where the Recent strip of the open library is kept, for the mirror.
    public var recentlyViewedStorageKey: String { recentlyViewedKey }

    /// Another device's strip was written there.
    public func reloadRecentlyViewed() {
        recentlyViewed = UserDefaults.standard.array(forKey: recentlyViewedKey) as? [String] ?? []
    }

    private func scoped(_ key: String) -> String {
        libraryScope.map { "\(key).\($0)" } ?? key
    }

    /// Moves to another library (PHASE-2-VAULT-APP § 6.1): drops every tab
    /// and view model of the current one — without persisting the empty
    /// lists over its own — and loads the other's recently viewed.
    public func switchLibrary(scope: String?) {
        guard scope != libraryScope else { return }
        libraryScope = scope
        openTabs.removeAll()
        vmCache.removeAll()
        recentlyViewed = UserDefaults.standard.array(forKey: recentlyViewedKey) as? [String] ?? []
    }

    public init() {
        if let saved = UserDefaults.standard.array(forKey: recentlyViewedKey) as? [String] {
            recentlyViewed = saved
        }
    }

    /// Returns the live VM for `leafId`, creating one on first access.
    /// **No side effect on `openTabs`** — call this from view bodies
    /// (NavigationLink destinations are evaluated eagerly, so a side
    /// effect here would re-add tabs the user just closed). Use
    /// `markOpened(leafId:)` from an explicit user action when you
    /// want the doc to appear in the switcher.
    @discardableResult
    public func open(leafId: String, api: PinkhaApi) -> LeafViewModel {
        if let cached = vmCache[leafId] { return cached }
        let vm = LeafViewModel(leafId: leafId, api: api)
        // Eager load on first creation. Without this, when something
        // wipes the cache while a LeafView is still on the nav
        // stack, the navigationDestination's next evaluation hands the
        // editor a fresh empty VM whose `.onAppear` (and thus `load()`)
        // never refires — the user sees "Untitled" + blank content and
        // any keystroke saves the EMPTY state back over the real doc,
        // wiping the original. Loading here keeps the VM consistent
        // with disk no matter who triggers the (re)creation.
        vm.load()
        vmCache[leafId] = vm
        return vm
    }

    /// Explicitly marks `leafId` as an open tab in the switcher. Call
    /// from an explicit user action (tap on a doc in the list, push
    /// triggered by `pendingOpenLeaf`, etc.), NOT from view-body
    /// evaluation. Safe to call from inside `withAnimation` blocks.
    public func markOpened(leafId: String, api: PinkhaApi) {
        // Ensure the VM exists (no-op if cached).
        _ = open(leafId: leafId, api: api)
        openTabs.removeAll { $0.leafId == leafId }
        openTabs.insert(LeafTab(leafId: leafId,
                                     vm: vmCache[leafId]!), at: 0)
        // Bump to the front of the recently-viewed MRU. Survives
        // close — the home's "Recent" strip reads from this.
        markRecentlyViewed(id: leafId)
    }

    /// MRU-only push : adds `id` to the `recentlyViewed` list without
    /// touching `openTabs` or `vmCache`. Used by `BookView` to
    /// surface freshly-opened books in the Library home Recent strip
    /// without creating a phantom leaf tab for them.
    public func markRecentlyViewed(id: String) {
        recentlyViewed.removeAll { $0 == id }
        recentlyViewed.insert(id, at: 0)
        if recentlyViewed.count > recentlyViewedCapacity {
            recentlyViewed.removeLast(recentlyViewed.count - recentlyViewedCapacity)
        }
        persist()
    }

    /// The leaf's last card in Recents is gone: its working memory goes with
    /// it, locked first if the reader asked for it.
    public func cardClosed(leafId: String, locking: Bool, api: PinkhaApi?) {
        if locking, let api { open(leafId: leafId, api: api).lockOnLeaving() }
        openTabs.removeAll { $0.leafId == leafId }
        vmCache[leafId] = nil
        persist()
    }

    /// Files of the vault changed elsewhere (PHASE-2-VAULT-APP § 3.5): the
    /// open editors of those leaves reload, unless the user is typing.
    public func vaultFilesChanged(leafIds: Set<String>) {
        for (id, vm) in vmCache where leafIds.contains(id) {
            vm.reloadAfterExternalChange()
        }
    }

    private func persist() {
        let ids = openTabs.map(\.leafId)
        UserDefaults.standard.set(ids, forKey: persistenceKey)
        UserDefaults.standard.set(recentlyViewed, forKey: recentlyViewedKey)
    }
}

/// One Safari-like tab. The id matches `leafId` so navigation paths
/// and switcher selections can address a tab without juggling two
/// identifiers.
public struct LeafTab: Identifiable, Equatable {
    public var id: String { leafId }
    public let leafId: String
    public let vm: LeafViewModel

    public static func == (lhs: LeafTab, rhs: LeafTab) -> Bool {
        lhs.leafId == rhs.leafId
    }
}
