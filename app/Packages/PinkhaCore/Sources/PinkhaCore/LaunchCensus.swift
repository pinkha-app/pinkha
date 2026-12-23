import Foundation
import PinkhaFFI

// ── Relevé au lancement ───────────────────────────────────────────────────
//
// La bibliothèque d'un appareil réel a disparu trois fois entre septembre et
// décembre 2026 (PRO-146). À chaque fois, on l'a découvert des semaines plus
// tard, et les journaux système qui auraient daté l'effacement avaient déjà
// été écrasés. Ce relevé existe pour que la prochaine fois — s'il y en a une —
// on le sache le jour même, avec l'état exact du disque à ce moment-là.
//
// Trois emplacements, choisis pour survivre à ce qu'on cherche à observer :
//
// - le relevé précédent vit dans le TROUSSEAU, qui est hors du conteneur de
//   l'app : un conteneur vidé ne l'emporte pas ;
// - le marqueur de conteneur vit DANS le conteneur, à côté de la base : sa
//   disparition est précisément le symptôme ;
// - le journal vit dans iCloud Drive, visible dans l'app Fichiers : c'est
//   l'historique qu'on n'avait pas.
//
// Rien de ce qui est relevé ne dit quoi que ce soit du contenu des notes :
// des tailles, des compteurs, des dates.

/// Ce que le disque contenait au lancement, mesuré AVANT d'ouvrir la base —
/// l'ouverture recrée un fichier vide, et effacerait l'indice.
public struct DiskState: Codable, Equatable, Sendable {
    public var databaseExisted: Bool
    public var databaseBytes: Int64
    public var walBytes: Int64
    public var coverCount: Int
    /// Le marqueur posé au premier lancement dans ce conteneur.
    public var containerMarkerFound: Bool

    public init(databaseExisted: Bool, databaseBytes: Int64, walBytes: Int64,
                coverCount: Int, containerMarkerFound: Bool) {
        self.databaseExisted = databaseExisted
        self.databaseBytes = databaseBytes
        self.walBytes = walBytes
        self.coverCount = coverCount
        self.containerMarkerFound = containerMarkerFound
    }
}

/// Un lancement : l'état du disque, ce que la bibliothèque contenait, et de
/// quoi relier les lancements entre eux.
public struct LaunchRecord: Codable, Equatable, Sendable {
    public var date: Date
    /// Identifiant écrit dans le marqueur de conteneur. Change quand le
    /// conteneur a été vidé : c'est la trace qu'on cherche.
    public var containerID: String
    public var appBuild: String
    public var osVersion: String
    public var disk: DiskState
    public var liveLeaves: UInt32
    public var compostedLeaves: UInt32
    public var liveBooks: UInt32
    public var liveShelves: UInt32

    public init(date: Date, containerID: String, appBuild: String, osVersion: String,
                disk: DiskState, liveLeaves: UInt32, compostedLeaves: UInt32,
                liveBooks: UInt32, liveShelves: UInt32) {
        self.date = date
        self.containerID = containerID
        self.appBuild = appBuild
        self.osVersion = osVersion
        self.disk = disk
        self.liveLeaves = liveLeaves
        self.compostedLeaves = compostedLeaves
        self.liveBooks = liveBooks
        self.liveShelves = liveShelves
    }

    /// Rien de visible : ni leaf, ni book, ni étagère. Le compost seul ne
    /// compte pas — une bibliothèque qui n'a que du compost paraît vide.
    public var isEmpty: Bool { liveLeaves == 0 && liveBooks == 0 && liveShelves == 0 }
}

/// Ce que le lancement courant dit, comparé au précédent.
public enum LaunchVerdict: Equatable, Sendable {
    /// Aucun lancement précédent connu sur cet appareil.
    case firstLaunch
    case normal
    /// Le marqueur du conteneur a disparu depuis le dernier lancement : le
    /// contenu du conteneur a été remplacé ou vidé, que la bibliothèque ait
    /// été pleine ou non.
    case containerReset(previous: LaunchRecord)
    /// Il y avait quelque chose au lancement précédent, il n'y a plus rien.
    case libraryVanished(previous: LaunchRecord)
    /// Mode vault : le dossier du vault ne s'ouvre plus (signet qui ne se
    /// résout plus, accès retiré, iCloud absent). Jamais confondu avec un
    /// vault vide (PHASE-2-VAULT-APP § 6.4).
    case vaultUnreachable(reason: String)

    /// Vrai quand le lancement mérite une alerte.
    public var isAlarming: Bool {
        switch self {
        case .firstLaunch, .normal: false
        case .containerReset, .libraryVanished, .vaultUnreachable: true
        }
    }
}

public enum LaunchCensus {

    // MARK: Décision — pure, c'est elle qui est testée

    /// Compare deux lancements.
    ///
    /// `libraryVanished` l'emporte sur `containerReset` : c'est la perte que
    /// l'utilisateur subit, alors que le vidage est sa cause probable. Un
    /// vidage sur une bibliothèque déjà vide reste signalé, parce que c'est
    /// le mécanisme qu'on cherche à attraper, pas seulement ses dégâts.
    public static func evaluate(previous: LaunchRecord?, current: LaunchRecord) -> LaunchVerdict {
        guard let previous else { return .firstLaunch }
        if !previous.isEmpty && current.isEmpty { return .libraryVanished(previous: previous) }
        if !current.disk.containerMarkerFound { return .containerReset(previous: previous) }
        return .normal
    }

    // MARK: Mesure du disque

    static let markerName = ".pinkha-container"

    /// Mesure `dir` (le dossier de la base) sans rien y créer.
    public static func measureDisk(in dir: URL, databaseName: String = "pinkha.db") -> DiskState {
        let fm = FileManager.default
        func size(_ name: String) -> Int64 {
            let attrs = try? fm.attributesOfItem(atPath: dir.appendingPathComponent(name).path)
            return (attrs?[.size] as? NSNumber)?.int64Value ?? 0
        }
        let covers = (try? fm.contentsOfDirectory(atPath: dir.appendingPathComponent("Covers").path))?.count ?? 0
        return DiskState(
            databaseExisted: fm.fileExists(atPath: dir.appendingPathComponent(databaseName).path),
            databaseBytes: size(databaseName),
            walBytes: size(databaseName + "-wal"),
            coverCount: covers,
            containerMarkerFound: fm.fileExists(atPath: dir.appendingPathComponent(markerName).path)
        )
    }

    /// Identifiant du conteneur, lu dans le marqueur — ou créé s'il manque.
    ///
    /// À appeler APRÈS `measureDisk` : la mesure doit voir l'absence du
    /// marqueur avant qu'on le repose.
    public static func containerID(in dir: URL) -> String {
        let url = dir.appendingPathComponent(markerName)
        if let data = try? Data(contentsOf: url),
           let id = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines),
           !id.isEmpty {
            return id
        }
        let id = UUID().uuidString
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try? Data(id.utf8).write(to: url, options: .atomic)
        return id
    }

    // MARK: Relevé précédent — dans le trousseau

    static let keychainKey = "launch.lastRecord"

    static let encoder: JSONEncoder = {
        let e = JSONEncoder()
        e.dateEncodingStrategy = .iso8601
        e.outputFormatting = [.sortedKeys]
        return e
    }()

    static let decoder: JSONDecoder = {
        let d = JSONDecoder()
        d.dateDecodingStrategy = .iso8601
        return d
    }()

    /// Un vault se compare à lui-même, jamais à la bibliothèque classique :
    /// une clé de trousseau par vault (§ 6.4).
    static func keychainKey(vault: String?) -> String {
        vault.map { "\(keychainKey).vault.\($0)" } ?? keychainKey
    }

    static func loadPrevious(vault: String? = nil) -> LaunchRecord? {
        guard let json = Keychain.load(keychainKey(vault: vault)) else { return nil }
        return try? decoder.decode(LaunchRecord.self, from: Data(json.utf8))
    }

    static func remember(_ record: LaunchRecord, vault: String? = nil) {
        guard let data = try? encoder.encode(record),
              let json = String(data: data, encoding: .utf8) else { return }
        Keychain.save(json, for: keychainKey(vault: vault))
    }

    // MARK: Journal — dans iCloud Drive

    /// Nombre de lignes conservées : quelques mois de lancements, quelques
    /// dizaines de kilo-octets.
    static let ledgerLimit = 1_000

    /// Ajoute `record` au journal. Bloquant (iCloud) : jamais sur le fil
    /// principal. Ne lève jamais — un journal qui échoue ne doit pas gêner
    /// l'app, et l'alerte Sentry, elle, est déjà partie.
    static func appendToLedger(_ record: LaunchRecord, verdict: LaunchVerdict) {
        guard let base = ledgerDirectory() else { return }
        let url = base.appendingPathComponent("launches.jsonl")
        struct Line: Encodable { let verdict: String; let record: LaunchRecord }
        guard let data = try? encoder.encode(Line(verdict: verdict.label, record: record)),
              let line = String(data: data, encoding: .utf8) else { return }
        let previous = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
        var lines = previous.split(separator: "\n", omittingEmptySubsequences: true).map(String.init)
        lines.append(line)
        if lines.count > ledgerLimit { lines.removeFirst(lines.count - ledgerLimit) }
        try? (lines.joined(separator: "\n") + "\n").write(to: url, atomically: true, encoding: .utf8)
    }

    /// `<conteneur iCloud>/Documents/Diagnostics/`, ou le repli local à côté
    /// de la base. Même logique que les instantanés, même raison : le repli
    /// local disparaîtrait avec le conteneur, mais c'est mieux que rien pour
    /// un utilisateur sans iCloud.
    static func ledgerDirectory() -> URL? {
        let fm = FileManager.default
        let base: URL
        if let cloud = fm.url(forUbiquityContainerIdentifier: nil) {
            base = cloud.appendingPathComponent("Documents", isDirectory: true)
        } else if let local = try? DatabaseLocation.directory() {
            base = local
        } else {
            return nil
        }
        let dir = base.appendingPathComponent("Diagnostics", isDirectory: true)
        do {
            try fm.createDirectory(at: dir, withIntermediateDirectories: true)
            return dir
        } catch {
            return nil
        }
    }

    // MARK: Orchestration

    /// Rassemble le relevé, le compare au précédent, le mémorise et signale
    /// ce qui doit l'être. Renvoie le verdict pour que l'interface puisse
    /// proposer une restauration.
    ///
    /// - Parameters:
    ///   - disk: l'état mesuré AVANT l'ouverture de la base.
    ///   - containerID: lu (ou posé) après la mesure.
    @discardableResult
    public static func record(api: PinkhaApi, disk: DiskState, containerID: String,
                              now: Date = Date()) -> LaunchVerdict? {
        guard let census = try? api.libraryCensus() else { return nil }
        let info = Bundle.main.infoDictionary
        let current = LaunchRecord(
            date: now,
            containerID: containerID,
            appBuild: "\(info?["CFBundleShortVersionString"] as? String ?? "?")+\(info?["CFBundleVersion"] as? String ?? "?")",
            osVersion: ProcessInfo.processInfo.operatingSystemVersionString,
            disk: disk,
            liveLeaves: census.liveLeaves,
            compostedLeaves: census.compostedLeaves,
            liveBooks: census.liveBooks,
            liveShelves: census.liveShelves
        )
        let verdict = evaluate(previous: loadPrevious(), current: current)
        remember(current)

        if verdict.isAlarming {
            // Un événement, pas une miette de pain : ce cas doit apparaître
            // dans le tableau de bord, pas attendre qu'une erreur l'emporte.
            Observability.captureAsEvent(message: verdict.sentryMessage(current: current))
        }
        Task.detached(priority: .utility) {
            appendToLedger(current, verdict: verdict)
        }
        return verdict
    }
}


// MARK: - Mode vault (PHASE-2-VAULT-APP § 6.4)

public extension LaunchCensus {

    /// Le relevé d'un vault ouvert, comparé au lancement précédent **du même
    /// vault**. Le relevé et le verdict viennent de Rust (R7 :
    /// `vault_launch_record`, `evaluate_vault_launch`, fantômes comptés
    /// présents) ; Swift ne fait que garder le précédent dans le trousseau.
    @discardableResult
    static func recordVault(api: PinkhaApi, key: String, now: Date = Date()) -> LaunchVerdict? {
        // Pas de marqueur de conteneur pour un vault : l'index est jetable,
        // et le vault vit ailleurs que le conteneur de l'app.
        guard let current = try? api.vaultLaunchRecord(vaultKey: key, containerMarkerFound: true) else { return nil }
        return assess(current: current, key: key, now: now, reason: nil)
    }

    /// Le vault ne s'est pas ouvert. Le relevé précédent n'est **pas**
    /// remplacé (`remember` vaut faux) : le prochain lancement réussi se
    /// comparera à la dernière fois où l'on a vu le vault.
    @discardableResult
    static func recordVaultUnreachable(key: String, reason: String) -> LaunchVerdict {
        let current = VaultLaunchRecordFfi(
            vaultKey: key, reachable: false, containerMarkerFound: true,
            census: LibraryCensusFfi(liveLeaves: 0, compostedLeaves: 0, liveBooks: 0, liveShelves: 0),
            placeholders: 0)
        return assess(current: current, key: key, now: Date(), reason: reason) ?? .vaultUnreachable(reason: reason)
    }

    private static func assess(current: VaultLaunchRecordFfi, key: String, now: Date, reason: String?) -> LaunchVerdict? {
        let stored = loadPreviousVault(key: key)
        let assessment = evaluateVaultLaunch(previous: stored?.ffi, current: current)
        if assessment.remember {
            rememberVault(StoredVaultLaunch(date: now, record: current), key: key)
        }
        let verdict: LaunchVerdict = switch assessment.verdict {
        case .firstLaunch: .firstLaunch
        case .normal: .normal
        case .libraryVanished: stored.map { .libraryVanished(previous: $0.launchRecord) } ?? .normal
        case .containerReset: stored.map { .containerReset(previous: $0.launchRecord) } ?? .normal
        case .vaultUnreachable: .vaultUnreachable(reason: reason ?? "unreachable")
        }
        if assessment.alarming {
            let census = current.census
            Observability.captureAsEvent(message:
                "[\(verdict.label)] vault=\(key) reason=\(reason ?? "-") leaves=\(census.liveLeaves) "
                + "placeholders=\(current.placeholders) books=\(census.liveBooks) "
                + "previous_leaves=\(stored.map { String($0.liveLeaves) } ?? "none")")
        }
        return verdict
    }

    private static func loadPreviousVault(key: String) -> StoredVaultLaunch? {
        guard let json = Keychain.load(keychainKey(vault: key)) else { return nil }
        return try? decoder.decode(StoredVaultLaunch.self, from: Data(json.utf8))
    }

    private static func rememberVault(_ record: StoredVaultLaunch, key: String) {
        guard let data = try? encoder.encode(record),
              let json = String(data: data, encoding: .utf8) else { return }
        Keychain.save(json, for: keychainKey(vault: key))
    }
}

/// Le relevé d'un vault tel que le trousseau le garde : les compteurs du
/// `VaultLaunchRecordFfi` de Rust, plus la date pour l'alerte.
struct StoredVaultLaunch: Codable, Equatable {
    var date: Date
    var vaultKey: String
    var liveLeaves: UInt32
    var compostedLeaves: UInt32
    var liveBooks: UInt32
    var liveShelves: UInt32
    var placeholders: UInt32

    init(date: Date, record: VaultLaunchRecordFfi) {
        self.date = date
        vaultKey = record.vaultKey
        liveLeaves = record.census.liveLeaves
        compostedLeaves = record.census.compostedLeaves
        liveBooks = record.census.liveBooks
        liveShelves = record.census.liveShelves
        placeholders = record.placeholders
    }

    var ffi: VaultLaunchRecordFfi {
        VaultLaunchRecordFfi(
            vaultKey: vaultKey, reachable: true, containerMarkerFound: true,
            census: LibraryCensusFfi(liveLeaves: liveLeaves, compostedLeaves: compostedLeaves,
                                     liveBooks: liveBooks, liveShelves: liveShelves),
            placeholders: placeholders)
    }

    /// Ce que l'alerte « bibliothèque vide » affiche.
    var launchRecord: LaunchRecord {
        LaunchRecord(date: date, containerID: "vault:\(vaultKey)", appBuild: "", osVersion: "",
                     disk: DiskState(databaseExisted: true, databaseBytes: 0, walBytes: 0, coverCount: 0,
                                     containerMarkerFound: true),
                     liveLeaves: liveLeaves, compostedLeaves: compostedLeaves,
                     liveBooks: liveBooks, liveShelves: liveShelves)
    }
}

extension LaunchVerdict {
    var label: String {
        switch self {
        case .firstLaunch: "firstLaunch"
        case .normal: "normal"
        case .containerReset: "containerReset"
        case .libraryVanished: "libraryVanished"
        case .vaultUnreachable: "vaultUnreachable"
        }
    }

    /// Message Sentry : des compteurs et des dates, jamais un titre.
    func sentryMessage(current: LaunchRecord) -> String {
        let prev: LaunchRecord? = switch self {
        case .containerReset(let p), .libraryVanished(let p): p
        case .firstLaunch, .normal, .vaultUnreachable: nil
        }
        let avant = prev.map {
            "previous \(ISO8601DateFormatter().string(from: $0.date)) container=\($0.containerID) leaves=\($0.liveLeaves) books=\($0.liveBooks)"
        } ?? "no previous"
        let d = current.disk
        return "[\(label)] \(avant) → now container=\(current.containerID) leaves=\(current.liveLeaves) books=\(current.liveBooks) "
            + "db_existed=\(d.databaseExisted) db_bytes=\(d.databaseBytes) wal_bytes=\(d.walBytes) covers=\(d.coverCount) "
            + "marker=\(d.containerMarkerFound) build=\(current.appBuild) os=\(current.osVersion)"
    }
}
