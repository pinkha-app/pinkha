import Foundation

/// Filesystem helpers for cover-image storage. These are pure path
/// utilities, not tied to any view model, so they live at the
/// PinkhaCore layer where every consumer (Library home, Leaf
/// editor, DesignSystem CoverImageView) can reach them.
public enum CoverImageStorage {
    /// Storage directory for cover images. Created on first call so
    /// the writer can land straight into it.
    public static func directory() throws -> URL {
        let base = try FileManager.default.url(
            for: .applicationSupportDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: true
        )
        let dir = base.appendingPathComponent("Pinkha/Covers", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    /// Writes a cover as `<baseName>.<ext>` and returns that name, the
    /// short string the leaf or book stores. The picture goes through
    /// `VaultImageEncoder` first, like an image block: HEIC/TIFF become
    /// JPEG, location is removed, and the extension follows the bytes.
    /// Slashes in `baseName` are flattened: a file name cannot carry them.
    /// Re-encoding is slow: call it off the main thread.
    public static func save(_ data: Data, baseName: String, fileExtension: String) throws -> String {
        let prepared = try VaultImageEncoder.prepare(data, fileExtension: fileExtension)
        let name = baseName.replacingOccurrences(of: "/", with: "-") + "." + prepared.fileExtension
        let target = try directory().appendingPathComponent(name)
        try prepared.data.write(to: target, options: .atomic)
        VaultAssets.share(name, at: target)
        return name
    }
}
