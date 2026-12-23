import CryptoKit
import Foundation
import Testing
import UIKit
import PinkhaCore
import PinkhaFFI
@testable import LeafFeature
@testable import Pinkha

@MainActor
@Suite("Diagrams — drawn on the device", .serialized)
struct DiagramIntegrationTests {
    private let dark = DiagramRenderer.Style(paper: "#1c1c1e", ink: "#ffffff", fontSize: 17)

    /// The library is the file its authors published, nothing else.
    @Test func theLibraryIsTheOnePublished() async throws {
        let library = try #require(await DiagramRenderer.library.value)
        let digest = SHA256.hash(data: Data(library.utf8)).map { String(format: "%02x", $0) }.joined()
        #expect(digest == "9b5293fd4b93ee841010d1089147c585d2a29a7f9605070d2a0d8d3c32f90820")
    }

    @Test(arguments: [
        ("flowchart TD\n A[Start] --> B{Good?}\n B -->|Yes| C[End]\n style C fill:#ffffaa", "Good?"),
        ("sequenceDiagram\n Alice->>John: Hello", "Hello"),
        ("pie title Pets\n \"Dogs\" : 3\n \"Cats\" : 1", "Dogs"),
        ("gantt\n title Plan\n dateFormat YYYY-MM-DD\n section One\n Work :a1, 2026-01-01, 30d", "Work"),
        ("classDiagram\n Animal <|-- Duck", "Duck"),
        ("stateDiagram-v2\n [*] --> Still", "Still"),
        ("erDiagram\n CUSTOMER ||--o{ ORDER : places", "ORDER"),
        ("mindmap\n root((Pinkha))\n  Notes", "Notes"),
    ])
    func theUsualKindsAreDrawn(source: String, word: String) async throws {
        let drawing = try await DiagramRenderer.shared.drawing(of: source, style: dark)
        #expect(drawing.size.width > 40 && drawing.size.height > 40)
        #expect(drawing.words.contains(word))
        #expect(inkShare(of: drawing.image(scale: 1)) > 0.002, "something is painted")
        let again = try await DiagramRenderer.shared.drawing(of: source, style: dark)
        #expect(again.page === drawing.page, "kept, not drawn twice")
    }

    @Test(arguments: ["flowchart TD\n A -->", "nonsense", ""])
    func whatIsNotADiagramSaysSo(source: String) async throws {
        do {
            _ = try await DiagramRenderer.shared.drawing(of: source, style: dark)
            Issue.record("drawn")
        } catch DiagramRenderer.Failure.notUnderstood(let message) {
            #expect(!message.isEmpty)
        }
        _ = try await DiagramRenderer.shared.drawing(of: "graph LR\n A --> B", style: dark)
    }

    /// A diagram comes from whoever wrote the leaf: it runs nothing.
    @Test func aDiagramRunsNoScript() async throws {
        let source = """
            flowchart TD
              A["<img src=x onerror='document.body.dataset.ran=1'>Hi"] --> B
              click B "javascript:document.body.dataset.ran=1"
            """
        let drawing = try await DiagramRenderer.shared.drawing(of: source, style: dark)
        #expect(drawing.size.width > 0)
        #expect(try await DiagramRenderer.shared.pageMark("ran") == nil)
    }

    @Test func aPublishedPageCarriesThePicture() async throws {
        let api = try PinkhaApi(dbPath: ":memory:")
        let leafId = try api.createLeaf(title: "Plan")
        let json = try JSONEncoder().encode(BlockContentFfi.code(language: "mermaid", text: "graph LR\n A[One] --> B[Two]"))
        _ = try api.addBlock(leafId: leafId, blockContentJson: String(decoding: json, as: UTF8.self))
        let folder = NSTemporaryDirectory()
        let publisher = try Publisher(
            baseUrl: "", attest: NoAttest(), keychain: MemoryPublishKeychain(),
            cleaner: LocationStrippingCleaner(), diagrams: PageDiagrams())
        let preview = try await Task.detached {
            try publisher.previewPage(api: api, leafId: leafId, imagesDir: folder, coversDir: folder, language: "en")
        }.value
        #expect(preview.assets.count == 2, "one for each scheme")
        #expect(preview.html.contains("alt=\"Diagram: One, Two\""))
        #expect(!preview.html.contains("<script"))
        let asset = try #require(preview.assets.first)
        let picture = try #require(UIImage(data: asset.data))
        #expect(picture.size.width > 100)
    }

    @Test func aNewDiagramHasSomethingToShow() throws {
        let harness = try TypingHarness(text: "x")
        let id = try #require(harness.vm.addBlock(type: .diagram, afterId: harness.blockId))
        let block = try #require(harness.vm.blocks.first { $0.id == id })
        #expect(block.content.isDiagram)
        #expect(block.plainText == firstDiagram)
        #expect(try harness.stored()[1].content == .code(language: "mermaid", text: firstDiagram))
    }

    private func inkShare(of image: UIImage) -> Double {
        guard let picture = image.cgImage, let data = picture.dataProvider?.data as Data? else { return 0 }
        let painted = stride(from: 3, to: data.count, by: 4).filter { data[$0] > 40 }.count
        return Double(painted) / Double(max(picture.width * picture.height, 1))
    }
}

private final class NoAttest: AppAttestProvider {
    func isSupported() -> Bool { false }
    func generateKey() throws -> String { throw AttestError.Unsupported }
    func attestKey(keyId: String, clientDataHash: Data) throws -> Data { throw AttestError.Unsupported }
    func generateAssertion(keyId: String, clientDataHash: Data) throws -> Data { throw AttestError.Unsupported }
}
