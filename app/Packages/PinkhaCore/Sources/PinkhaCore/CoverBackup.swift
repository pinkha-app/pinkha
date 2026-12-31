import Foundation

// ── Couvertures dans la sauvegarde ────────────────────────────────────────
//
// Les instantanés ne contiennent que la base. Le 2026-12-01, le vidage du
// conteneur a emporté les 323 images de `Covers/` : la restauration a ramené
// les leaves, sans leurs couvertures (PRO-147).
//
// Les couvertures sont donc répliquées à côté des instantanés, dans iCloud
// Drive, et recopiées dans l'app à la restauration. Ce sont des fichiers, et
// rien de plus : la base les désigne par leur nom (`<uuid>.jpg`), si bien
// que remettre le bon fichier au bon nom suffit à les faire réapparaître.
//
// Pas en Rust : ce n'est pas de la donnée de la base, c'est du système de
// fichiers — et la lecture d'un fichier iCloud non téléchargé ne passe que
// par Foundation. Même couche que `CoverImageStorage`.

public enum CoverBackup {

    /// Ce qu'une copie a fait — pour l'afficher, et pour les tests.
    public struct Outcome: Equatable, Sendable {
        public var copied: Int
        public var alreadyThere: Int
        public var failed: Int
    }

    /// `<conteneur iCloud>/Documents/Snapshots/Covers/`, ou `nil` sans iCloud.
    ///
    /// Sans iCloud, pas de réplique : la copier à côté de l'originale, dans
    /// le même conteneur, ne protégerait contre rien de ce qu'on a vu.
    static func cloudDirectory(_ folder: Folder = .covers) -> URL? {
        guard let snapshots = LibrarySnapshots.cloudDirectory() else { return nil }
        let dir = snapshots.appendingPathComponent(folder.rawValue, isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            return dir
        } catch {
            return nil
        }
    }

    // MARK: Décision — pure, testée

    /// Nom réel d'une image de couverture, y compris sous sa forme fantôme
    /// iCloud (`.<nom>.icloud`). `nil` pour tout ce qui n'en est pas une.
    static func canonicalName(_ raw: String) -> String? {
        var name = raw
        if name.hasPrefix("."), name.hasSuffix(".icloud") {
            name = String(name.dropFirst().dropLast(".icloud".count))
        }
        guard !name.hasPrefix(".") else { return nil }
        let ext = (name as NSString).pathExtension.lowercased()
        return ["jpg", "jpeg", "png", "heic", "heif", "webp", "gif", "tif", "tiff",
                "pdf", "mp4", "mov", "m4v"].contains(ext) ? name : nil
    }

    /// Faut-il copier ? Oui si la cible manque, ou si la source a changé
    /// depuis : une couverture remplacée garde son nom (celui de la leaf).
    static func needsCopy(source: URL, target: URL) -> Bool {
        let fm = FileManager.default
        guard fm.fileExists(atPath: target.path) else { return true }
        let s = try? fm.attributesOfItem(atPath: source.path)
        let t = try? fm.attributesOfItem(atPath: target.path)
        let sSize = (s?[.size] as? NSNumber)?.int64Value
        let tSize = (t?[.size] as? NSNumber)?.int64Value
        if sSize != tSize { return true }
        let sDate = s?[.modificationDate] as? Date ?? .distantPast
        let tDate = t?[.modificationDate] as? Date ?? .distantPast
        return sDate > tDate
    }

    // MARK: Copies — bloquantes, jamais sur le fil principal

    /// Réplique les couvertures de l'app vers `cloud`. N'efface jamais
    /// rien côté iCloud : une couverture absente de l'app est peut-être
    /// justement celle qu'une restauration future viendra chercher.
    @discardableResult
    static func mirror(from local: URL, to cloud: URL) -> Outcome {
        var out = Outcome(copied: 0, alreadyThere: 0, failed: 0)
        let fm = FileManager.default
        let names = ((try? fm.contentsOfDirectory(atPath: local.path)) ?? []).compactMap(canonicalName)
        for name in names {
            let source = local.appendingPathComponent(name)
            let target = cloud.appendingPathComponent(name)
            guard needsCopy(source: source, target: target) else {
                out.alreadyThere += 1
                continue
            }
            do {
                if fm.fileExists(atPath: target.path) { try fm.removeItem(at: target) }
                try fm.copyItem(at: source, to: target)
                out.copied += 1
            } catch {
                out.failed += 1
            }
        }
        return out
    }

    /// Recopie dans l'app les couvertures de `cloud` qui y manquent. Ne
    /// remplace jamais une couverture présente : celle de l'app est la plus
    /// récente qu'on connaisse.
    ///
    /// Un fichier iCloud non téléchargé est lu par lecture coordonnée, qui
    /// le télécharge d'abord.
    @discardableResult
    static func restoreMissing(from cloud: URL, to local: URL) -> Outcome {
        var out = Outcome(copied: 0, alreadyThere: 0, failed: 0)
        let fm = FileManager.default
        try? fm.createDirectory(at: local, withIntermediateDirectories: true)
        let names = Set(((try? fm.contentsOfDirectory(atPath: cloud.path)) ?? []).compactMap(canonicalName))
        for name in names.sorted() {
            let target = local.appendingPathComponent(name)
            if fm.fileExists(atPath: target.path) {
                out.alreadyThere += 1
                continue
            }
            let source = cloud.appendingPathComponent(name)
            try? fm.startDownloadingUbiquitousItem(at: source)
            var coordinationError: NSError?
            var copyError: Error?
            NSFileCoordinator(filePresenter: nil).coordinate(
                readingItemAt: source, options: [], error: &coordinationError
            ) { readable in
                do { try fm.copyItem(at: readable, to: target) } catch { copyError = error }
            }
            if coordinationError == nil, copyError == nil { out.copied += 1 } else { out.failed += 1 }
        }
        return out
    }

    // MARK: Points d'entrée de l'app

    /// Les deux dossiers d'images que la base désigne par leur nom : les
    /// couvertures, et les images des blocs (2026-12-16). Même règle pour
    /// les deux — la base ne contient que les noms, pas les octets.
    enum Folder: String, CaseIterable {
        case covers = "Covers"
        case images = "Images"

        func localDirectory() throws -> URL {
            switch self {
            case .covers: return try CoverImageStorage.directory()
            case .images: return try ImageStorage.directory()
            }
        }
    }

    /// Après un instantané : répliquer couvertures et images dans iCloud.
    @discardableResult
    public static func mirrorToCloud() -> Outcome? {
        combine(Folder.allCases.map { folder in
            guard let cloud = cloudDirectory(folder), let local = try? folder.localDirectory() else { return nil }
            return mirror(from: local, to: cloud)
        })
    }

    /// Après une restauration, ou à la demande : ramener les couvertures et
    /// les images manquantes depuis iCloud.
    @discardableResult
    public static func restoreFromCloud() -> Outcome? {
        combine(Folder.allCases.map { folder in
            guard let cloud = cloudDirectory(folder), let local = try? folder.localDirectory() else { return nil }
            return restoreMissing(from: cloud, to: local)
        })
    }

    /// Combien d'images iCloud (couvertures comprises) manquent dans l'app —
    /// pour savoir s'il faut proposer le bouton.
    public static func missingLocally() -> Int {
        Folder.allCases.reduce(0) { total, folder in
            guard let cloud = cloudDirectory(folder), let local = try? folder.localDirectory() else { return total }
            let fm = FileManager.default
            let names = Set(((try? fm.contentsOfDirectory(atPath: cloud.path)) ?? []).compactMap(canonicalName))
            return total + names.filter { !fm.fileExists(atPath: local.appendingPathComponent($0).path) }.count
        }
    }

    /// `nil` seulement si aucun dossier n'a pu être traité (pas d'iCloud).
    static func combine(_ outcomes: [Outcome?]) -> Outcome? {
        let done = outcomes.compactMap { $0 }
        guard !done.isEmpty else { return nil }
        return done.reduce(Outcome(copied: 0, alreadyThere: 0, failed: 0)) {
            Outcome(copied: $0.copied + $1.copied,
                    alreadyThere: $0.alreadyThere + $1.alreadyThere,
                    failed: $0.failed + $1.failed)
        }
    }
}
