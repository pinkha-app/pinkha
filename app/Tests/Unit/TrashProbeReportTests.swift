#if DEBUG
import Testing
import Foundation
@testable import PinkhaCore

// The trash probe's report is the evidence D1 rests on (PHASE-2-VAULT-APP.md
// § 5.3): a field that encodes wrong, or a case that silently replaces
// another, would fill the decision table with a false answer.
@Suite("Trash probe — report")
struct TrashProbeReportTests {

    private let start: Date = {
        var utc = Calendar(identifier: .gregorian)
        utc.timeZone = TimeZone(identifier: "UTC") ?? .current
        return utc.date(from: DateComponents(year: 2026, month: 12, day: 16, hour: 10, minute: 15, second: 7))
            ?? Date(timeIntervalSince1970: 0)
    }()

    private func report() -> TrashProbeReport {
        TrashProbeReport(startedAt: start, osVersion: "27.3", deviceModel: "iPhone18,1",
                         appBuild: "1.0+261216.1015", icloudContainerAvailable: true)
    }

    private func result(_ id: TrashProbeCaseID, status: TrashProbeStatus = .trashed,
                        beforeSha: String? = "aa", resultSha: String? = "aa") -> TrashProbeCaseResult {
        TrashProbeCaseResult(
            caseId: id, ranAt: start, network: "satisfied", status: status,
            before: TrashProbeItemState(path: "/c/Documents/pinkha-trash-probe-x/\(id.rawValue).md",
                                        exists: true, sha256: beforeSha),
            resultingPath: "/c/.Trash/\(id.rawValue).md",
            sourceExistsAfter: false,
            result: TrashProbeItemState(path: "/c/.Trash/\(id.rawValue).md", exists: true, sha256: resultSha),
            durationMs: 12.5)
    }

    @Test func theFileNameIsUTCAndSortsInTimeOrder() {
        #expect(TrashProbeReport.fileName(for: start) == "trash-probe-20261216-101507.json")
        let later = TrashProbeReport.fileName(for: start.addingTimeInterval(3_600))
        #expect(TrashProbeReport.fileName(for: start) < later)
    }

    @Test func keysAreSnakeCaseAndCaseIdsKeepTheDesignNumbering() throws {
        var report = report()
        report.record(result(.t1Uncoordinated))
        let json = String(decoding: try report.encoded(), as: UTF8.self)
        #expect(json.contains("\"case_id\" : \"T1u\""))
        #expect(json.contains("\"resulting_path\" : \"/c/.Trash/T1u.md\""))
        #expect(json.contains("\"icloud_container_available\" : true"))
        #expect(json.contains("\"format\" : \"pinkha-trash-probe\""))
        #expect(json.contains("\"started_at\" : \"2026-12-16T10:15:07Z\""))
        #expect(!json.contains("\\/"), "slashes in paths stay readable")
    }

    @Test func theReportRoundTrips() throws {
        var report = report()
        report.record(result(.t2))
        report.record(TrashProbeCaseResult(caseId: .t3, ranAt: start, network: "satisfied", status: .failed,
                                           error: TrashProbeError(domain: NSCocoaErrorDomain, code: 3328,
                                                                  message: "unsupported")))
        report.addProbeFolder("/c/Documents/pinkha-trash-probe-20261216-101507")
        let decoded = try TrashProbeReport.decoder().decode(TrashProbeReport.self, from: report.encoded())
        #expect(decoded == report)
    }

    @Test func aRerunReplacesTheCaseAndTheReportKeepsDesignOrder() {
        var report = report()
        report.record(result(.t7))
        report.record(result(.t1))
        report.record(result(.t1, status: .failed))
        #expect(report.cases.map(\.caseId) == [.t1, .t7])
        #expect(report.cases.first?.status == .failed)
    }

    @Test func aProbeFolderIsListedOnce() {
        var report = report()
        report.addProbeFolder("/a")
        report.addProbeFolder("/a")
        #expect(report.probeFolders == ["/a"])
    }

    /// `.Trash` is the system's; `.trash` is Obsidian's, and our Compost.
    @Test func onlyTheCapitalisedDotTrashIsTheSystemTrash() {
        #expect(TrashProbeItemState.isInSystemTrashFolder("/var/mobile/Library/Mobile Documents/.Trash/x.md"))
        #expect(!TrashProbeItemState.isInSystemTrashFolder("/vault/.trash/x.md"))
        #expect(!TrashProbeItemState.isInSystemTrashFolder("/vault/notes.Trash/x.md"))
    }

    @Test func contentPreservedComparesTheTwoDigests() {
        #expect(result(.t1).contentPreserved == true)
        #expect(result(.t1, resultSha: "bb").contentPreserved == false)
        #expect(result(.t1, beforeSha: nil).contentPreserved == nil)
    }

    @Test func anErrorKeepsDomainCodeUserInfoAndUnderlying() {
        let inner = NSError(domain: NSPOSIXErrorDomain, code: 1, userInfo: nil)
        let outer = NSError(domain: NSCocoaErrorDomain, code: CocoaError.featureUnsupported.rawValue, userInfo: [
            NSUnderlyingErrorKey: inner,
            NSFilePathErrorKey: "/c/x.md",
        ])
        let error = TrashProbeError(outer)
        #expect(error.domain == NSCocoaErrorDomain)
        #expect(error.code == 3328)
        #expect(error.userInfo[NSFilePathErrorKey] == "/c/x.md")
        #expect(error.underlying == [TrashProbeError(inner)])
        #expect(error.userInfo[NSUnderlyingErrorKey] == nil)
    }

    @Test func everyCaseTellsTheHumanWhatToCheck() {
        for id in TrashProbeCaseID.allCases {
            #expect(!id.manualChecks.isEmpty, "\(id.rawValue)")
            #expect(!id.expectation.isEmpty, "\(id.rawValue)")
        }
        #expect(TrashProbeCaseID.t7.manualChecks.contains { $0.contains(".trash folder itself") })
        #expect(TrashProbeCaseID.t8.manualChecks.contains { $0.contains("network back on") })
        #expect(!report().manualChecks.isEmpty)
    }

    @Test func onlyT1uRunsOutsideCoordinationAndOnlyT2IsAFolder() {
        #expect(TrashProbeCaseID.allCases.filter { !$0.isCoordinated } == [.t1Uncoordinated])
        #expect(TrashProbeCaseID.allCases.filter { $0.itemKind == .folder } == [.t2])
        #expect(TrashProbeCaseID.allCases.filter { $0.location == .pickedFolder } == [.t3, .t4])
    }

    @Test func theProbeOwnsOnlyWhatItNamed() {
        #expect(TrashProbe.isProbeOwned(URL(fileURLWithPath: "/c/pinkha-trash-probe-T1-x.md")))
        #expect(TrashProbe.isProbeOwned(URL(fileURLWithPath: "/c/.pinkha-trash-probe-T6-x.md.icloud")))
        #expect(!TrashProbe.isProbeOwned(URL(fileURLWithPath: "/c/Recettes.md")))
        #expect(!TrashProbe.isProbeOwned(URL(fileURLWithPath: "/c/.trash")))
        #expect(!TrashProbe.isProbeOwned(URL(fileURLWithPath: "/c/my-pinkha-trash-probe-T1.md")))
    }
}
#endif
