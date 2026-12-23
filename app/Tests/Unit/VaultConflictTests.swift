import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore
@testable import LeafFeature

// The order of the conflict gestures (PHASE-2-VAULT-APP § 4.4), with a
// fake version store: the simulator makes no iCloud conflict. Every step
// lands in one journal, so the tests read the order.

private final class Journal {
    var steps: [String] = []
}

private final class FakeVersion: ConflictVersion {
    let name: String
    let journal: Journal
    let text: String
    var resolvedValues: [Bool] = []
    var isResolved: Bool = false {
        didSet {
            resolvedValues.append(isResolved)
            journal.steps.append("resolve \(name)")
        }
    }
    var modificationDate: Date? { Date(timeIntervalSince1970: 0) }
    var savingComputerName: String? { name }

    init(_ name: String, text: String, journal: Journal) {
        self.name = name
        self.text = text
        self.journal = journal
    }

    func replaceContents(of url: URL) throws { journal.steps.append("replace with \(name)") }
    func contents() throws -> Data { Data(text.utf8) }
}

private final class FakeVersionStore: ConflictVersionStore {
    let journal = Journal()
    lazy var versions: [FakeVersion] = [
        FakeVersion("iPad", text: "---\nid: x\n---\n# From the iPad\n\nBody.\n", journal: journal),
        FakeVersion("Mac", text: "# From the Mac\n", journal: journal),
    ]
    var inside = false

    func unresolvedVersions(at url: URL) -> [ConflictVersion] { versions.filter { !$0.isResolved } }

    func removeOtherVersions(at url: URL) throws {
        #expect(inside, "versions are removed inside a coordinated write")
        journal.steps.append("remove others")
    }

    func coordinateWrite(at url: URL, _ body: (URL) throws -> Void) throws {
        journal.steps.append("coordinate")
        inside = true
        defer { inside = false; journal.steps.append("end") }
        try body(url)
    }
}

@Suite("Vault conflicts — the order of the gestures")
struct VaultConflictResolverTests {
    let url = URL(fileURLWithPath: "/vault/Note.md")

    @Test func keepingTheCurrentVersionResolvesThenRemoves() throws {
        let store = FakeVersionStore()
        try VaultConflictResolver(store: store).keepCurrent(at: url)
        #expect(store.journal.steps == ["coordinate", "resolve iPad", "resolve Mac", "remove others", "end"])
    }

    @Test func keepingAnotherReplacesFirst() throws {
        let store = FakeVersionStore()
        try VaultConflictResolver(store: store).keepOther(1, at: url)
        #expect(store.journal.steps == [
            "coordinate", "replace with Mac", "resolve iPad", "resolve Mac", "remove others", "end",
        ])
    }

    @Test func keepingBothCopiesEveryVersionBeforeResolvingAny() throws {
        let store = FakeVersionStore()
        var copies: [(String, String?)] = []
        try VaultConflictResolver(store: store).keepBoth(at: url) { text, device in
            store.journal.steps.append("copy \(device ?? "?")")
            copies.append((text, device))
        }
        #expect(store.journal.steps == [
            "copy iPad", "copy Mac", "coordinate", "resolve iPad", "resolve Mac", "remove others", "end",
        ])
        #expect(copies.map(\.0) == store.versions.map(\.text), "byte for byte")
    }

    @Test func aFailedCopyResolvesNothingAndRemovesNothing() {
        let store = FakeVersionStore()
        struct Refused: Error {}
        #expect(throws: Refused.self) {
            try VaultConflictResolver(store: store).keepBoth(at: url) { _, _ in throw Refused() }
        }
        #expect(!store.journal.steps.contains("remove others"))
        #expect(store.versions.allSatisfy { !$0.isResolved })
    }

    @Test func aVersionIsNeverSetBackToUnresolved() throws {
        let store = FakeVersionStore()
        try VaultConflictResolver(store: store).keepCurrent(at: url)
        // Setting `false` raises an exception in the system (its doc).
        #expect(store.versions.allSatisfy { $0.resolvedValues == [true] })
    }

    @Test func thePreviewSkipsTheFrontmatter() {
        #expect(VaultConflictResolver.preview(of: "---\nid: 1\ntitle: x\n---\n# Title\n\nLine.\n") == "# Title\nLine.")
        #expect(VaultConflictResolver.preview(of: "a\nb\nc\nd\ne") == "a\nb\nc\nd")
    }
}

@Suite("Editor — blocks nested again for « keep both »")
struct NestBlocksTests {

    private func block(_ id: String, _ depth: Int) -> EditableBlock {
        EditableBlock(id: id, content: .text([InlineTextFfi(content: id, styles: [])]),
                      spans: [InlineTextFfi(content: id, styles: [])], done: false, depth: depth)
    }

    @MainActor
    @Test func flattenThenNestIsTheSameTree() {
        let flat = [block("a", 0), block("a1", 1), block("a1x", 2), block("a2", 1), block("b", 0)]
        let tree = LeafViewModel.nestBlocks(flat)
        #expect(tree.map(\.id) == ["a", "b"])
        #expect(tree[0].children.map(\.id) == ["a1", "a2"])
        #expect(tree[0].children[0].children.map(\.id) == ["a1x"])
        #expect(LeafViewModel.flattenBlocks(tree, depth: 0).map { "\($0.id)@\($0.depth)" }
                == flat.map { "\($0.id)@\($0.depth)" })
    }

    @MainActor
    @Test func aJumpOfDepthHangsUnderTheLastBlock() {
        let tree = LeafViewModel.nestBlocks([block("a", 0), block("deep", 3)])
        #expect(tree.map(\.id) == ["a"])
        #expect(tree[0].children.map(\.id) == ["deep"])
    }
}
