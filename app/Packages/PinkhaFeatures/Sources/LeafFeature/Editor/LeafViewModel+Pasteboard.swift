import Foundation
import PinkhaCore
import PinkhaFFI
import PinkhaRichText
import UIKit
import UniformTypeIdentifiers

// ── Blocks and files on the pasteboard ────────────────────────────────────────

/// A file taken from a pasteboard or a picker, copied where it can be read at
/// leisure: the one the system lends is gone when its handler returns.
struct BorrowedFile: Sendable {
    let url: URL

    /// Copies `source`, never through memory.
    init(copying source: URL) throws {
        url = try Self.folder().appendingPathComponent(source.lastPathComponent)
        try FileManager.default.copyItem(at: source, to: url)
    }

    init(writing data: Data, name: String?, type: UTType) throws {
        let name = ((name ?? "") as NSString).lastPathComponent
        let base = URL(fileURLWithPath: name.isEmpty ? "Pasted" : name)
        let fileExtension = type.preferredFilenameExtension ?? base.pathExtension
        let stem = base.pathExtension.lowercased() == fileExtension.lowercased()
            ? base.deletingPathExtension().lastPathComponent : base.lastPathComponent
        url = try Self.folder().appendingPathComponent(stem).appendingPathExtension(fileExtension)
        try data.write(to: url)
    }

    private static func folder() throws -> URL {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("borrowed-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }

    func discard() {
        try? FileManager.default.removeItem(at: url.deletingLastPathComponent())
    }

    /// On the main actor, where the pasteboard's items live: they are not Sendable.
    @MainActor static func load(_ pasted: PastedFile) async throws -> BorrowedFile {
        if let data = pasted.data {
            return try BorrowedFile(writing: data, name: pasted.item.suggestedName, type: pasted.exactType)
        }
        return try await withCheckedThrowingContinuation { done in
            pasted.item.loadFileRepresentation(forTypeIdentifier: pasted.type.identifier) { @Sendable source, error in
                guard let source else {
                    return done.resume(throwing: error ?? CocoaError(.fileReadUnknown))
                }
                done.resume(with: Result { try BorrowedFile(copying: source) })
            }
        }
    }
}

extension LeafViewModel {
    /// Puts blocks on the pasteboard: whole for Pinkha, in Markdown for the
    /// other apps, or as its file for a picture or a PDF alone.
    @discardableResult
    func copyBlocks(_ ids: Set<String>, to pasteboard: UIPasteboard = .general) -> Bool {
        flushAllBursts()
        do {
            let copied = try api.copyBlocks(leafId: leafId, blockIds: Array(ids))
            let item = Self.fileItem(copied.file) ?? NSItemProvider(object: copied.text as NSString)
            let blocks = Data(copied.blocksJson.utf8)
            item.registerDataRepresentation(forTypeIdentifier: BlocksPasteboard.type, visibility: .all) { take in
                take(blocks, nil)
                return nil
            }
            pasteboard.itemProviders = [item]
            return true
        } catch {
            report(error)
            return false
        }
    }

    /// A block with everything nested in it, as its menu's Duplicate does.
    @discardableResult
    func copyBlock(id: String, to pasteboard: UIPasteboard = .general) -> Bool {
        copyBlocks(Set(BlockSelection.subtree(of: id, in: blocks)), to: pasteboard)
    }

    private static func fileItem(_ file: String?) -> NSItemProvider? {
        guard let file, let url = ImageStorage.url(for: file),
              FileManager.default.fileExists(atPath: url.path),
              let type = UTType(filenameExtension: url.pathExtension) else { return nil }
        let item = NSItemProvider()
        item.suggestedName = if type.conforms(to: .pdf) { pdfTitle(file: file) }
            else if type.conforms(to: .movie) { videoTitle(file: file) }
            else { nil }
        item.registerFileRepresentation(forTypeIdentifier: type.identifier, fileOptions: [], visibility: .all) { take in
            take(url, false, nil)
            return nil
        }
        return item
    }

    /// Pastes blocks of Pinkha, or a picture or a PDF, at the block `id`.
    /// `false` when the pasteboard holds none: its text is for the text view.
    func pasteFromBoard(_ pasteboard: UIPasteboard, at id: String) -> Bool {
        if let data = pasteboard.data(forPasteboardType: BlocksPasteboard.type),
           pasteCopiedBlocks(String(decoding: data, as: UTF8.self), at: id) { return true }
        guard let file = BlocksPasteboard.take(from: pasteboard) else { return false }
        Task { await pasteFile(file, afterId: id) }
        return true
    }

    func pasteFile(_ pasted: PastedFile, afterId: String?) async {
        do {
            let file = try await BorrowedFile.load(pasted)
            defer { file.discard() }
            if pasted.type == .pdf {
                await addPDF(file.url, afterId: afterId)
            } else if pasted.type == .movie {
                await addVideo(file.url, afterId: afterId)
            } else {
                let data = try await Task.detached { try Data(contentsOf: file.url) }.value
                await addImage(PickedImage(data: data, fileExtension: file.url.pathExtension), afterId: afterId)
            }
        } catch { report(error) }
    }
}
