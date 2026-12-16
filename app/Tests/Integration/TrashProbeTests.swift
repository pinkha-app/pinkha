#if DEBUG
import Testing
import Foundation
@testable import PinkhaCore

// The trash probe against a real temporary folder, with the real
// `FileManager.trashItem` and the real `NSFileCoordinator`. The simulator is
// not the iPhone — iCloud is absent here — so these tests lock the probe's
// own behaviour, and print what the simulator's trash does (look for
// `TRASH-PROBE-SIM` in the test log) without asserting it.
//
// Measured on 2026-12-16 (iOS 27.2 simulator): every case fails with
// NSCocoaErrorDomain 3328, featureUnsupported, “the volume “Data” doesn’t
// have one”, and the item stays where it was.
@Suite("Trash probe — against a temporary folder")
struct TrashProbeTests {

    private func makeFolder() throws -> URL {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha-trash-probe-test-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }

    private func printForTheRecord(_ result: TrashProbeCaseResult) throws {
        let json = String(decoding: try TrashProbeReport.encoder().encode(result), as: UTF8.self)
        print("TRASH-PROBE-SIM \(result.caseId.rawValue)\n\(json)")
    }

    /// The one property that must hold whatever `trashItem` answers: the item
    /// is never lost by the probe. A success leaves it at the resulting URL; a
    /// failure leaves it where it was.
    private func expectNothingLost(_ result: TrashProbeCaseResult) {
        switch result.status {
        case .trashed:
            #expect(result.sourceExistsAfter == false)
            #expect(result.resultingPath != nil)
            #expect(result.result?.exists == true)
            #expect(result.contentPreserved == true)
        case .failed:
            #expect(result.error != nil)
            #expect(result.sourceExistsAfter == true, "a refused trash must leave the item in place")
        case .skipped:
            Issue.record("\(result.caseId.rawValue) was skipped: \(result.skipReason ?? "")")
        }
    }

    @Test(arguments: [TrashProbeCaseID.t5, .t1Uncoordinated, .t2, .t7])
    func aCaseRunsAndLosesNothing(_ id: TrashProbeCaseID) throws {
        let folder = try makeFolder()
        let result = TrashProbe.run(id, in: folder, stamp: "test", network: "satisfied")
        try printForTheRecord(result)

        #expect(result.caseId == id)
        #expect(result.before?.exists == true)
        #expect(result.before?.sha256?.count == 64)
        #expect(result.coordinated == id.isCoordinated)
        #expect(result.durationMs != nil)
        expectNothingLost(result)
    }

    @Test func t2TrashesTheFolderWithBothFiles() throws {
        let folder = try makeFolder()
        let result = TrashProbe.run(.t2, in: folder, stamp: "test", network: "satisfied")
        #expect(result.itemKind == .folder)
        guard result.status == .trashed, let path = result.resultingPath else { return }
        let names = try FileManager.default.contentsOfDirectory(atPath: path).sorted()
        #expect(names == ["pinkha-trash-probe-T2-test-a.md", "pinkha-trash-probe-T2-test-b.md"])
    }

    /// T7 trashes a file out of a `.trash` folder and leaves the folder:
    /// only what the probe named is ever trashed.
    @Test func t7LeavesTheDotTrashFolderInPlace() throws {
        let folder = try makeFolder()
        let result = TrashProbe.run(.t7, in: folder, stamp: "test", network: "satisfied")
        #expect(result.before?.path.contains("/.trash/pinkha-trash-probe-T7-test.md") == true)
        var isDirectory: ObjCBool = false
        let dotTrash = folder.appendingPathComponent(".trash").path
        #expect(FileManager.default.fileExists(atPath: dotTrash, isDirectory: &isDirectory))
        #expect(isDirectory.boolValue)
        #expect(result.resultingPath?.hasPrefix(dotTrash) != true,
                "the system trash must not be our sibling .trash folder")
    }

    @Test func theProbeRefusesAFileItDidNotCreate() throws {
        let folder = try makeFolder()
        let userFile = folder.appendingPathComponent("Recettes.md")
        try Data("my notes".utf8).write(to: userFile)

        for coordinated in [true, false] {
            let outcome = TrashProbe.trash(userFile, coordinated: coordinated)
            #expect(outcome.resultingURL == nil)
            #expect((outcome.error as NSError?)?.domain == "TrashProbe")
        }
        #expect(try Data(contentsOf: userFile) == Data("my notes".utf8))
    }

    /// T6 needs a file iCloud has uploaded; a temporary folder never
    /// uploads, so the phantom is refused and its file stays where it is.
    @Test func aFileThatNeverUploadsGivesNoPhantomAndStaysPut() throws {
        let folder = try makeFolder()
        let file = folder.appendingPathComponent("pinkha-trash-probe-T6-test.md")
        try Data("x".utf8).write(to: file)
        var notes: [String] = []
        let phantom = TrashProbe.makePhantom(file, uploadTimeout: 1, notes: &notes)
        #expect(phantom == nil)
        #expect(notes.contains { $0.contains("Not uploaded") })
        #expect(FileManager.default.fileExists(atPath: file.path))
    }

    @Test func theReportIsWrittenAndReadsBack() throws {
        let folder = try makeFolder()
        var report = TrashProbeReport(startedAt: Date(timeIntervalSince1970: 1_797_000_000),
                                      osVersion: "sim", deviceModel: TrashProbe.deviceModel(),
                                      appBuild: "test", icloudContainerAvailable: false)
        report.record(TrashProbe.run(.t5, in: folder, stamp: "report", network: TrashProbe.networkStatus()))
        let url = try TrashProbe.write(report, into: folder)
        #expect(url.lastPathComponent == TrashProbeReport.fileName(for: report.startedAt))
        let decoded = try TrashProbeReport.decoder().decode(TrashProbeReport.self, from: Data(contentsOf: url))
        #expect(decoded == report)
        #expect(!decoded.deviceModel.isEmpty)
    }
}
#endif
