import Foundation
import PinkhaCore
import PinkhaFFI

/// Why an editor stopped saving.
public enum LeafConflict: Equatable, Sendable {
    /// The vault file changed elsewhere since the editor loaded it — the
    /// fingerprint guard (PHASE-2-VAULT-APP § 4.3). Not an iCloud conflict
    /// version: a race between this editor and the disk.
    case changedElsewhere
}

// ── Errors and the editor-versus-disk conflict ────────────────────────────────

public extension LeafViewModel {

    /// Where every failed call of the editor lands. A vault conflict is not
    /// an error message: it is a choice (§ 4.4), and retrying would write
    /// the version that lost.
    func report(_ error: Error) {
        if case PinkhaError.Conflict = error {
            if conflict == nil { conflict = .changedElsewhere }
            return
        }
        // On a vault, an edit names its block by an id the index derived
        // from the text the editor loaded. When the file changed elsewhere,
        // those ids are dealt again (§ 4.4), and the edit misses its block
        // before reaching the fingerprint guard: the same race, met earlier.
        // Measured in `VaultConflictIntegrationTests`.
        if case PinkhaError.NotFound(let missing) = error, missing != leafId, api.isVault() {
            if conflict == nil { conflict = .changedElsewhere }
            return
        }
        if let pinkha = error as? PinkhaError {
            errorMessage = pinkha.userMessage
        } else {
            errorMessage = error.localizedDescription
        }
    }

    /// « Keep both »: the editor's version becomes a new leaf beside the
    /// original, titled `title (suffix)`, and this editor reloads the
    /// version on disk. Nothing is overwritten. Gives the new leaf's id.
    @discardableResult
    func keepBothAfterConflict(suffix: String) -> String? {
        do {
            let copy = try api.keepBothLeaf(leafJson: try editorLeafJson(), suffix: suffix)
            reloadDiscardingEdits()
            return copy
        } catch {
            // The editor keeps its text: nothing is lost by a failed copy.
            conflict = nil
            report(error)
            return nil
        }
    }

    /// « Use the other version »: the edits that could not be saved are
    /// dropped, and the version on disk is loaded.
    func useVersionOnDisk() {
        reloadDiscardingEdits()
    }

    /// Reloads without flushing: a flush would try to save the edits the
    /// guard just refused.
    func reloadDiscardingEdits() {
        burstFlushTask?.cancel()
        burstFlushTask = nil
        burstFlushBlockId = nil
        blockBurstAnchor.removeAll()
        undoMgr.removeAllActions()
        conflict = nil
        errorMessage = nil
        load()
    }

    /// The leaf as this editor holds it: the JSON it loaded, with its
    /// current title, cover, icon and blocks. The blocks are nested again
    /// from their depths — the editor keeps them flat (`flattenBlocks`).
    func editorLeafJson() throws -> String {
        guard let base = loadedLeafJson,
              var leaf = try JSONSerialization.jsonObject(with: Data(base.utf8)) as? [String: Any]
        else { throw PinkhaError.InvalidOperation(detail: "the editor has no loaded leaf") }
        let encoder = JSONEncoder()
        let blocksData = try encoder.encode(Self.nestBlocks(blocks))
        leaf["blocks"] = try JSONSerialization.jsonObject(with: blocksData)
        if title != lastPersistedTitle || leaf["title"] == nil {
            let titleData = try encoder.encode([InlineTextFfi(content: title, styles: [])])
            leaf["title"] = try JSONSerialization.jsonObject(with: titleData)
        }
        leaf["cover"] = cover ?? NSNull()
        leaf["icon"] = icon ?? NSNull()
        let data = try JSONSerialization.data(withJSONObject: leaf)
        return String(decoding: data, as: UTF8.self)
    }

    /// The inverse of `flattenBlocks`: a pre-order list with depths back
    /// into a tree. A depth that jumps more than one level hangs under the
    /// last block seen, as the editor shows it.
    static func nestBlocks(_ flat: [EditableBlock]) -> [BlockFfi] {
        final class Node {
            let block: EditableBlock
            var children: [Node] = []
            init(_ block: EditableBlock) { self.block = block }
            func ffi() -> BlockFfi {
                BlockFfi(
                    id: block.id,
                    content: block.content.withSpans(block.spans, done: block.done),
                    children: children.map { $0.ffi() },
                    color: block.color,
                    backgroundColor: block.backgroundColor,
                    textDirection: block.textDirection)
            }
        }
        var roots: [Node] = []
        var stack: [(depth: Int, node: Node)] = []
        for block in flat {
            let node = Node(block)
            while let last = stack.last, last.depth >= block.depth { stack.removeLast() }
            if let parent = stack.last { parent.node.children.append(node) } else { roots.append(node) }
            stack.append((block.depth, node))
        }
        return roots.map { $0.ffi() }
    }
}
