import Foundation
import PinkhaFFI

/// A unified library item — either a leaf or a book. Used by the
/// home strip, search results, the tab switcher, and anything else
/// that needs to render leaves and books in the same surface.
public enum WorkspaceItem: Identifiable, Sendable {
    case leaf(LeafMetaFfi)
    case book(BookMetaFfi)

    public var id: String {
        switch self { case .leaf(let d): return d.id; case .book(let db): return db.id }
    }
    public var titlePlain: String {
        switch self { case .leaf(let d): return d.titlePlain; case .book(let db): return db.titlePlain }
    }
    public var updatedAt: String {
        switch self { case .leaf(let d): return d.updatedAt; case .book(let db): return db.updatedAt }
    }
    public var createdAt: String {
        switch self { case .leaf(let d): return d.createdAt; case .book(let db): return db.createdAt }
    }
    /// Effective publish date — manual override on the leaf when set,
    /// `createdAt` otherwise. A book's is computed in Rust: the latest
    /// publish date among its rows, its creation while it has none — the
    /// same date the Books tab sorts on.
    public var publishedAt: String {
        switch self {
        case .leaf(let d):
            return d.publishedAt.isEmpty ? d.createdAt : d.publishedAt
        case .book(let db):
            return db.publishedAt.isEmpty ? db.createdAt : db.publishedAt
        }
    }
    public var isBook: Bool { if case .book = self { return true }; return false }

    /// Hand-made position: the leaf's in the Library, the book's in the
    /// Books tab. Part of the sorts' tie-breaker (#526).
    public var manualOrder: Int32? {
        switch self {
        case .leaf(let d): return d.manualOrder
        case .book(let db): return db.manualOrder
        }
    }

    /// What Rust's Library sort needs to know about this item.
    public var orderItem: LibraryOrderItemFfi {
        LibraryOrderItemFfi(
            id: id, title: titlePlain, createdAt: createdAt, updatedAt: updatedAt,
            publishedAt: publishedAt, manualOrder: manualOrder)
    }
}
