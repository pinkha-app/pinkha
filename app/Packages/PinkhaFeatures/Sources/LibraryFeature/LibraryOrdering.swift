import SwiftUI
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem

/// How a list of leaves and books is ordered and grouped: the Library's
/// « All » list and a shelf's leaves share it, so the same menu choice gives
/// the same order on both pages.
enum LibraryOrdering {

    /// Name and dates are ordered by Rust, with the Books tab's rule:
    /// instants for dates (a bare day starts at the reader's midnight) and
    /// one tie-breaker for equal keys — creation instant, manual order, id,
    /// in the sort's direction (#526).
    @MainActor
    static func sorted(_ items: [WorkspaceItem],
                       by key: LibraryView.SortKey,
                       ascending: Bool,
                       arrangement: String = "",
                       api: PinkhaApi?,
                       recentlyViewed: [String]) -> [WorkspaceItem] {
        let rustKey: BookSortKeyFfi?
        switch key {
        case .manual:
            return inOrder(of: try? api?.arrangeLibraryItems(
                items: items.map(\.orderItem), arrangement: Arrangement.ids(arrangement)), items)
        case .name:        rustKey = .name
        case .createdAt:   rustKey = .created
        case .updatedAt:   rustKey = .updated
        case .publishedAt: rustKey = .published
        case .lastOpened:  rustKey = nil
        }
        if let rustKey {
            return inOrder(of: try? api?.orderLibraryItems(
                items: items.map(\.orderItem), key: rustKey, ascending: ascending), items)
        }
        // Last opened is an in-memory MRU list, not data: presentation.
        // Lower MRU index = more recently opened; ascending means "oldest
        // opened first". Never-opened items (.max) sink to the end, and
        // ties keep their id order so the list never flickers.
        let openedAt = mruIndex(recentlyViewed)
        return items.sorted { a, b in
            let (oa, ob) = (openedAt[a.id] ?? .max, openedAt[b.id] ?? .max)
            if oa != ob { return ascending ? oa > ob : oa < ob }
            return a.id < b.id
        }
    }

    private static func inOrder(of ids: [String]?, _ items: [WorkspaceItem]) -> [WorkspaceItem] {
        guard let ids else { return items }
        let byId = Dictionary(items.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        return ids.compactMap { byId[$0] }
    }

    /// `items`, already sorted, cut into sections. `.none` gives a single
    /// header-less group so the list renders the same way either way.
    static func grouped(_ items: [WorkspaceItem],
                        by key: LibraryView.GroupBy,
                        ascending: Bool,
                        recentlyViewed: [String]) -> [LibraryView.ItemGroup] {
        switch key {
        case .none:
            return [LibraryView.ItemGroup(id: "all", title: nil, items: items)]
        case .name:
            let buckets = Dictionary(grouping: items) { item -> String in
                let first = item.titlePlain.trimmingCharacters(in: .whitespaces).first
                guard let c = first else { return "#" }
                return c.isLetter ? String(c).uppercased() : "#"
            }
            // The sort direction the user picks for items also drives the
            // header order, so the screen reads one way.
            let keys = buckets.keys.sorted(by: ascending ? (<) : (>))
            return keys.map { key in
                LibraryView.ItemGroup(id: key, title: key, items: buckets[key] ?? [])
            }
        case .createdAt, .updatedAt, .publishedAt, .lastOpened:
            let groups = bucketByDate(items, key: key, openedAt: mruIndex(recentlyViewed))
            // The natural bucket order is recency-first (Today → Older):
            // ascending reads it the other way.
            return ascending ? groups.reversed() : groups
        }
    }

    /// The date shown under a row: the one the list is sorted by. Name and
    /// last opened have no date of their own, so they show the last change.
    static func displayDate(of item: WorkspaceItem, sortedBy key: LibraryView.SortKey) -> String {
        switch key {
        case .createdAt:   return item.createdAt
        case .updatedAt:   return item.updatedAt
        case .publishedAt: return item.publishedAt
        case .manual, .name, .lastOpened: return item.updatedAt
        }
    }

    private static func mruIndex(_ recentlyViewed: [String]) -> [String: Int] {
        Dictionary(recentlyViewed.enumerated().map { ($1, $0) },
                   uniquingKeysWith: { first, _ in first })
    }

    /// Today / Yesterday / This week / This month / Older, keeping the
    /// order items arrive in. Empty buckets are dropped.
    private static func bucketByDate(_ items: [WorkspaceItem],
                                     key: LibraryView.GroupBy,
                                     openedAt: [String: Int]) -> [LibraryView.ItemGroup] {
        let now = Date()
        let cal = Calendar.current
        let weekAgo = cal.date(byAdding: .day, value: -7, to: now)
        let monthAgo = cal.date(byAdding: .day, value: -30, to: now)

        func dateFor(_ item: WorkspaceItem) -> Date? {
            switch key {
            case .createdAt:   return parsePinkhaDate(item.createdAt)
            case .updatedAt:   return parsePinkhaDate(item.updatedAt)
            case .publishedAt: return parsePinkhaDate(item.publishedAt)
            case .lastOpened:
                // No wall-clock time is kept for an open: what was opened
                // lately goes into Today, the rest into Older.
                if openedAt[item.id] != nil { return now }
                return Date.distantPast
            default: return nil
            }
        }

        var today: [WorkspaceItem] = []
        var yesterday: [WorkspaceItem] = []
        var thisWeek: [WorkspaceItem] = []
        var thisMonth: [WorkspaceItem] = []
        var older: [WorkspaceItem] = []

        for item in items {
            guard let date = dateFor(item) else { older.append(item); continue }
            if cal.isDateInToday(date) { today.append(item) }
            else if cal.isDateInYesterday(date) { yesterday.append(item) }
            else if let weekAgo, date > weekAgo { thisWeek.append(item) }
            else if let monthAgo, date > monthAgo { thisMonth.append(item) }
            else { older.append(item) }
        }

        let groups: [(String, [WorkspaceItem])] = [
            ("Today",      today),
            ("Yesterday",  yesterday),
            ("This week",  thisWeek),
            ("This month", thisMonth),
            ("Older",      older),
        ]
        return groups.compactMap { (title, items) in
            items.isEmpty ? nil : LibraryView.ItemGroup(id: title, title: title, items: items)
        }
    }
}

/// « Sort by », « Order » and « Group by », to put inside a `Menu`: the
/// Library's toolbar menu and a shelf's.
struct LibrarySortMenuSections: View {
    @Binding var sortKey: LibraryView.SortKey
    @Binding var ascending: Bool
    @Binding var groupBy: LibraryView.GroupBy
    let accent: Color

    var body: some View {
        SortMenuSections(key: $sortKey, ascending: $ascending, showsOrder: sortKey != .manual, accent: accent)
        Section("Group by") {
            ForEach(LibraryView.GroupBy.allCases) { key in
                MenuChoice(isSelected: groupBy == key) { groupBy = key } label: {
                    SortMenuOption(label: key.label, systemImage: key.systemImage,
                                   isSelected: groupBy == key, accent: accent)
                }
            }
        }
    }
}

/// The order made by hand on one screen, as one preference: the devices
/// exchange it with the sort it goes with.
enum Arrangement {
    static func ids(_ stored: String) -> [String] {
        stored.split(separator: ",").map(String.init)
    }

    static func stored(_ ids: [String]) -> String {
        ids.joined(separator: ",")
    }

    /// What `stored` becomes once a row of `shown` is dropped elsewhere.
    @MainActor
    static func moving(
        _ shown: [WorkspaceItem], from source: IndexSet, to destination: Int, in stored: String, api: PinkhaApi?
    ) -> String {
        var moved = shown.map(\.id)
        moved.move(fromOffsets: source, toOffset: destination)
        guard let result = try? api?.rearrangeLibraryItems(arrangement: ids(stored), shown: moved) else { return stored }
        return Self.stored(result)
    }
}
