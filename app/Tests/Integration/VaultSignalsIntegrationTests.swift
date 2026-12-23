import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore
@testable import LeafFeature

// Changes made by « another process » — another `NSFileCoordinator` with
// no presenter, as Obsidian or iCloud would write — reaching `PinkhaStore`
// and the open editors through the real presenter, the real debounce and
// the real `refresh_vault` (PHASE-2-VAULT-APP § 3.4, § 3.5, § 8.1 S3).

private struct SignalWorld {
    let base = FileManager.default.temporaryDirectory
        .appendingPathComponent("pinkha-signals-\(UUID().uuidString)", isDirectory: true)
    var vault: URL { base.appendingPathComponent("Vault", isDirectory: true) }

    var registry: VaultRegistry {
        let vault = self.vault
        return VaultRegistry(
            supportDirectory: base.appendingPathComponent("Support/Vaults", isDirectory: true),
            cachesDirectory: base.appendingPathComponent("Caches/Vaults", isDirectory: true),
            pinkhaRoot: { _ in vault })
    }

    /// What another app does: a coordinated write, its own coordinator.
    func writeElsewhere(_ name: String, _ text: String) {
        let url = vault.appendingPathComponent(name)
        var error: NSError?
        NSFileCoordinator(filePresenter: nil).coordinate(
            writingItemAt: url, options: FileManager.default.fileExists(atPath: url.path) ? .forReplacing : [],
            error: &error
        ) { target in
            try? Data(text.utf8).write(to: target, options: .atomic)
        }
    }

    func cleanUp() { try? FileManager.default.removeItem(at: base) }
}

@MainActor
private func eventually(timeout: Duration = .seconds(30), _ condition: () -> Bool) async -> Bool {
    let clock = ContinuousClock()
    let deadline = clock.now + timeout
    while !condition(), clock.now < deadline {
        try? await Task.sleep(for: .milliseconds(50))
    }
    return condition()
}

@MainActor
private func openStore(_ world: SignalWorld) async throws -> PinkhaStore {
    let registry = world.registry
    let record = try registry.pinkhaVault(iCloudAvailable: false)
    let store = PinkhaStore()
    store.vaultOpener = { VaultOpener.open(key: $0, registry: registry) }
    store.connect(backend: .vault(key: record.key))
    _ = await eventually { store.vaultStatus != .opening }
    #expect(store.vaultStatus == .open(record))
    return store
}

@MainActor
@Suite("Vault signals — changes from elsewhere", .serialized)
struct VaultSignalsIntegrationTests {

    @Test func aNoteWrittenByAnotherAppAppearsInTheLibrary() async throws {
        let world = SignalWorld(); defer { world.cleanUp() }
        let store = try await openStore(world)
        defer { store.disconnect() }
        #expect(store.leaves.isEmpty)

        world.writeElsewhere("From Obsidian.md", "# From Obsidian\n\nHello.\n")
        #expect(await eventually { store.leaves.map(\.titlePlain) == ["From Obsidian"] },
                "the presenter, the debounce and refresh_vault bring it in")
    }

    @Test func anOpenLeafReloadsWhenItsFileChangesAndNobodyTypes() async throws {
        let world = SignalWorld(); defer { world.cleanUp() }
        let store = try await openStore(world)
        defer { store.disconnect() }
        let api = try #require(store.api)
        let id = try api.createLeaf(title: "Shared")
        store.load()
        let tabs = TabManager()
        let vm = tabs.open(leafId: id, api: api)
        vm.load()
        #expect(vm.title == "Shared")

        let path = try #require(try FileManager.default.contentsOfDirectory(atPath: world.vault.path)
            .first { $0.hasPrefix("Shared") })
        let text = try String(contentsOf: world.vault.appendingPathComponent(path), encoding: .utf8)
        world.writeElsewhere(path, text + "\nA paragraph written on the Mac.\n")

        #expect(await eventually { store.vaultChange?.leafIds.contains(id) == true })
        tabs.vaultFilesChanged(leafIds: store.vaultChange?.leafIds ?? [])
        #expect(vm.blocks.contains { $0.content.plainText.contains("written on the Mac") })
        // The next save starts from the reloaded text: no conflict.
        try api.updateLeafTitle(id: id, newTitle: "Shared again")
    }

    @Test func whileTheAppIsAwayNothingIsHeardThenEverythingIsReadAgain() async throws {
        let world = SignalWorld(); defer { world.cleanUp() }
        let store = try await openStore(world)
        defer { store.disconnect() }

        store.vaultScenePhaseChanged(isActive: false)
        world.writeElsewhere("While away.md", "# While away\n")
        try await Task.sleep(for: .seconds(1.5))
        #expect(store.leaves.isEmpty, "no presenter in the background")

        store.vaultScenePhaseChanged(isActive: true)
        #expect(await eventually { store.leaves.map(\.titlePlain) == ["While away"] },
                "the return to the app reads the whole vault again")
    }

    @Test func ourOwnWritesAreNotNews() async throws {
        let world = SignalWorld(); defer { world.cleanUp() }
        let store = try await openStore(world)
        defer { store.disconnect() }
        _ = try #require(store.api).createLeaf(title: "Mine")
        store.load()
        // Our presenter hears the write (S1, § 1.6 bis); the refresh finds
        // the bytes Pinkha wrote and touches nothing.
        try await Task.sleep(for: .seconds(1.5))
        #expect(store.vaultChange == nil)
    }

    @Test func aPlaceholderLeafIsGreyedOutUntilItArrives() async throws {
        let world = SignalWorld(); defer { world.cleanUp() }
        try FileManager.default.createDirectory(at: world.vault, withIntermediateDirectories: true)
        let plist = try PropertyListSerialization.data(
            fromPropertyList: ["NSURLNameKey": "Away.md", "NSURLFileSizeKey": 12], format: .binary, options: 0)
        try plist.write(to: world.vault.appendingPathComponent(".Away.md.icloud"))
        let store = try await openStore(world)
        defer { store.disconnect() }
        let away = try #require(store.leaves.first { $0.titlePlain == "Away" })
        #expect(store.unavailableLeafIds == [away.id])

        // iCloud delivers it: the file arrives, the placeholder goes.
        world.writeElsewhere("Away.md", "# Away\n\nArrived.\n")
        var error: NSError?
        NSFileCoordinator(filePresenter: nil).coordinate(
            writingItemAt: world.vault.appendingPathComponent(".Away.md.icloud"), options: .forDeleting, error: &error
        ) { url in try? FileManager.default.removeItem(at: url) }
        #expect(await eventually { store.unavailableLeafIds.isEmpty })
        #expect(store.leaves.contains { $0.id == away.id }, "same leaf, same id")
    }
}
