import Foundation
import Testing
import PinkhaCore
import PinkhaFFI

/// The Recents tab's model on the real core, with files of its own.
@MainActor
@Suite("Recents — the cards, from the screen to the file")
struct RecentsModelIntegrationTests {
    private final class Library {
        let folder: URL
        private(set) var api: PinkhaApi

        init() throws {
            folder = FileManager.default.temporaryDirectory
                .appendingPathComponent("recents-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            api = try PinkhaApi(dbPath: folder.appendingPathComponent("library.db").path)
            try api.openRecents(path: folder.appendingPathComponent("recents.db").path)
        }

        func relaunch() throws {
            api = try PinkhaApi(dbPath: folder.appendingPathComponent("library.db").path)
            try api.openRecents(path: folder.appendingPathComponent("recents.db").path)
        }

        deinit { try? FileManager.default.removeItem(at: folder) }
    }

    private func open(_ titles: [String], in library: Library) throws -> (RecentsModel, [String: String]) {
        var leaves: [String: String] = [:]
        for title in titles {
            let id = try library.api.createLeaf(title: title)
            leaves[title] = id
            _ = try library.api.openRecent(leafId: id)
        }
        let recents = RecentsModel()
        recents.reload(from: library.api)
        return (recents, leaves)
    }

    private func titles(_ recents: RecentsModel) -> [String] { recents.current.cards.map(\.leaf.titlePlain) }

    private func card(_ title: String, in recents: RecentsModel) throws -> String {
        try #require(recents.allCards.first { $0.leaf.titlePlain == title }).id
    }

    @Test func aLeafOpenedTwiceHasOneCard() throws {
        let library = try Library()
        let (recents, leaves) = try open(["One", "Two"], in: library)
        _ = try library.api.openRecent(leafId: try #require(leaves["One"]))
        recents.reload()
        #expect(titles(recents).sorted() == ["One", "Two"])
        #expect(recents.current.activeCardId == (try card("One", in: recents)))
    }

    @Test func whatWasTakenOffComesBack() throws {
        let library = try Library()
        let (recents, _) = try open(["One", "Two", "Three"], in: library)
        let before = recents.groups
        let removal = try #require(recents.close([card("Two", in: recents)]))
        #expect(removal.closedCards == 1)
        #expect(titles(recents).count == 2)
        recents.reopen(removal)
        #expect(recents.groups == before)
        #expect(recents.errorMessage == nil)
    }

    @Test func cardsSentToAnotherGroupComeBack() throws {
        let library = try Library()
        let (recents, _) = try open(["One", "Two"], in: library)
        recents.addGroup(named: "Study")
        let study = recents.current.id
        recents.select(group: try #require(recents.groups.first).id)
        let before = recents.groups
        let relocation = try #require(recents.move([card("One", in: recents)], toGroup: study))
        #expect(relocation.movedCards == 1)
        #expect(titles(recents) == ["Two"])
        recents.sendBack(relocation)
        #expect(recents.groups == before)
        #expect(recents.errorMessage == nil)
    }

    /// While the finger moves, only the screen changes; the drop writes once.
    @Test func aCarriedCardIsWrittenWhenItIsDropped() throws {
        let library = try Library()
        let (recents, _) = try open(["One", "Two", "Three"], in: library)
        let before = titles(recents)
        let held = recents.current.cards[2].id
        recents.showHeld(held, at: 1)
        recents.showHeld(held, at: 0)
        #expect(titles(recents) == [before[2], before[0], before[1]])
        let onDisk = RecentsModel()
        onDisk.reload(from: library.api)
        #expect(titles(onDisk) == before)

        recents.dropHeld(held)
        try library.relaunch()
        onDisk.reload(from: library.api)
        #expect(titles(onDisk) == [before[2], before[0], before[1]])
    }

    @Test func aSelectionAcrossTwoGroupsMovesTogether() throws {
        let library = try Library()
        let (recents, _) = try open(["One", "Two", "Three"], in: library)
        let main = recents.currentGroupId
        recents.addGroup(named: "Garden", moving: [try card("One", in: recents)], opens: true)
        #expect(recents.current.name == "Garden")
        #expect(titles(recents) == ["One"])
        recents.addGroup(
            named: "Evening", moving: [try card("One", in: recents), try card("Two", in: recents)], opens: true)
        #expect(titles(recents).sorted() == ["One", "Two"])
        recents.select(group: main)
        #expect(titles(recents) == ["Three"])
    }

    @Test func aCompostedLeafTakesItsCardAlongAndBringsItBack() throws {
        let library = try Library()
        let (recents, leaves) = try open(["One", "Two"], in: library)
        let one = try #require(leaves["One"])
        try library.api.deleteLeaf(id: one)
        recents.reload()
        #expect(titles(recents) == ["Two"])
        try library.api.restoreLeaf(id: one)
        recents.reload()
        #expect(titles(recents).sorted() == ["One", "Two"])
    }

    @Test func searchingForgivesAccentsAndCase() throws {
        let library = try Library()
        let (recents, _) = try open(["Été au jardin", "Hiver"], in: library)
        #expect(recents.matches("ete") == [try card("Été au jardin", in: recents)])
        #expect(recents.matches("") == nil)
        #expect(recents.matches("zzz") == [])
    }

    @Test func aPinnedCardIsNotAPinnedLeaf() throws {
        let library = try Library()
        let (recents, leaves) = try open(["One"], in: library)
        recents.setPinned([try card("One", in: recents)], true)
        #expect(recents.current.cards[0].isPinned)
        #expect(try library.api.getLeafMeta(id: try #require(leaves["One"])).pinnedAt == nil)
    }
}
