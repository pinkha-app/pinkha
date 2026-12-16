import Foundation

/// Where the ONT Bible's corpus files are kept between launches —
/// `Caches/Pinkha/OntCorpus/`. Caches, not Application Support: iOS may
/// empty it under pressure, and losing it costs one download, never text
/// (every verse block keeps its own copy of its passage).
public enum VerseCorpusCache {
    public static func directory() throws -> String {
        let base = try FileManager.default.url(
            for: .cachesDirectory, in: .userDomainMask,
            appropriateFor: nil, create: true)
        let dir = base.appendingPathComponent("Pinkha/OntCorpus", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.path
    }
}
