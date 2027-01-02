import SwiftUI
import PinkhaCore
import PinkhaFFI
import PinkhaRichText

// Links to a place in a leaf: `[[Leaf#Heading]]`, `[[#Heading]]`,
// `[[Leaf#^block]]`. Rust reads the link and finds the place.

/// A leaf opened from a link, at a block of it when the link names one.
struct PushedLeaf: Hashable {
    let id: String
    var blockId: String? = nil
}

/// What a link's place holds.
struct LeafSection: Equatable {
    /// `nil` when the place is in the leaf that shows it.
    var title: String?
    var icon: String?
    /// The place in words; `nil` for a block, which has no name.
    var heading: String?
    /// Empty when there is no such place any more.
    var blocks: [EditableBlock]
}

extension LeafView {
    /// A place in this leaf is scrolled to; another leaf is opened at it.
    func openLeafLink(_ url: String) {
        guard let link = leafLink(url: url) else { return }
        let target = vm.firstBlock(at: link)
        if let leafId = link.leafId, leafId != vm.leafId {
            pushedLeaf = PushedLeaf(id: leafId, blockId: target)
        } else {
            showBlock(vm.blocks.first { $0.id == target })
        }
    }
}

extension LeafViewModel {
    fileprivate func firstBlock(at link: LeafLinkFfi) -> String? {
        guard let place = link.place else { return nil }
        return try? api.leafSection(leafId: link.leafId ?? leafId, place: place).first?.id
    }

    func section(at url: String) -> LeafSection { LeafSection.read(url, shownIn: leafId, api: api) }

    /// Pasted in a text, it reads `Leaf > Heading`; "Convert to embed" then
    /// shows the passage itself.
    @discardableResult
    func copyLink(toHeading block: EditableBlock, on pasteboard: UIPasteboard = .general) -> Bool {
        let words = block.spans.filter { !$0.styles.contains(.comment) && !$0.styles.contains(.note) }
            .map(\.content).joined()
        do {
            let url = try linkToHeading(leafId: leafId, words: words)
            let leaf = try api.getLeafMeta(id: leafId).titlePlain
            let label = [leaf, leafLink(url: url)?.heading ?? ""].filter { !$0.isEmpty }.joined(separator: " > ")
            RunsPasteboard.copy(
                [InlineTextFfi(content: label.isEmpty ? url : label, styles: [.link(url)])], source: url, to: pasteboard)
            return true
        } catch {
            report(error)
            return false
        }
    }
}

extension LeafSection {
    /// What the place `url` names holds. `leafId` is the leaf that shows it:
    /// a place without a leaf is in that one, and its title goes unsaid.
    @MainActor
    static func read(_ url: String, shownIn leafId: String, api: PinkhaApi) -> LeafSection {
        guard let link = leafLink(url: url), let place = link.place else { return LeafSection(blocks: []) }
        let id = link.leafId ?? leafId
        let blocks = (try? api.leafSection(leafId: id, place: place)) ?? []
        var section = LeafSection(heading: link.heading, blocks: LeafViewModel.flattenBlocks(blocks, depth: 0))
        if id != leafId, let leaf = try? api.getLeafMeta(id: id) {
            section.title = leaf.titlePlain
            section.icon = leaf.icon
        }
        return section
    }
}
