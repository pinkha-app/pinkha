import Foundation
import PinkhaFFI

/// Cards for the UI tests and the screenshots of the Recents tab, on the
/// invented library of `--store-screenshots`.
///
/// `--ui-test-recents`: the demo leaves in the main group and in two named
/// ones, the first card of each being read. `--ui-test-recents 300`: that
/// many short leaves in the main group, to scroll through.
/// `--ui-test-recents short-names`: empty groups with names of two and three
/// letters.
enum RecentsSeed {
    static func plantIfAsked(in api: PinkhaApi) throws {
        let args = ProcessInfo.processInfo.arguments
        guard let flag = args.firstIndex(of: "--ui-test-recents") else { return }
        let next = args.indices.contains(flag + 1) ? args[flag + 1] : ""
        if next == "short-names" {
            try plantShortNames(in: api)
        } else if args.indices.contains(flag + 1), let count = Int(args[flag + 1]) {
            try plant(count, in: api)
        } else {
            try plantGroups(in: api)
        }
    }

    private static func plantShortNames(in api: PinkhaApi) throws {
        let main = try api.recents().currentGroupId
        for name in ["lol", "ok"] { _ = try api.changeRecents(change: .addGroup(name: name)) }
        _ = try api.changeRecents(change: .selectGroup(groupId: main))
    }

    private static func plantGroups(in api: PinkhaApi) throws {
        // The fullest pages first: a card shows its leaf.
        let lengths = try api.listLeaves().map { ($0, try api.getLeafJson(id: $0.id).count) }
        let leaves = lengths.sorted { $0.1 > $1.1 }.map(\.0)
        func open(_ part: some Sequence<LeafMetaFfi>) throws {
            let part = Array(part)
            for leaf in part { _ = try api.openRecent(leafId: leaf.id) }
            if let first = part.first { _ = try api.openRecent(leafId: first.id) }
        }
        let main = try api.recents().currentGroupId
        try open(leaves.prefix(7))
        for (name, part) in [("Garden", leaves.dropFirst(5).prefix(4)), ("Evening reading", leaves.dropFirst(8).prefix(3))] {
            let known = Set(try api.recents().groups.map(\.id))
            let after = try api.changeRecents(change: .addGroup(name: name))
            guard let made = after.groups.first(where: { !known.contains($0.id) }) else { continue }
            _ = try api.changeRecents(change: .selectGroup(groupId: made.id))
            try open(part)
        }
        _ = try api.changeRecents(change: .selectGroup(groupId: main))
    }

    private static func plant(_ count: Int, in api: PinkhaApi) throws {
        for number in 1...count {
            let id = try api.createLeaf(title: "Leaf \(number)")
            for line in 1...4 {
                let text = InlineTextFfi(
                    content: "Line \(line) of leaf \(number). The light moved slowly across the page.", styles: [])
                let json = String(decoding: try JSONEncoder().encode(BlockContentFfi.text([text])), as: UTF8.self)
                _ = try api.addBlock(leafId: id, blockContentJson: json)
            }
            _ = try api.openRecent(leafId: id)
        }
    }
}
