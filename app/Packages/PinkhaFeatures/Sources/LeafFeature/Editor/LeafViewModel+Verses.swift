import Foundation
import PinkhaFFI
import PinkhaCore

// ── Verse blocks of the ONT Bible ────────────────────────────────────────────

public extension LeafViewModel {
    /// Inserts a verse block (content from `PinkhaApi.verseBlock`) after
    /// `afterId`, or at the end. Undo removes it, like any new block.
    func addVerse(_ content: BlockContentFfi, afterId: String?) {
        do {
            activeBlockId = try insertNewBlock(content, afterId: afterId)
        } catch { report(error) }
    }

    /// Brings the leaf's verse blocks up to the ONT corpus's current text.
    ///
    /// Rust fetches and saves; this only swaps the changed blocks' content
    /// in memory, so text being typed in other blocks is never touched.
    /// Silent on failure: offline, or a corpus this version cannot read,
    /// the blocks keep the text they already have.
    func refreshVerses() async {
        guard blocks.contains(where: { $0.content.isVerse }) else { return }
        let api = self.api
        let leafId = self.leafId
        let json = await Task.detached(priority: .utility) { () -> String? in
            guard let dir = try? VerseCorpusCache.directory() else { return nil }
            return try? api.refreshLeafVerses(leafId: leafId, cacheDir: dir)
        }.value
        guard let data = json?.data(using: .utf8),
              let changed = try? JSONDecoder().decode([RefreshedVerseBlockFfi].self, from: data)
        else { return }
        applyRefreshedVerses(changed)
    }

    /// Swaps in the refreshed content of the blocks still on screen.
    func applyRefreshedVerses(_ changed: [RefreshedVerseBlockFfi]) {
        for change in changed {
            guard let idx = blocks.firstIndex(where: { $0.id == change.blockId }),
                  blocks[idx].content.isVerse else { continue }
            blocks[idx].content = change.content
            blockSnapshots[change.blockId] = snapshotOf(blocks[idx])
        }
    }
}
