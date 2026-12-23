#if DEBUG
import Foundation

// The report of the trash probe (PHASE-2-VAULT-APP.md § 5.3, step S5).
//
// It answers one question on a real iPhone: what does
// `FileManager.trashItem(at:resultingItemURL:)` do in each case T1–T8? Its
// answer fills the decision table of § 5.3, which decides whether purging the
// Compost may go through the system trash (step R6). The report is the
// evidence, so it records facts only — never a conclusion the code drew.

/// One case of the protocol. The raw value is what the report and the screen
/// show, so it stays the design's numbering.
public enum TrashProbeCaseID: String, Codable, CaseIterable, Sendable, Identifiable {
    case t1 = "T1"
    /// T1 without `NSFileCoordinator`. The task asks for the call inside and
    /// outside coordination; § 5.2 always coordinates, so this one is the
    /// control, not a candidate implementation.
    case t1Uncoordinated = "T1u"
    case t2 = "T2"
    case t3 = "T3"
    case t4 = "T4"
    case t5 = "T5"
    case t6 = "T6"
    case t7 = "T7"
    case t8 = "T8"

    public var id: String { rawValue }

    /// Position in the protocol, so the report lists cases in design order
    /// whatever order they ran in.
    public var order: Int { Self.allCases.firstIndex(of: self) ?? Self.allCases.count }

    public var title: String {
        switch self {
        case .t1: "A .md file in Pinkha's iCloud container"
        case .t1Uncoordinated: "T1 without file coordination"
        case .t2: "A folder holding two .md files, in Pinkha's iCloud container"
        case .t3: "A .md file in a picked iCloud Drive folder (security-scoped bookmark)"
        case .t4: "A .md file in a picked Obsidian vault (security-scoped bookmark)"
        case .t5: "A .md file in the local fallback (app sandbox Documents)"
        case .t6: "A phantom .md file (evicted, not downloaded) in Pinkha's iCloud container"
        case .t7: "A .md file inside a folder named .trash, in Pinkha's iCloud container"
        case .t8: "T1 in Airplane Mode"
        }
    }

    public var location: TrashProbeLocation {
        switch self {
        case .t1, .t1Uncoordinated, .t2, .t6, .t7, .t8: .pinkhaContainer
        case .t3, .t4: .pickedFolder
        case .t5: .localFallback
        }
    }

    public var itemKind: TrashProbeItemKind { self == .t2 ? .folder : .file }

    public var isCoordinated: Bool { self != .t1Uncoordinated }

    /// What § 5.1 leads us to expect if `trashItem` behaves like Files does.
    /// Written down so a reader of the JSON can compare without the design.
    public var expectation: String {
        switch self {
        case .t1, .t1Uncoordinated, .t2, .t6:
            "Lands in Files › Recently Deleted; resulting URL under a .Trash folder; restorable."
        case .t3, .t4:
            "Unknown for a folder outside the container: Recently Deleted, an error, or something else."
        case .t5:
            "A local folder has no iCloud trash: an error, or a move into a local .Trash."
        case .t7:
            "The file goes to the system trash, not into the sibling .trash folder; the .trash folder itself never shows in Recently Deleted."
        case .t8:
            "Same as T1 once the network is back; offline, the call may succeed locally or fail."
        }
    }

    /// The checks a human makes afterwards for this case (§ 5.3).
    public var manualChecks: [String] {
        var checks: [String]
        switch location {
        case .pinkhaContainer, .pickedFolder:
            checks = [
                "iPhone, Files › Browse › Recently Deleted: is the item there, and under which name?",
                "Mac, Finder › iCloud Drive: has it disappeared from its folder? Is it in the Mac Trash, or in iCloud.com › Drive › Recently Deleted? Look after 1 min, then after 10 min.",
                "Restore it from Recently Deleted: does it come back to its original folder, and does `shasum -a 256` on the Mac match sha256 in before?",
            ]
        case .localFallback:
            checks = [
                "iPhone, Files › On My iPhone › Pinkha: has the item disappeared from its folder? Is there a .Trash folder (Files hides dot folders; check resulting_path)?",
                "iPhone, Files › Browse › Recently Deleted: does the item show up there at all?",
            ]
        }
        switch self {
        case .t4:
            checks.append("Obsidian (Mac or iPhone): does the file vanish from the vault without Obsidian complaining, and does it reappear after a restore?")
        case .t6:
            checks.append("The Mac must not still show the file after the iPhone trashed a copy it never downloaded.")
        case .t7:
            checks.append("The .trash folder itself must NOT appear in Recently Deleted: it was never trashed.")
        case .t8:
            checks.append("Turn the network back on, then repeat the first two checks.")
        default:
            break
        }
        return checks
    }
}

public enum TrashProbeLocation: String, Codable, Sendable {
    case pinkhaContainer = "pinkha-icloud-container"
    case pickedFolder = "picked-folder"
    case localFallback = "local-fallback"
}

public enum TrashProbeItemKind: String, Codable, Sendable {
    case file
    case folder
}

public enum TrashProbeStatus: String, Codable, Sendable {
    /// `trashItem` returned without throwing.
    case trashed
    /// `trashItem` (or the coordinator around it) threw.
    case failed
    /// The case could not be set up, so `trashItem` was never called.
    case skipped
}

/// The state of an item on disk at one moment.
public struct TrashProbeItemState: Codable, Equatable, Sendable {
    public var path: String
    public var exists: Bool
    /// SHA-256 of the content: of the file, or of a folder's sorted
    /// `name\0sha256\n` lines so a folder compares as a whole.
    public var sha256: String?
    public var isUbiquitous: Bool?
    /// `URLUbiquitousItemDownloadingStatus` raw value (`NSURLUbiquitousItemDownloadingStatusCurrent`…).
    public var downloadingStatus: String?
    public var isUploaded: Bool?
    /// True when a path component is `.Trash`, case-sensitively — the name of
    /// the system trash, as opposed to Obsidian's `.trash`.
    public var isInSystemTrashFolder: Bool

    public init(path: String, exists: Bool, sha256: String? = nil, isUbiquitous: Bool? = nil,
                downloadingStatus: String? = nil, isUploaded: Bool? = nil) {
        self.path = path
        self.exists = exists
        self.sha256 = sha256
        self.isUbiquitous = isUbiquitous
        self.downloadingStatus = downloadingStatus
        self.isUploaded = isUploaded
        self.isInSystemTrashFolder = TrashProbeItemState.isInSystemTrashFolder(path)
    }

    public static func isInSystemTrashFolder(_ path: String) -> Bool {
        path.split(separator: "/").contains(".Trash")
    }
}

/// An `NSError` taken apart, because the decision depends on the exact domain
/// and code (`featureUnsupported` is not the same answer as a permission
/// error), and an `NSError` does not encode itself.
public struct TrashProbeError: Codable, Equatable, Sendable {
    public var domain: String
    public var code: Int
    public var message: String
    public var userInfo: [String: String]
    public var underlying: [TrashProbeError]

    public init(domain: String, code: Int, message: String,
                userInfo: [String: String] = [:], underlying: [TrashProbeError] = []) {
        self.domain = domain
        self.code = code
        self.message = message
        self.userInfo = userInfo
        self.underlying = underlying
    }

    public init(_ error: any Error) {
        let ns = error as NSError
        var info: [String: String] = [:]
        var underlying: [TrashProbeError] = []
        for (key, value) in ns.userInfo {
            if key == NSUnderlyingErrorKey, let inner = value as? NSError {
                underlying.append(TrashProbeError(inner))
            } else if key == NSMultipleUnderlyingErrorsKey, let inners = value as? [NSError] {
                underlying.append(contentsOf: inners.map { TrashProbeError($0) })
            } else {
                info[key] = String(describing: value)
            }
        }
        self.init(domain: ns.domain, code: ns.code, message: ns.localizedDescription,
                  userInfo: info, underlying: underlying)
    }
}

public struct TrashProbeCaseResult: Codable, Equatable, Sendable, Identifiable {
    public var caseId: TrashProbeCaseID
    public var title: String
    public var location: TrashProbeLocation
    public var itemKind: TrashProbeItemKind
    public var coordinated: Bool
    public var ranAt: Date
    /// `NWPath.Status` when the case ran — what makes T8 valid or not.
    public var network: String
    public var status: TrashProbeStatus
    public var skipReason: String?
    public var before: TrashProbeItemState?
    public var error: TrashProbeError?
    public var resultingPath: String?
    public var sourceExistsAfter: Bool?
    public var result: TrashProbeItemState?
    /// The trashed copy hashes to the same bytes as the original.
    public var contentPreserved: Bool?
    public var durationMs: Double?
    public var expectation: String
    public var manualChecks: [String]
    /// Facts gathered while setting the case up (bookmark staleness, how the
    /// phantom looked on disk…).
    public var notes: [String]

    public var id: String { caseId.rawValue }

    public init(caseId: TrashProbeCaseID, ranAt: Date, network: String, status: TrashProbeStatus,
                skipReason: String? = nil, before: TrashProbeItemState? = nil,
                error: TrashProbeError? = nil, resultingPath: String? = nil,
                sourceExistsAfter: Bool? = nil, result: TrashProbeItemState? = nil,
                durationMs: Double? = nil, notes: [String] = []) {
        self.caseId = caseId
        self.title = caseId.title
        self.location = caseId.location
        self.itemKind = caseId.itemKind
        self.coordinated = caseId.isCoordinated
        self.ranAt = ranAt.wholeSeconds
        self.network = network
        self.status = status
        self.skipReason = skipReason
        self.before = before
        self.error = error
        self.resultingPath = resultingPath
        self.sourceExistsAfter = sourceExistsAfter
        self.result = result
        if let original = before?.sha256, let copy = result?.sha256 {
            self.contentPreserved = original == copy
        } else {
            self.contentPreserved = nil
        }
        self.durationMs = durationMs
        self.expectation = caseId.expectation
        self.manualChecks = caseId.manualChecks
        self.notes = notes
    }
}

public struct TrashProbeReport: Codable, Equatable, Sendable {
    public static let format = "pinkha-trash-probe"
    public static let currentVersion = 1

    public var format: String
    public var version: Int
    public var startedAt: Date
    public var osVersion: String
    public var deviceModel: String
    public var appBuild: String
    public var icloudContainerAvailable: Bool
    /// Probe folders left on disk. Pinkha never deletes them: the human does,
    /// from Files, once the checks are done.
    public var probeFolders: [String]
    public var cases: [TrashProbeCaseResult]
    public var manualChecks: [String]

    public init(startedAt: Date, osVersion: String, deviceModel: String, appBuild: String,
                icloudContainerAvailable: Bool, probeFolders: [String] = [],
                cases: [TrashProbeCaseResult] = []) {
        self.format = TrashProbeReport.format
        self.version = TrashProbeReport.currentVersion
        self.startedAt = startedAt.wholeSeconds
        self.osVersion = osVersion
        self.deviceModel = deviceModel
        self.appBuild = appBuild
        self.icloudContainerAvailable = icloudContainerAvailable
        self.probeFolders = probeFolders
        self.cases = cases
        self.manualChecks = TrashProbeReport.generalChecks
    }

    public static let generalChecks: [String] = [
        "Do the checks of each case in cases[].manual_checks; names to look for are in before.path.",
        "Note in the D1 table, per case: in Recently Deleted (yes/no, name), gone from the Mac (1 min / 10 min), restored to its place (yes/no), sha256 identical (yes/no).",
        "Afterwards, delete the leftover folders listed in probe_folders by hand, from Files. Pinkha never deletes them.",
    ]

    /// A later run of the same case replaces the earlier one: the report
    /// describes the latest attempt, the log keeps the others.
    public mutating func record(_ result: TrashProbeCaseResult) {
        cases.removeAll { $0.caseId == result.caseId }
        cases.append(result)
        cases.sort { $0.caseId.order < $1.caseId.order }
    }

    public mutating func addProbeFolder(_ path: String) {
        if !probeFolders.contains(path) { probeFolders.append(path) }
    }

    // MARK: Encoding

    public static func encoder() -> JSONEncoder {
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        return encoder
    }

    public static func decoder() -> JSONDecoder {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }

    public func encoded() throws -> Data {
        try TrashProbeReport.encoder().encode(self)
    }

    /// `trash-probe-20261216-101500.json`: UTC, so names sort in time order
    /// whatever the device's time zone — the snapshots' rule.
    public static func fileName(for date: Date) -> String {
        "trash-probe-\(stamp(for: date)).json"
    }

    public static func stamp(for date: Date) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(identifier: "UTC")
        formatter.dateFormat = "yyyyMMdd-HHmmss"
        return formatter.string(from: date)
    }
}

extension Date {
    /// The report's dates are ISO 8601 to the second; kept that way in memory
    /// too, so a report reads back equal to the one written.
    var wholeSeconds: Date {
        Date(timeIntervalSince1970: timeIntervalSince1970.rounded(.down))
    }
}
#endif
