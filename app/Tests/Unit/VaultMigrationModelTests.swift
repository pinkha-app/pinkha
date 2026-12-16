import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore

// The migration screen, without a library: what it offers for each state of
// the destination, what it shows while running, and what the report allows
// afterwards (PINKHA-CLOUD § 4).

private let pinkhaFolder = VaultRecord(key: "pinkha-folder", kind: .pinkhaLocal, displayName: "On My iPhone ▸ Pinkha ▸ Library")
private let obsidianFolder = VaultRecord(key: "obsidian", kind: .picked, displayName: "Documents ▸ Obsidian")

private func counts(leaves: UInt32 = 3, books: UInt32 = 1, rows: UInt32 = 2) -> MigrationCountsFfi {
    MigrationCountsFfi(liveLeaves: leaves, compostedLeaves: 0, liveBooks: books, compostedBooks: 0,
                       rows: rows, liveShelves: 1, compostedShelves: 0)
}

private func report(clean: Bool) -> MigrationReportFfi {
    MigrationReportFfi(
        clean: clean, resumed: false, snapshotPath: "/snapshots/pinkha-20261216-120000-before-migration.db",
        source: counts(), vault: clean ? counts() : counts(leaves: 2),
        assets: MigrationAssetsFfi(copied: 2, alreadyThere: 0, missing: 0, different: 0, heic: 0, heicFiles: []),
        mismatchCategories: clean ? [] : [
            MigrationCategoryFfi(kind: "leaf", category: "blocks", count: 2),
            MigrationCategoryFfi(kind: "book", category: "views", count: 1),
        ],
        mismatches: clean ? [] : [
            MigrationMismatchFfi(kind: "leaf", id: "a", field: "blocks[0]", category: "blocks"),
            MigrationMismatchFfi(kind: "leaf", id: "b", field: "blocks[3]", category: "blocks"),
            MigrationMismatchFfi(kind: "book", id: "c", field: "views[0]", category: "views"),
        ],
        skipped: [],
        normalisations: [MigrationNormalisationFfi(code: "N3", equivalence: true, count: 4)],
        text: clean ? "clean report" : "report with differences")
}

private struct Unreachable: Error {}

private final class FakeVaultMigration: VaultMigrationService, @unchecked Sendable {
    // `@unchecked`: the tests read and write it between awaits only.
    var states: [String: MigrationDestinationFfi]
    var outcome: Result<MigrationReportFfi, Error>
    var progressSent: [VaultMigrationProgress] = []
    var migratedInto: [String] = []
    var defaultFails = false
    /// Holds `migrate` until the test lets it go, to look at a run in progress.
    var gate: DispatchSemaphore?

    init(states: [String: MigrationDestinationFfi], outcome: Result<MigrationReportFfi, Error> = .success(report(clean: true))) {
        self.states = states
        self.outcome = outcome
    }

    func defaultDestination() throws -> VaultRecord {
        if defaultFails { throw VaultMigrationError.destinationUnavailable }
        return pinkhaFolder
    }

    func pickedDestination(_ url: URL) throws -> VaultRecord { obsidianFolder }

    func state(of destination: VaultRecord) throws -> MigrationDestinationFfi {
        guard let state = states[destination.key] else { throw Unreachable() }
        return state
    }

    func migrate(to destination: VaultRecord,
                 progress: @escaping @Sendable (VaultMigrationProgress) -> Void) throws -> MigrationReportFfi {
        migratedInto.append(destination.key)
        for sent in progressSent { progress(sent) }
        gate?.wait()
        return try outcome.get()
    }
}

@MainActor
@Suite("Vault migration — the screen's model")
struct VaultMigrationModelTests {

    private func checked(_ state: MigrationDestinationFfi) async -> (VaultMigrationModel, FakeVaultMigration) {
        let fake = FakeVaultMigration(states: [pinkhaFolder.key: state])
        let model = VaultMigrationModel(service: fake)
        await model.check()
        return (model, fake)
    }

    // MARK: What the destination allows

    @Test func anEmptyFolderIsOffered() async {
        let (model, _) = await checked(.empty)
        #expect(model.phase == .available(continuing: false))
        #expect(model.destination == pinkhaFolder)
        #expect(model.canMigrate)
    }

    @Test func anObsidianVaultWithOnlyItsSettingsIsOffered() async {
        let (model, _) = await checked(.obsidianOnly)
        #expect(model.phase == .available(continuing: false))
    }

    @Test func anInterruptedRunIsOfferedAsContinuing() async {
        let (model, _) = await checked(.interrupted)
        #expect(model.phase == .available(continuing: true))
        #expect(model.canMigrate)
    }

    @Test func aFolderHoldingOtherFilesIsNotOffered() async {
        let (model, _) = await checked(.notEmpty)
        #expect(model.phase == .unavailable(.notEmpty))
        #expect(!model.canMigrate)
        #expect(!model.askToMigrate())
        #expect(!model.confirming)
    }

    @Test func anAlreadyMigratedFolderIsNotOffered() async {
        let (model, _) = await checked(.migrated)
        #expect(model.phase == .unavailable(.alreadyMigrated))
        #expect(!model.canMigrate)
    }

    @Test func withoutAClassicLibraryThereIsNothingToConvert() async {
        let model = VaultMigrationModel(service: nil)
        await model.check()
        #expect(model.phase == .unavailable(.noClassicLibrary))
        #expect(!model.canMigrate)
    }

    @Test func anUnreachableDestinationSaysWhy() async {
        let fake = FakeVaultMigration(states: [:])
        fake.defaultFails = true
        let model = VaultMigrationModel(service: fake)
        await model.check()
        guard case .unavailable(.unreachable(let message)) = model.phase else {
            Issue.record("expected unreachable, got \(model.phase)")
            return
        }
        #expect(!message.isEmpty)
    }

    @Test func choosingAFolderChecksThatFolder() async {
        let fake = FakeVaultMigration(states: [pinkhaFolder.key: .notEmpty, obsidianFolder.key: .obsidianOnly])
        let model = VaultMigrationModel(service: fake)
        await model.check()
        #expect(model.phase == .unavailable(.notEmpty))
        await model.choose(folder: URL(fileURLWithPath: "/Obsidian"))
        #expect(model.destination == obsidianFolder)
        #expect(model.phase == .available(continuing: false))
    }

    // MARK: Running

    @Test func askingShowsTheConfirmationFirst() async {
        let (model, fake) = await checked(.empty)
        #expect(model.askToMigrate())
        #expect(model.confirming)
        #expect(fake.migratedInto.isEmpty)
    }

    @Test func aRunShowsItsStepAndCount() async throws {
        let (model, fake) = await checked(.empty)
        let gate = DispatchSemaphore(value: 0)
        fake.gate = gate
        fake.progressSent = [
            VaultMigrationProgress(step: .snapshot, done: 1, total: 1),
            VaultMigrationProgress(step: .leaves, done: 2, total: 3),
        ]
        let run = Task { await model.migrate() }
        // The progress hops to the main queue: give it a few turns.
        for _ in 0..<100 {
            if case .running(let progress) = model.phase, progress.step == .leaves { break }
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(model.isRunning)
        #expect(model.phase == .running(VaultMigrationProgress(step: .leaves, done: 2, total: 3)))
        if case .running(let progress) = model.phase {
            #expect(progress.fraction == 2.0 / 3.0)
        }
        // A second run cannot start while one runs.
        #expect(!model.askToMigrate())
        gate.signal()
        await run.value
        #expect(!model.isRunning)
    }

    @Test func aCleanReportOffersTheSwitch() async {
        let (model, fake) = await checked(.empty)
        model.askToMigrate()
        await model.migrate()
        #expect(fake.migratedInto == [pinkhaFolder.key])
        #expect(!model.confirming)
        #expect(model.report == report(clean: true))
        #expect(model.switchTarget == .vault(key: pinkhaFolder.key))
    }

    @Test func aReportWithDifferencesKeepsTheClassicLibrary() async {
        let fake = FakeVaultMigration(states: [pinkhaFolder.key: .empty], outcome: .success(report(clean: false)))
        let model = VaultMigrationModel(service: fake)
        await model.check()
        await model.migrate()
        guard let shown = model.report else {
            Issue.record("expected a report, got \(model.phase)")
            return
        }
        #expect(!shown.clean)
        #expect(shown.mismatchCategories.map { "\($0.kind)/\($0.category)/\($0.count)" } == ["leaf/blocks/2", "book/views/1"])
        #expect(shown.text == "report with differences")
        #expect(model.switchTarget == nil)
    }

    @Test func aFailureIsShownAndNothingIsOffered() async {
        let fake = FakeVaultMigration(states: [pinkhaFolder.key: .empty],
                                      outcome: .failure(PinkhaError.Storage(detail: "disk full")))
        let model = VaultMigrationModel(service: fake)
        await model.check()
        await model.migrate()
        guard case .failed(let message) = model.phase else {
            Issue.record("expected failed, got \(model.phase)")
            return
        }
        #expect(!message.isEmpty)
        #expect(model.switchTarget == nil)
        #expect(model.report == nil)
        // Checking again finds the half-written folder and offers to continue.
        fake.states[pinkhaFolder.key] = .interrupted
        await model.check()
        #expect(model.phase == .available(continuing: true))
    }

    @Test func aMigrationNotAllowedDoesNotRun() async {
        let (model, fake) = await checked(.notEmpty)
        await model.migrate()
        #expect(fake.migratedInto.isEmpty)
        #expect(model.phase == .unavailable(.notEmpty))
    }

    @Test func progressAfterTheEndIsDropped() async {
        let (model, _) = await checked(.empty)
        await model.migrate()
        model.show(VaultMigrationProgress(step: .verify, done: 1, total: 1))
        #expect(model.report != nil)
    }

    @Test func progressWithoutATotalHasNoFraction() {
        #expect(VaultMigrationProgress.starting.fraction == nil)
        #expect(VaultMigrationProgress(step: .assets, done: 5, total: 4).fraction == 1)
    }
}
