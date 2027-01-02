import SwiftUI
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem
import BookFeature

// ── Recent strip ──────────────────────────────────────────────────────────────

/// Horizontal scroll strip displaying the most recently updated library items.
public struct RecentStrip: View {
    let items: [WorkspaceItem]
    let api: PinkhaApi?
    /// Geometry namespace for the doc-open zoom transition. Each
    /// leaf card tags itself with `.matchedTransitionSource(...)` so
    /// SwiftUI knows where the destination view should fly out of.
    let zoomNamespace: Namespace.ID
    let onDisappear: () -> Void
    /// Programmatic-push handler for leaf items — wired from the
    /// parent so each card can use a `Button` instead of
    /// `NavigationLink`. iOS 26 has a confirmed bug where multiple
    /// `NavigationLink + .contextMenu` rows inside a horizontal
    /// `ScrollView` only register the long-press on the first row.
    let onOpenLeaf: (String) -> Void
    /// Set beside the pages (`RouteLink`); `nil` pushes the book.
    var onOpenBook: ((String) -> Void)? = nil
    var onRenameLeaf: ((LeafMetaFfi) -> Void)? = nil
    var onDeleteLeaf: ((LeafMetaFfi) -> Void)? = nil
    /// Optional handler for "Add to a book" — when nil the menu
    /// item is hidden (e.g. when no DB exists yet).
    var onAddToBook: ((LeafMetaFfi) -> Void)? = nil
    /// Shelves available as targets in the "Move to shelf…" submenu.
    /// Empty array hides the submenu entirely.
    var availableShelves: [ShelfMetaFfi] = []
    /// Move-to handler — receives the leaf and the target shelf id
    /// (`nil` for the library root). When this is `nil` the submenu
    /// is also hidden.
    var onMoveLeafToShelf: ((LeafMetaFfi, String?) -> Void)? = nil
    /// Pin / unpin handler — receives the leaf and the desired
    /// pinned state. `nil` hides the Pin / Unpin entry.
    var onSetLeafPinned: ((LeafMetaFfi, Bool) -> Void)? = nil

    public var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            LazyHStack(alignment: .top, spacing: 12) {
                ForEach(items) { item in
                    if let api {
                        switch item {
                        case .leaf(let doc):
                            RecentNoteCard(
                                item: item,
                                doc: doc,
                                onOpen: { onOpenLeaf(doc.id) },
                                onRename: { onRenameLeaf?(doc) },
                                onDelete: { onDeleteLeaf?(doc) },
                                onAddToBook: onAddToBook.map { handler in
                                    { handler(doc) }
                                },
                                moveTargets: onMoveLeafToShelf == nil ? [] : availableShelves,
                                onMoveToShelf: onMoveLeafToShelf.map { handler in
                                    { shelfId in handler(doc, shelfId) }
                                },
                                isPinned: (doc.pinnedAt ?? "").isEmpty == false,
                                onTogglePin: onSetLeafPinned.map { handler in
                                    { pinned in handler(doc, pinned) }
                                }
                            )
                            .matchedTransitionSource(id: doc.id, in: zoomNamespace)
                            .id(doc.id)
                        case .book(let db):
                            Group {
                                if let onOpenBook {
                                    Button { onOpenBook(db.id) } label: { RecentCard(item: item) }
                                } else {
                                    NavigationLink(destination:
                                        BookView(bookId: db.id, api: api,
                                                     onDisappear: onDisappear)
                                            .navigationTransition(
                                                .zoom(sourceID: db.id, in: zoomNamespace))
                                    ) {
                                        RecentCard(item: item)
                                    }
                                }
                            }
                            .buttonStyle(.pinkhaPress(in: .rect(cornerRadius: 16, style: .continuous)))
                            // Pair with the destination's
                            // `.navigationTransition(.zoom(sourceID:in:))`
                            // so opening a DB from the strip flies
                            // out of the card, same vocabulary as
                            // leaves.
                            .matchedTransitionSource(id: db.id, in: zoomNamespace)
                            .id(db.id)
                        }
                    }
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 4)
        }
    }
}

/// Per-item wrapper so each card owns an independent `Button` +
/// `.contextMenu` registration. Pulling this out of `RecentStrip`'s
/// body fixed the "long-press lifts the whole strip as one" bug on
/// iOS 26 — SwiftUI registers the gesture recogniser per dedicated
/// View struct, not per `ForEach` iteration of an inline expression.
private struct RecentNoteCard: View {
    let item: WorkspaceItem
    let doc: LeafMetaFfi
    let onOpen: () -> Void
    let onRename: () -> Void
    let onDelete: () -> Void
    /// When non-nil, surfaces the "Add to a book" entry between
    /// Rename and Delete in the context menu.
    var onAddToBook: (() -> Void)? = nil
    /// Shelves listed in the "Move to shelf…" submenu. Empty hides it.
    var moveTargets: [ShelfMetaFfi] = []
    /// Move handler — `nil` shelf id means "lift back to library root".
    /// `nil` callback hides the submenu.
    var onMoveToShelf: ((String?) -> Void)? = nil
    /// Current pinned state, drives the menu label (Pin vs Unpin) and
    /// icon (`pin` vs `pin.slash`).
    var isPinned: Bool = false
    /// Toggle pin handler — takes the desired new pinned state.
    /// `nil` hides the entry.
    var onTogglePin: ((Bool) -> Void)? = nil

    public var body: some View {
        // UIKit-backed context menu — SwiftUI's `.contextMenu` has a
        // confirmed iOS 26 bug inside horizontal `ScrollView` where
        // it only registers on the first row. UIKit's
        // `UIContextMenuInteraction` (which Apple Music uses for the
        // same UX) doesn't have that quirk.
        UIKitContextMenu(
            content: { RecentCard(item: item) },
            preview: { LeafCardPreview(doc: doc) },
            menu: {
                let rename = UIAction(
                    title: "Rename",
                    image: UIImage(systemName: "pencil"),
                    handler: { _ in onRename() }
                )
                let delete = UIAction(
                    title: "Delete",
                    subtitle: String(localized: "Send to Compost — restorable"),
                    image: UIImage(systemName: "trash"),
                    attributes: .destructive,
                    handler: { _ in onDelete() }
                )
                var children: [UIMenuElement] = [rename]
                if let onTogglePin {
                    children.append(UIAction(
                        title: isPinned ? "Unpin" : "Pin",
                        image: UIImage(systemName: isPinned ? "pin.slash" : "pin"),
                        handler: { _ in onTogglePin(!isPinned) }
                    ))
                }
                if let onAddToBook {
                    children.append(UIAction(
                        title: "Add to a book",
                        image: UIImage(systemName: "tablecells.badge.ellipsis"),
                        handler: { _ in onAddToBook() }
                    ))
                }
                if let onMoveToShelf {
                    let rootAction = UIAction(
                        title: "Library root",
                        image: UIImage(systemName: "books.vertical.fill"),
                        handler: { _ in onMoveToShelf(nil) }
                    )
                    let shelfActions = moveTargets.map { shelf in
                        UIAction(
                            title: shelf.name,
                            image: UIImage(systemName: "books.vertical.fill"),
                            handler: { _ in onMoveToShelf(shelf.id) }
                        )
                    }
                    children.append(UIMenu(
                        title: "Move to shelf…",
                        image: UIImage(systemName: "arrow.uturn.right.circle"),
                        children: [rootAction] + shelfActions
                    ))
                }
                children.append(delete)
                return UIMenu(children: children)
            },
            onTapPreview: onOpen
        )
        .frame(width: 165, height: 170)
        .pinkhaHoverCard(cornerRadius: 16)
        .onTapGesture {
            Haptic.tap()
            onOpen()
        }
    }
}

/// A card in the recent strip — Notion-style with a cover image
/// (or fallback gradient) filling the top half, an icon overlapping the
/// cover/content boundary, and the title plus relative date below.
public struct RecentCard: View {
    @Environment(\.isParchment) private var isParchment
    let item: WorkspaceItem

    private let cornerRadius: CGFloat = 16
    private let coverHeight: CGFloat = 80
    private let iconSize: CGFloat = 32

    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            CoverImageView(cover: coverValue)
                .frame(height: coverHeight)
                .clipped()
            // The bottom block hosts both the overlapping icon and the
            // title/date stack. The icon is placed in an overlay so it
            // can sit half on top of the cover and half on the white
            // surface below — same trick Notion uses.
            VStack(alignment: .leading, spacing: 3) {
                Text(item.titlePlain.isEmpty ? "Untitled" : item.titlePlain)
                    .font(.pinkha(.subheadline).weight(.semibold))
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if let date = formattedRelativeDate(item.updatedAt) {
                    Text(date)
                        .font(.pinkha(.caption2))
                        .foregroundStyle(.tertiary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                Spacer(minLength: 0)
            }
            // The padding top makes room for the icon that will overlap
            // from above via the overlay below.
            .padding(.top, iconSize / 2 + 6)
            .padding(.horizontal, 12)
            .padding(.bottom, 10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .overlay(alignment: .topLeading) {
                itemIcon
                    .frame(width: iconSize, height: iconSize)
                    .padding(.leading, 10)
                    .offset(y: -iconSize / 2)
            }
        }
        .frame(width: 165, height: 170, alignment: .leading)
        .background(isParchment ? AnyShapeStyle(Color.groupedRow) : AnyShapeStyle(.background.secondary))
        .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                .strokeBorder(.separator.opacity(0.5), lineWidth: 0.5)
        )
        .shadow(color: .black.opacity(0.06), radius: 8, y: 2)
    }

    private var coverValue: String? {
        switch item {
        case .leaf(let doc):    return doc.cover
        case .book(let db): return db.cover
        }
    }

    @ViewBuilder
    private var itemIcon: some View {
        switch item {
        case .leaf(let doc):
            if let icon = doc.icon, !icon.isEmpty {
                IconView(icon: icon, textStyle: .title2, platesSymbol: true)
            } else {
                Image(systemName: "doc.text")
                    .font(.pinkha(.body).weight(.medium))
                    .foregroundStyle(.secondary)
                    .frame(width: iconSize, height: iconSize)
                    .background(Color.pinkhaSurface, in: Circle())
                    .overlay(Circle().strokeBorder(.separator.opacity(0.6), lineWidth: 0.5))
            }
        case .book(let db):
            if let icon = db.icon, !icon.isEmpty {
                IconView(icon: icon, textStyle: .title2, platesSymbol: true)
            } else {
                Image(systemName: "tablecells")
                    .font(.pinkha(.body).weight(.medium))
                    .foregroundStyle(.secondary)
                    .frame(width: iconSize, height: iconSize)
                    .background(Color.pinkhaSurface, in: Circle())
                    .overlay(Circle().strokeBorder(.separator.opacity(0.6), lineWidth: 0.5))
            }
        }
    }
}

// ── Long-press preview card ───────────────────────────────────────────────────

/// Apple-Music-style floating card shown when the user long-presses
/// a leaf row. Larger, more deliberate than the list row — the title
/// reads loud, the icon anchors the eye. Sits over a frosted
/// background while the contextMenu's actions slide up underneath.
public struct LeafCardPreview: View {
    let doc: LeafMetaFfi

    private let iconSize: CGFloat = 44

    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            // Cover image (or fallback gradient) on top, exactly
            // like the RecentCard pattern — Notion-style framing.
            CoverImageView(cover: doc.cover)
                .frame(height: 140)
                .clipped()

            VStack(alignment: .leading, spacing: 6) {
                Text(doc.titlePlain.isEmpty ? "Untitled" : doc.titlePlain)
                    .font(.pinkha(.title3).weight(.semibold))
                    .lineLimit(2)
                if let date = formattedRelativeDate(doc.updatedAt) {
                    Text(date)
                        .font(.pinkha(.footnote))
                        .foregroundStyle(.tertiary)
                        .lineLimit(1)
                }
            }
            .padding(.top, iconSize / 2 + 10)
            .padding(.horizontal, 16)
            .padding(.bottom, 18)
            .frame(maxWidth: .infinity, alignment: .leading)
            .overlay(alignment: .topLeading) {
                // Icon overlapping the cover/content boundary,
                // matching the RecentCard treatment.
                Group {
                    if let icon = doc.icon, !icon.isEmpty {
                        IconView(icon: icon, size: 30)
                    } else {
                        Image(systemName: "doc.text")
                            .font(.pinkha(.title2).weight(.medium))
                            .foregroundStyle(.secondary)
                    }
                }
                .frame(width: iconSize, height: iconSize)
                .background(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(Color(uiColor: .secondarySystemGroupedBackground))
                )
                .padding(.leading, 16)
                .offset(y: -iconSize / 2)
            }
        }
        .frame(width: 240)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
    }
}
