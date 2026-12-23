import SwiftUI
import PinkhaFFI
import PinkhaDesignSystem

/// What the Books tab sorts on. The order itself is computed in Rust
/// (`list_books_sorted`); this enum is the menu's vocabulary and the value
/// `@AppStorage` keeps between launches.
public enum BooksSortKey: String, CaseIterable, Identifiable, Sendable, SortMenuKey {
    case manual, name, createdAt, updatedAt, publishedAt

    public static let `default`: BooksSortKey = .updatedAt

    public var id: String { rawValue }

    public var label: LocalizedStringKey {
        switch self {
        case .manual:      "Manual"
        case .name:        "Name"
        case .createdAt:   "Created"
        case .updatedAt:   "Updated"
        case .publishedAt: "Published"
        }
    }

    /// The Library's symbols, so one key looks the same in both tabs.
    public var systemImage: String {
        switch self {
        case .manual:      "hand.draw"
        case .name:        "textformat"
        case .createdAt:   "calendar.badge.plus"
        case .updatedAt:   "calendar"
        case .publishedAt: "paperplane"
        }
    }

    public var ffi: BookSortKeyFfi {
        switch self {
        case .manual:      .manual
        case .name:        .name
        case .createdAt:   .created
        case .updatedAt:   .updated
        case .publishedAt: .published
        }
    }

    /// Only a hand-made order can be dragged: under any other key, the next
    /// load would put a dragged row straight back.
    public var allowsReordering: Bool { self == .manual }

    /// A hand-made order has no direction to choose.
    public var hasDirection: Bool { self != .manual }

    /// The date under a book's title: the one the list is sorted by, as in
    /// the Library. Name and Manual have none of their own and show the
    /// last change.
    public func displayDate(of book: BookMetaFfi) -> String {
        switch self {
        case .createdAt:   book.createdAt
        case .publishedAt: book.publishedAt
        case .updatedAt, .name, .manual: book.updatedAt
        }
    }
}
