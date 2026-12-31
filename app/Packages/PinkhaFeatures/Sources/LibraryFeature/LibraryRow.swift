import SwiftUI
import PinkhaCore
import PinkhaDesignSystem

// ── Library row + date formatting ──────────────────────────────────────────

/// Shared ISO-to-relative-date helper used by `LibraryRow`,
/// `RecentCard` and `LeafCardPreview`. Kept at file scope so the
/// UIKit hosting controller (in `UIKitContextMenu`) can reuse it
/// without instantiating the surrounding struct. Delegates parsing to
/// `parsePinkhaDate` so every input shape (full RFC 3339, bare
/// `yyyy-MM-dd`, Notion-style) is handled the same way everywhere.
func formattedRelativeDate(_ iso: String) -> String? {
    guard let date = parsePinkhaDate(iso) else { return nil }
    return date.formatted(.relative(presentation: .named, unitsStyle: .abbreviated))
}

/// A row in the unified library list.
public struct LibraryRow: View {
    public init(item: WorkspaceItem,
                displayDateIso: String? = nil,
                store: PinkhaStore? = nil,
                style: LeafRowLabel.Style = .row) {
        self.style = style
        self.item = item
        self.displayDateIso = displayDateIso
        self.store = store
    }
    private let style: LeafRowLabel.Style
    public let item: WorkspaceItem
    /// ISO date shown under the title. Defaults to `updatedAt` (the
    /// historical behaviour) but callers can override — `LibraryView`
    /// passes `createdAt` when the user sorts by Created so the visible
    /// timestamp matches the active sort key.
    public var displayDateIso: String? = nil
    /// Optional store reference. When provided, leaves get a "Move to
    /// shelf…" context menu (long-press). Passed `nil` from contexts
    /// where the move action doesn't apply (e.g. UIKit hosting previews).
    public var store: PinkhaStore? = nil

    public var body: some View {
        rowContent
            // The Mac's list draws rows tight to their text: without more
            // room the date touches the separator once the text grows.
            .padding(.vertical, UIDevice.current.userInterfaceIdiom == .mac ? MacTextSize.metric(6) : 2)
            // Drag&drop disabled : neither the new Transferable
            // `.dropDestination` nor the legacy `.onDrop` work reliably
            // inside a `List` on iOS (FB12980427), and a UIKit wrap
            // imposes too much rewrite. The long-press "Move to shelf…"
            // menu below covers the same intent.
            .modifier(LeafMoveMenuModifier(item: item, store: store))
    }

    @ViewBuilder
    private var rowContent: some View {
        HStack(spacing: 12) {
            LeafRowLabel(icon: icon, symbolWithoutIcon: symbolWithoutIcon,
                         title: item.titlePlain, dateIso: displayDateIso ?? item.updatedAt, style: style)
            if hasConflictVersions {
                // A discreet dot, never an alert (§ 4.2): the choice is
                // made in the leaf.
                Image(systemName: "circle.fill")
                    .font(.system(size: 8))
                    .foregroundStyle(.primary)
                    .accessibilityLabel(Text("Has other versions"))
            }
            if isPlaceholder {
                Image(systemName: "icloud.and.arrow.down")
                    .foregroundStyle(.secondary)
                    .accessibilityLabel(Text("In iCloud, not downloaded yet"))
            }
        }
        // A vault leaf whose file is still in iCloud: listed, greyed out,
        // never hidden (PHASE-2-VAULT-APP § 3.2). Opening it asks for it.
        .opacity(isPlaceholder ? 0.5 : 1)
    }

    private var hasConflictVersions: Bool {
        guard case .leaf(let doc) = item, let store else { return false }
        return store.conflictedLeafIds.contains(doc.id)
    }

    private var isPlaceholder: Bool {
        guard case .leaf(let doc) = item, let store else { return false }
        return store.unavailableLeafIds.contains(doc.id)
    }

    private var icon: String? {
        switch item {
        case .leaf(let leaf): leaf.icon
        case .book(let book): book.icon
        }
    }

    private var symbolWithoutIcon: String {
        switch item {
        case .leaf: "doc.text"
        case .book: "tablecells"
        }
    }

    /// Attaches a `Move to shelf…` long-press menu on leaves when a
    /// `store` is available. Books get nothing. The submenu lists every
    /// shelf — picking one calls `moveLeafToShelf`; picking "Library
    /// root" un-files the leaf.
    private struct LeafMoveMenuModifier: ViewModifier {
        let item: WorkspaceItem
        let store: PinkhaStore?

        func body(content: Content) -> some View {
            if case .leaf(let doc) = item, let store {
                content.contextMenu {
                    Menu {
                        Button {
                            store.moveLeafToShelf(leafId: doc.id, shelfId: nil)
                            store.load()
                        } label: {
                            Label("Library root", systemImage: "books.vertical.fill")
                        }
                        Divider()
                        let shelves = store.listShelves()
                        if shelves.isEmpty {
                            Text("No shelves yet")
                        } else {
                            ForEach(shelves, id: \.id) { shelf in
                                Button {
                                    store.moveLeafToShelf(leafId: doc.id, shelfId: shelf.id)
                                    store.load()
                                } label: {
                                    Label(shelf.name, systemImage: "books.vertical.fill")
                                }
                            }
                        }
                    } label: {
                        Label("Move to shelf…", systemImage: "arrow.uturn.right.circle")
                    }
                }
            } else {
                content
            }
        }
    }
}
