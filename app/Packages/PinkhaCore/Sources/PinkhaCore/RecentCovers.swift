import Foundation
import ImageIO

/// The cover pictures worth offering again, newest first.
///
/// The library keeps no history of covers, so this reads the covers folder:
/// a file's date is the day the picture came in, and a cover chosen again
/// moves to the front. A picture no leaf wears any more is still offered.
///
/// An import writes one file per page, so the same picture exists dozens of
/// times (585 files for 12 pictures in a real library): each is listed once.
public enum RecentCovers {
    private static let pickedKey = "cover.recentPicks"
    /// Narrower pictures are page icons, which an import keeps in this folder.
    private static let narrowestCover = 400
    private static let keptPicks = 24

    /// Puts a cover back at the front. A built-in one has its own place in
    /// the menu, and an address is not a file: neither is remembered.
    public static func remember(_ name: String, at date: Date = .now, defaults: UserDefaults = .standard) {
        guard isFileName(name) else { return }
        var picks = defaults.dictionary(forKey: pickedKey) as? [String: Date] ?? [:]
        picks[name] = date
        let newest = picks.sorted { $0.value > $1.value }.prefix(keptPicks)
        defaults.set(Dictionary(uniqueKeysWithValues: newest.map { ($0.key, $0.value) }), forKey: pickedKey)
    }

    /// What every place that picks a cover offers.
    public static func offered() async -> [String] {
        await Task.detached(priority: .userInitiated) {
            guard let directory = try? CoverImageStorage.directory() else { return [] }
            return list(limit: 8, in: directory)
        }.value
    }

    /// File names, as a leaf or a book stores them. Reads the disk: call it
    /// off the main thread.
    public static func list(limit: Int, in directory: URL, defaults: UserDefaults = .standard) -> [String] {
        let keys: Set<URLResourceKey> = [.contentModificationDateKey, .fileSizeKey, .isRegularFileKey]
        let files = (try? FileManager.default.contentsOfDirectory(
            at: directory, includingPropertiesForKeys: Array(keys), options: .skipsHiddenFiles)) ?? []
        let picks = defaults.dictionary(forKey: pickedKey) as? [String: Date] ?? [:]
        let dated = files.compactMap { url -> (url: URL, date: Date, size: Int)? in
            guard let values = try? url.resourceValues(forKeys: keys), values.isRegularFile == true,
                  let size = values.fileSize, size > 0 else { return nil }
            let arrival = values.contentModificationDate ?? .distantPast
            return (url, max(arrival, picks[url.lastPathComponent] ?? .distantPast), size)
        }
        .sorted { ($0.date, $0.url.lastPathComponent) > ($1.date, $1.url.lastPathComponent) }

        var seen = Set<Fingerprint>()
        var names: [String] = []
        for file in dated {
            guard names.count < limit else { break }
            guard seen.insert(Fingerprint(size: file.size, head: head(of: file.url))).inserted,
                  isWideEnough(file.url) else { continue }
            names.append(file.url.lastPathComponent)
        }
        return names
    }

    /// Two files of the same size that start alike are the same picture.
    private struct Fingerprint: Hashable { let size: Int; let head: Data }

    private static func head(of url: URL) -> Data {
        guard let file = try? FileHandle(forReadingFrom: url) else { return Data() }
        defer { try? file.close() }
        return (try? file.read(upToCount: 4096)) ?? Data()
    }

    private static func isWideEnough(_ url: URL) -> Bool {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = properties[kCGImagePropertyPixelWidth] as? Int else { return false }
        return width >= narrowestCover
    }

    private static func isFileName(_ name: String) -> Bool {
        !name.isEmpty && !name.hasPrefix("cover.") && !name.contains("/")
    }
}
