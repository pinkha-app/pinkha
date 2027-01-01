import Testing
import Foundation
import UIKit
import PinkhaFFI
@testable import BookFeature
@testable import PinkhaDesignSystem

/// The Books tab's sort vocabulary: pure Swift, no FFI call.
@Suite("BooksSortKey")
struct BooksSortKeyTests {

    private let book = BookMetaFfi(
        id: "b", titlePlain: "Journal", titleJson: "[]", cover: nil, icon: nil,
        updatedAt: "2026-03-01T00:00:00Z", createdAt: "2026-01-01T00:00:00Z",
        publishedAt: "2026-02-01T00:00:00Z", manualOrder: nil)

    @Test func theDateUnderATitleIsTheOneTheListIsSortedBy() {
        #expect(BooksSortKey.createdAt.displayDate(of: book) == book.createdAt)
        #expect(BooksSortKey.updatedAt.displayDate(of: book) == book.updatedAt)
        #expect(BooksSortKey.publishedAt.displayDate(of: book) == book.publishedAt)
    }

    @Test func nameAndManualShowTheLastChange() {
        #expect(BooksSortKey.name.displayDate(of: book) == book.updatedAt)
        #expect(BooksSortKey.manual.displayDate(of: book) == book.updatedAt)
    }

    @Test func onlyManualCanBeDraggedAndOnlyManualHasNoDirection() {
        for key in BooksSortKey.allCases {
            #expect(key.allowsReordering == (key == .manual))
            #expect(key.hasDirection == (key != .manual))
        }
    }

    @Test func theIconIsFilledOnlyWhileTheListIsSorted() {
        for place in SortMenuIcon.Place.allCases {
            let (sorted, byHand) = (SortMenuIcon.symbol(isSorted: true, in: place),
                                    SortMenuIcon.symbol(isSorted: false, in: place))
            #expect(sorted == byHand + ".fill")
            #expect(UIImage(systemName: sorted) != nil && UIImage(systemName: byHand) != nil)
        }
    }

    @Test func everyKeyMapsToItsOwnRustKey() {
        let mapped = BooksSortKey.allCases.map(\.ffi)
        #expect(mapped == [.manual, .name, .created, .updated, .published])
    }

    @Test func aStoredValueFromAnotherVersionFallsBackToTheDefault() {
        #expect(BooksSortKey(rawValue: "lastOpened") == nil)
        #expect(BooksSortKey.default == .updatedAt)
    }

    @Test func theMenuListsManualFirstWithTheLibrarysSymbols() {
        #expect(BooksSortKey.allCases.first == .manual)
        #expect(BooksSortKey.manual.systemImage == "hand.draw")
        #expect(BooksSortKey.publishedAt.systemImage == "paperplane")
    }
}
