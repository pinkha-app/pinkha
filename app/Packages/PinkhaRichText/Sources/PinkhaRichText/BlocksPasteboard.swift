import UIKit
import UniformTypeIdentifiers

/// What a pasteboard can give a leaf besides text: blocks of Pinkha, or a
/// file that becomes a block. Asking for the types does not read the content,
/// so the system shows no paste notice.
public enum BlocksPasteboard {
    /// JSON from `PinkhaApi.copyBlocks`.
    public static let type = "com.gloiiire.pinkha.blocks"
    /// Files that become a block of their own, in the order they are looked for.
    public static let fileTypes: [UTType] = [.pdf, .movie, .image]

    public static func holdsBlocks(_ pasteboard: UIPasteboard = .general) -> Bool {
        pasteboard.contains(pasteboardTypes: [type])
    }

    /// The kind of file to paste. `nil` when there is text beside it: a picture copied
    /// with its paragraph is pasted as text.
    static func fileType(in pasteboard: UIPasteboard = .general) -> UTType? {
        guard !pasteboard.hasStrings else { return nil }
        return fileTypes.first { file(of: $0, in: pasteboard) != nil }
    }

    /// Reads the file to paste, for a paste that was asked for.
    public static func take(_ type: UTType? = nil, from pasteboard: UIPasteboard = .general) -> PastedFile? {
        guard let type = type ?? fileType(in: pasteboard), let item = file(of: type, in: pasteboard) else { return nil }
        let exact = item.registeredTypeIdentifiers.compactMap { UTType($0) }.first { $0.conforms(to: type) } ?? type
        // A video is too big for memory: only its item gives it as a file.
        let data = type == .movie ? nil : pasteboard.data(forPasteboardType: exact.identifier)
        return PastedFile(item: item, type: type, exactType: exact, data: data)
    }

    public static func file(of type: UTType, in pasteboard: UIPasteboard = .general) -> NSItemProvider? {
        pasteboard.itemProviders.first { $0.hasItemConformingToTypeIdentifier(type.identifier) }
    }

    /// Whether Paste has something for a block of text.
    static func holdsBlocksOrFile(_ pasteboard: UIPasteboard = .general) -> Bool {
        holdsBlocks(pasteboard) || fileType(in: pasteboard) != nil
    }
}

/// A file read from the pasteboard, to become a block.
public struct PastedFile {
    public let item: NSItemProvider
    /// One of `BlocksPasteboard.fileTypes`.
    public let type: UTType
    public let exactType: UTType
    /// Read at once: an item can refuse to load what another app wrote as
    /// plain data ("Cannot load representation").
    public let data: Data?
}
