import Foundation

/// Bear's database inside the folder picked on the Mac.
///
/// The folder rather than the file: a sandboxed app is only given what the
/// panel hands over, and SQLite also needs the `-wal` and `-shm` files that
/// sit next to the database — the latest notes live there.
public enum BearDatabase {
    public static let fileName = "database.sqlite"

    /// Accepts Bear's “Application Data” folder, or the one that holds it.
    public static func url(in folder: URL, fileManager: FileManager = .default) -> URL? {
        [folder, folder.appendingPathComponent("Application Data", isDirectory: true)]
            .map { $0.appendingPathComponent(fileName) }
            .first { fileManager.fileExists(atPath: $0.path) }
    }
}
