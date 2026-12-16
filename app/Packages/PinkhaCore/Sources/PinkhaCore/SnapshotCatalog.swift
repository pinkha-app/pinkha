import Foundation

// ── Catalogue des instantanés ─────────────────────────────────────────────
//
// Liste les instantanés que l'app peut restaurer, dans iCloud Drive et sur
// l'appareil. Ce n'est que de l'inventaire de fichiers : ouvrir, vérifier et
// restaurer une base reste le travail de Rust (`inspect_snapshot`,
// `restore_library`). Ce qui est fait ici, Rust ne peut pas le faire — un
// fichier iCloud non téléchargé ne se lit qu'à travers Foundation.

/// Un instantané restaurable.
public struct SnapshotEntry: Identifiable, Equatable, Sendable {
    public var id: URL { url }
    /// Emplacement réel du fichier (le nom canonique, même s'il n'est
    /// encore qu'un fantôme iCloud non téléchargé).
    public let url: URL
    public let date: Date?
    public let inCloud: Bool
    /// Copie de sûreté écrite juste avant une restauration.
    public let isSafetyCopy: Bool
}

public enum SnapshotCatalog {

    // MARK: Noms — pur, testé

    /// Nom canonique d'un fichier d'instantané, ou `nil` si ce n'en est pas
    /// un. Accepte la forme fantôme d'iCloud (`.pinkha-….db.icloud`), qu'un
    /// fichier non encore téléchargé peut prendre dans le dossier.
    static func canonicalName(_ raw: String, prefix: String = SnapshotSeries.classic.filePrefix) -> String? {
        var name = raw
        if name.hasPrefix("."), name.hasSuffix(".icloud") {
            name = String(name.dropFirst().dropLast(".icloud".count))
        }
        guard name.hasPrefix(prefix), name.hasSuffix(".db") else { return nil }
        return name
    }

    /// Date portée par le nom (`pinkha-20260902-170422….db`, en UTC).
    static func date(fromName name: String, prefix: String = SnapshotSeries.classic.filePrefix) -> Date? {
        let stamp = name.dropFirst(prefix.count).prefix("yyyyMMdd-HHmmss".count)
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = TimeZone(identifier: "UTC")
        f.dateFormat = "yyyyMMdd-HHmmss"
        return f.date(from: String(stamp))
    }

    static func isSafetyCopy(_ name: String) -> Bool {
        name.contains("-before-restore")
    }

    /// Les instantanés de `dir`, du plus récent au plus ancien.
    static func entries(in dir: URL, inCloud: Bool,
                        prefix: String = SnapshotSeries.classic.filePrefix) -> [SnapshotEntry] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []
        let canonical = Set(names.compactMap { canonicalName($0, prefix: prefix) })
        return canonical
            .sorted(by: >)   // l'horodatage en tête du nom : ordre alphabétique = chronologique
            .map { name in
                SnapshotEntry(
                    url: dir.appendingPathComponent(name),
                    date: date(fromName: name, prefix: prefix),
                    inCloud: inCloud,
                    isSafetyCopy: isSafetyCopy(name)
                )
            }
    }

    // MARK: Inventaire — bloquant, jamais sur le fil principal

    /// Tous les instantanés connus : iCloud d'abord, puis l'appareil.
    public static func all() -> [SnapshotEntry] {
        all(of: .classic)
    }

    /// The snapshots of one series — a vault's live in `Snapshots/Vault/<key>/`.
    /// Its folders are named, never created: looking must leave no trace.
    ///
    /// Listed here rather than by Rust's `list_vault_snapshots`, which reads
    /// the folder with `std::fs`: an iCloud snapshot not downloaded yet is a
    /// hidden `.vault-….db.icloud` there, invisible to it.
    public static func all(of series: SnapshotSeries) -> [SnapshotEntry] {
        var result: [SnapshotEntry] = []
        if let cloud = LibrarySnapshots.cloudDirectory(for: series, create: false) {
            result += entries(in: cloud, inCloud: true, prefix: series.filePrefix)
        }
        if let local = try? LibrarySnapshots.localDirectory(for: series, create: false) {
            result += entries(in: local, inCloud: false, prefix: series.filePrefix)
        }
        return result
    }

    /// Exécute `body` avec un chemin lisible vers `entry`, en le
    /// téléchargeant d'abord s'il n'est qu'un fantôme iCloud.
    ///
    /// La lecture coordonnée est ce qui déclenche et attend le
    /// téléchargement. Le chemin qu'elle fournit n'est garanti que pendant
    /// le bloc : tout le travail sur le fichier doit donc s'y faire.
    public static func withLocalFile<T>(_ entry: SnapshotEntry,
                                        _ body: (URL) throws -> T) throws -> T {
        if entry.inCloud {
            try? FileManager.default.startDownloadingUbiquitousItem(at: entry.url)
        }
        var coordinationError: NSError?
        var result: Result<T, Error>?
        NSFileCoordinator(filePresenter: nil).coordinate(
            readingItemAt: entry.url, options: [], error: &coordinationError
        ) { url in
            result = Result { try body(url) }
        }
        if let coordinationError { throw coordinationError }
        guard let result else { throw CocoaError(.fileReadUnknown) }
        return try result.get()
    }
}
