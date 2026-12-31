import Foundation
import PinkhaFFI

/// Sending one leaf to someone else, and opening one received.
///
/// The bundle is built and read by Rust (`export_leaf_bundle`,
/// `import_leaf_bundle`); this type only chooses where the files go.
public enum LeafSharing {
    /// The extension of a shared leaf, declared in `Info.plist` as
    /// `com.gloiiire.pinkha.leaf` so the system routes it to Pinkha.
    public static let fileExtension = "pinkha"

    public struct Bundle: Sendable {
        public let file: URL
        /// The names of the videos too big for the file.
        public let leftOut: [String]
    }

    /// Writes `<title>.pinkha` in a fresh temporary folder and returns it.
    /// The caller deletes the folder once the share sheet is done.
    public static func makeBundle(api: PinkhaApi, leafId: String, title: String) throws -> Bundle {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("Share-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent(fileName(for: title)).appendingPathExtension(fileExtension)
        let leftOut = try api.exportLeafBundle(
            leafId: leafId,
            destPath: file.path,
            coversDir: try CoverImageStorage.directory().path,
            imagesDir: try ImageStorage.directory().path
        )
        return Bundle(file: file, leftOut: leftOut)
    }

    /// Imports a received `.pinkha` file as a fresh copy and returns the id
    /// of its root leaf. Opened in place, the file sits in another app's
    /// storage: it is read only while the security scope is held.
    public static func importBundle(api: PinkhaApi, from url: URL) throws -> String {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        return try api.importLeafBundle(
            sourcePath: url.path,
            coversDir: try CoverImageStorage.directory().path,
            imagesDir: try ImageStorage.directory().path
        )
    }

    /// A file name the recipient will recognise: the leaf's title, minus
    /// what a file system refuses.
    static func fileName(for title: String) -> String {
        let forbidden = CharacterSet(charactersIn: "/\\:?%*|\"<>").union(.newlines).union(.controlCharacters)
        let cleaned = title.components(separatedBy: forbidden).joined(separator: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let name = String(cleaned.prefix(80))
        return name.isEmpty ? "Leaf" : name
    }
}
