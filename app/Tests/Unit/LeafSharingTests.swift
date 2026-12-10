import Testing
@testable import PinkhaCore

@Suite("LeafSharing — the name a shared file carries")
struct LeafSharingTests {

    @Test func keepsTheTitle() {
        #expect(LeafSharing.fileName(for: "Tarte tatin") == "Tarte tatin")
    }

    @Test func removesWhatAFileSystemRefuses() {
        #expect(LeafSharing.fileName(for: "Plans 2026/2027: draft?") == "Plans 2026 2027  draft")
        #expect(!LeafSharing.fileName(for: "a\nb").contains("\n"))
    }

    @Test func anEmptyTitleStillNamesTheFile() {
        #expect(LeafSharing.fileName(for: "") == "Leaf")
        #expect(LeafSharing.fileName(for: "  / ") == "Leaf")
    }

    @Test func aVeryLongTitleIsCut() {
        #expect(LeafSharing.fileName(for: String(repeating: "x", count: 300)).count == 80)
    }
}
