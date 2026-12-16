import Foundation
import OSLog
import PinkhaFFI

// ── Sauvegarde automatique ────────────────────────────────────────────────
//
// L'export manuel protège ceux qui y pensent. Celui-ci protège les autres —
// c'est-à-dire tout le monde, le jour où ça arrive. La perte du 2026-09-02
// s'est produite pendant la nuit, sans fausse manœuvre : aucune protection
// exigeant une action volontaire n'aurait changé quoi que ce soit.

/// One series of automatic snapshots: the library it protects, the folder
/// it goes to under `Snapshots/`, the prefix its rotation recognises, and
/// where its cadence is remembered.
///
/// A vault has its own series (PHASE-2-VAULT-APP § 6.3), in a folder of its
/// own — `Snapshots/Vault/<key>/` — so the classic rotation (prefix
/// `pinkha-`) never sees its files, and each vault keeps its own cadence:
/// switching vaults must not make one wait six hours because the other was
/// just saved.
public enum SnapshotSeries: Equatable, Hashable, Sendable {
    case classic
    case vault(key: String)

    /// What every file of the series starts with — Rust's `SNAPSHOT_PREFIX`
    /// and `VAULT_SNAPSHOT_PREFIX`.
    public var filePrefix: String {
        switch self {
        case .classic: "pinkha-"
        case .vault: "vault-"
        }
    }

    /// The folders under `Snapshots/`; `nil` for a vault key that could not
    /// be a single folder name (the registry makes UUIDs, but a path built
    /// from stored data is checked, not trusted).
    var folderComponents: [String]? {
        switch self {
        case .classic:
            return []
        case .vault(let key):
            guard !key.isEmpty, key != ".", key != "..", !key.contains("/") else { return nil }
            return ["Vault", key]
        }
    }

    /// The classic series keeps the keys it always had: renaming them would
    /// make every installed app take a snapshot at once, and lose the
    /// « last backup » line until then.
    var lastRunDefaultsKey: String {
        switch self {
        case .classic: "pinkha.snapshot.lastRun"
        case .vault(let key): "pinkha.vaultSnapshot.\(key).lastRun"
        }
    }

    var wentToCloudDefaultsKey: String {
        switch self {
        case .classic: "pinkha.snapshot.lastWentToCloud"
        case .vault(let key): "pinkha.vaultSnapshot.\(key).lastWentToCloud"
        }
    }
}

/// Snapshot folders resolved ahead of time, by series and for the root they
/// were chosen outside of: a folder chosen for another root is not one.
final class PreparedDestinations: @unchecked Sendable {
    // `@unchecked`: every access goes through `lock`.
    private let lock = NSLock()
    private var folders: [SnapshotSeries: (root: URL?, url: URL, dansICloud: Bool)] = [:]

    func remember(_ destination: (url: URL, dansICloud: Bool)?, for series: SnapshotSeries, root: URL?) {
        lock.withLock {
            folders[series] = destination.map { (root, $0.url, $0.dansICloud) }
        }
    }

    func destination(for series: SnapshotSeries, root: URL?) -> (url: URL, dansICloud: Bool)? {
        lock.withLock {
            guard let known = folders[series],
                  known.root?.standardizedFileURL.path == root?.standardizedFileURL.path
            else { return nil }
            return (known.url, known.dansICloud)
        }
    }
}

/// Écrit périodiquement un instantané horodaté de la bibliothèque et n'en
/// conserve qu'un petit nombre.
///
/// Volontairement PAS `@MainActor` : l'écriture est bloquante (quelques
/// centaines de millisecondes sur une grosse bibliothèque) et doit se faire
/// hors du fil principal. `UserDefaults` est sûr entre fils, et le reste
/// n'est que du système de fichiers.
public enum LibrarySnapshots {

    /// Nombre d'instantanés conservés. Sept couvre une semaine de dégâts
    /// silencieux — assez pour qu'on s'aperçoive du problème avant que la
    /// dernière copie saine ne soit écrasée.
    public static let keep: UInt32 = 7

    /// Intervalle minimal entre deux instantanés.
    ///
    /// Six heures est un compromis mesuré : un `VACUUM INTO` sur une grosse
    /// bibliothèque coûte quelques centaines de millisecondes et autant
    /// d'espace disque qu'une copie, donc en faire un à chaque passage en
    /// arrière-plan serait coûteux pour rien. Six heures plafonne la perte
    /// possible à une demi-journée d'écriture.
    public static let interval: TimeInterval = 6 * 3600

    /// Intervalle appliqué quand le dernier instantané est resté en LOCAL
    /// alors qu'iCloud était visé.
    ///
    /// `url(forUbiquityContainerIdentifier:)` rend `nil` tant qu'iOS n'a pas
    /// fini de mettre le conteneur à disposition — ce qui est justement le
    /// cas au premier lancement après une installation. Sans ce
    /// raccourcissement, cet échec passager enfermerait l'utilisateur en
    /// sauvegarde locale pendant six heures, alors que le conteneur devient
    /// disponible quelques secondes plus tard. Constaté sur appareil.
    public static let retryInterval: TimeInterval = 15 * 60

    private static let log = Logger(subsystem: "com.gloiiire.pinkha", category: "snapshot")

    /// Où les instantanés sont écrits, et si c'est dans iCloud.
    ///
    /// iCloud Drive d'abord, disque local en repli. Le repli n'est pas une
    /// précaution de style : `url(forUbiquityContainerIdentifier:)` renvoie
    /// `nil` quand l'utilisateur n'est pas connecté à iCloud, quand il a
    /// désactivé iCloud Drive pour l'app, ou quand la build n'a pas les
    /// droits — trois situations parfaitement ordinaires. Refuser de
    /// sauvegarder dans ces cas-là punirait précisément ceux qui n'ont pas
    /// de sauvegarde iCloud, c'est-à-dire ceux qui en ont le plus besoin.
    ///
    /// - Important: appel bloquant (il interroge le démon iCloud). Ce type
    ///   n'est pas `@MainActor` pour cette raison.
    public static func destination() -> (url: URL, dansICloud: Bool) {
        if let cloud = cloudDirectory() { return (cloud, true) }
        // Le local est le dernier rempart : s'il échoue lui aussi, on renvoie
        // quand même le chemin et c'est l'écriture qui signalera l'erreur,
        // avec un message utile.
        return ((try? localDirectory()) ?? fallbackDirectory(), false)
    }

    /// `<conteneur iCloud>/Documents/Snapshots/`.
    ///
    /// Sous `Documents/` volontairement : c'est ce qui rend le dossier
    /// visible dans l'app Fichiers, donc récupérable par l'utilisateur
    /// depuis n'importe quel appareil, sans passer par pinkha. Une
    /// sauvegarde qu'on ne peut atteindre que depuis l'app qui a perdu les
    /// données ne vaut pas grand-chose.
    ///
    /// `create: false` only names the folder: listing snapshots must not
    /// create one, least of all inside a vault the user picked there.
    static func cloudDirectory(for series: SnapshotSeries = .classic, create: Bool = true) -> URL? {
        guard let components = series.folderComponents,
              let conteneur = FileManager.default.url(forUbiquityContainerIdentifier: nil)
        else { return nil }
        let snapshots = conteneur
            .appendingPathComponent("Documents", isDirectory: true)
            .appendingPathComponent("Snapshots", isDirectory: true)
        let dir = components.reduce(snapshots) { $0.appendingPathComponent($1, isDirectory: true) }
        guard create else { return dir }
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            return dir
        } catch {
            Observability.capture(error)
            return nil
        }
    }

    /// `Application Support/Pinkha/Snapshots/`, le repli local.
    ///
    /// Volontairement à CÔTÉ de `pinkha.db`, pas dedans. Lors de la perte du
    /// 2026-09-02, `pinkha.db` a disparu tandis que le dossier frère
    /// `Covers/` est resté intact — un instantané rangé en voisin aurait
    /// donc survécu. Ce n'est pas une preuve, mais c'est la seule
    /// observation dont on dispose, et elle est gratuite à suivre.
    public static func localDirectory(for series: SnapshotSeries = .classic, create: Bool = true) throws -> URL {
        guard let components = series.folderComponents else { throw CocoaError(.fileWriteInvalidFileName) }
        let snapshots = try DatabaseLocation.directory()
            .appendingPathComponent("Snapshots", isDirectory: true)
        let dir = components.reduce(snapshots) { $0.appendingPathComponent($1, isDirectory: true) }
        if create {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        }
        return dir
    }

    /// Where a vault's snapshots go: iCloud first, this device otherwise —
    /// and never inside the vault, which they must outlive (§ 2.1, § 6.3).
    /// `nil` when neither place is outside it.
    ///
    /// - Important: blocking (iCloud), like `destination()`.
    public static func destination(for series: SnapshotSeries, outside vaultRoot: URL?) -> (url: URL, dansICloud: Bool)? {
        choose(cloud: { cloudDirectory(for: series) },
               local: { try? localDirectory(for: series) },
               outside: vaultRoot)
    }

    /// The first candidate that is not inside `root`. Each is asked for (and
    /// its folder created) only when the one before it is out.
    static func choose(cloud: () -> URL?, local: () -> URL?, outside root: URL?) -> (url: URL, dansICloud: Bool)? {
        if let dir = cloud(), !isInside(dir, root) { return (dir, true) }
        if let dir = local(), !isInside(dir, root) { return (dir, false) }
        return nil
    }

    /// True when `dir` is `root` or lies under it, symbolic links resolved.
    static func isInside(_ dir: URL, _ root: URL?) -> Bool {
        guard let root else { return false }
        return VaultPaths.relative(dir, under: root) != nil
    }

    /// Dernier recours quand même `Application Support` est inaccessible.
    private static func fallbackDirectory() -> URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("PinkhaSnapshots", isDirectory: true)
    }

    /// Décide s'il est temps d'écrire, à partir de la date du dernier
    /// instantané. Fonction pure — c'est elle qui est testée, pas l'horloge.
    public static func shouldRun(last: Date?,
                                 now: Date,
                                 wentToCloud: Bool = true,
                                 interval: TimeInterval = interval) -> Bool {
        guard let last else { return true }   // jamais sauvegardé : maintenant.
        // Resté en local alors qu'on visait iCloud : on repasse bien plus
        // tôt, pour rattraper dès que le conteneur devient disponible.
        let attente = wentToCloud ? interval : min(interval, retryInterval)
        // Une date future signale une horloge qui a reculé (changement de
        // fuseau, correction réseau). Refuser d'agir laisserait alors
        // l'utilisateur sans sauvegarde jusqu'à ce que le temps rattrape :
        // on préfère un instantané de trop.
        if last > now { return true }
        return now.timeIntervalSince(last) >= attente
    }

    /// Écrit un instantané si l'intervalle est écoulé. Ne lève jamais :
    /// une sauvegarde qui échoue ne doit pas empêcher l'app de fonctionner,
    /// mais elle est signalée à l'observabilité pour ne pas échouer en
    /// silence pendant des mois.
    @discardableResult
    public static func runIfDue(api: PinkhaApi, now: Date = Date()) -> Bool {
        runIfDue(series: .classic, now: now,
                 destination: { destination() },
                 write: { _ = try api.snapshotLibrary(dir: $0.path, keep: keep) },
                 // Les couvertures suivent la base dans iCloud (PRO-147).
                 // Seules les nouvelles ou modifiées sont copiées : après la
                 // première fois, ce passage ne coûte presque rien.
                 afterCloudWrite: { CoverBackup.mirrorToCloud() })
    }

    /// The vault's automatic snapshot (PHASE-2-VAULT-APP § 6.3): the
    /// classic cadence and rotation, into `Snapshots/Vault/<key>/`, outside
    /// the vault.
    ///
    /// A read cancelled by the suspension makes Rust abandon the snapshot
    /// (no file, no rotation). It then does not count as run, and the next
    /// passage to the background tries again.
    ///
    /// The folder comes from `prepareVaultDestination`, resolved when the
    /// vault opened: `url(forUbiquityContainerIdentifier:)` can block, and
    /// the background passage has iOS's grace period only (§ 7.3). It is
    /// resolved again once the snapshot is written, for the next passage —
    /// which so learns that iCloud came, or went.
    @discardableResult
    public static func runVaultIfDue(api: PinkhaApi, key: String, vaultRoot: URL?, now: Date = Date()) -> Bool {
        guard api.isVault() else { return false }
        let series = SnapshotSeries.vault(key: key)
        var destinationAsked = false
        let ran = runIfDue(series: series, now: now,
                           destination: {
                               destinationAsked = true
                               return preparedDestinations.destination(for: series, root: vaultRoot)
                                   ?? destination(for: series, outside: vaultRoot)
                           },
                           write: { _ = try api.snapshotVault(dir: $0.path, keep: keep) })
        if destinationAsked {
            prepareVaultDestination(key: key, vaultRoot: vaultRoot)
        }
        return ran
    }

    /// Resolves where the vault's snapshots go, ahead of the passage to the
    /// background that needs it. Blocking (iCloud): never on the main thread.
    public static func prepareVaultDestination(key: String, vaultRoot: URL?) {
        let series = SnapshotSeries.vault(key: key)
        preparedDestinations.remember(destination(for: series, outside: vaultRoot), for: series, root: vaultRoot)
    }

    static let preparedDestinations = PreparedDestinations()

    /// The cadence, apart from what is written: whether it is due, where
    /// to, and what is remembered afterwards. The tests drive it with their
    /// own `defaults` and `write`.
    static func runIfDue(series: SnapshotSeries,
                         now: Date,
                         defaults: UserDefaults = .standard,
                         destination: () -> (url: URL, dansICloud: Bool)?,
                         write: (URL) throws -> Void,
                         afterCloudWrite: () -> Void = {}) -> Bool {
        let derniere = defaults.object(forKey: series.lastRunDefaultsKey) as? Date
        let versICloud = defaults.bool(forKey: series.wentToCloudDefaultsKey)
        guard shouldRun(last: derniere, now: now, wentToCloud: versICloud) else { return false }
        guard let (dir, dansICloud) = destination() else {
            // Rare, and a library left without snapshots: an event, not a breadcrumb.
            Observability.captureAsEvent(message: "snapshot: no folder outside the library for the \(series.filePrefix) series")
            return false
        }
        do {
            let started = Date()
            try write(dir)
            log.notice("\(series.filePrefix, privacy: .public) snapshot written in \(Date().timeIntervalSince(started), privacy: .public) s (iCloud: \(dansICloud, privacy: .public))")
            defaults.set(now, forKey: series.lastRunDefaultsKey)
            defaults.set(dansICloud, forKey: series.wentToCloudDefaultsKey)
            if dansICloud { afterCloudWrite() }
            return true
        } catch {
            log.error("\(series.filePrefix, privacy: .public) snapshot failed: \(String(describing: error), privacy: .public)")
            Observability.capture(error)
            return false
        }
    }

    /// Demande à iOS de préparer le conteneur iCloud, sans rien en faire.
    ///
    /// À appeler tôt, hors du fil principal. Le premier accès au conteneur
    /// est ce qui déclenche sa mise à disposition ; s'en remettre au premier
    /// instantané, c'est garantir que celui-là tombera en local.
    public static func warmUpCloudContainer() {
        _ = FileManager.default.url(forUbiquityContainerIdentifier: nil)
    }

    /// Date du dernier instantané réussi, pour l'afficher dans les réglages.
    public static var lastRun: Date? { lastRun(of: .classic) }

    public static func lastRun(of series: SnapshotSeries) -> Date? {
        UserDefaults.standard.object(forKey: series.lastRunDefaultsKey) as? Date
    }

    /// Le dernier instantané est-il parti dans iCloud ? L'utilisateur doit
    /// pouvoir le savoir : « sauvegardé » sur le seul appareil qui peut
    /// tomber en panne n'a pas le même sens que « sauvegardé ailleurs ».
    public static var lastRunWentToCloud: Bool { lastRunWentToCloud(of: .classic) }

    public static func lastRunWentToCloud(of series: SnapshotSeries) -> Bool {
        UserDefaults.standard.bool(forKey: series.wentToCloudDefaultsKey)
    }
}
