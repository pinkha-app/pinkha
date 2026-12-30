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

    /// The file to paste. `nil` when there is text beside it: a picture copied
    /// with its paragraph is pasted as text.
    public static func file(in pasteboard: UIPasteboard = .general) -> (item: NSItemProvider, type: UTType)? {
        guard !pasteboard.hasStrings else { return nil }
        for type in fileTypes {
            if let item = file(of: type, in: pasteboard) { return (item, type) }
        }
        return nil
    }

    public static func file(of type: UTType, in pasteboard: UIPasteboard = .general) -> NSItemProvider? {
        pasteboard.itemProviders.first { $0.hasItemConformingToTypeIdentifier(type.identifier) }
    }

    /// Whether Paste has something for a block of text.
    static func holdsBlocksOrFile(_ pasteboard: UIPasteboard = .general) -> Bool {
        holdsBlocks(pasteboard) || file(in: pasteboard) != nil
    }
}
