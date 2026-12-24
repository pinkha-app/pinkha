import Testing
import Foundation
import SwiftUI
import UIKit
import PinkhaFFI
import PinkhaCore
@testable import LeafFeature

/// Inside the other suite, so that never two of them lay out a leaf at once:
/// finding the list of a leaf waits for its turn on the main queue.
extension ReadingPlaceIntegrationTests {
    /// The kinds of blocks Markdown and Obsidian bring, in the pictures of
    /// Recents and in the place a leaf was left at.
    @MainActor
    @Suite
    struct RecentCardBlocksIntegrationTests {
        enum Page: String, CaseIterable {
            case markdown, formulas, diagrams, asides, places, callouts
        }

        private func text(_ text: String) -> [InlineTextFfi] { [InlineTextFfi(content: text, styles: [])] }

        private func block(_ content: BlockContentFfi, _ children: [BlockFfi] = []) -> BlockFfi {
            BlockFfi(id: UUID().uuidString.lowercased(), content: content, children: children)
        }

        private func callouts() -> [BlockFfi] {
            [
                block(.callout(kind: "warning", title: text("Closed"), fold: .closed), [block(.text(text("Hidden words.")))]),
                block(.callout(kind: "tip", title: text("Opened"), fold: .fixed), [
                    block(.text(text("Shown words."))), block(.quote(icon: "", text: text("Said inside."))),
                ]),
                block(.text(text("Marked ") + [InlineTextFfi(content: "in yellow", styles: [.highlight("yellow")])] + text(" with a #tag."))),
            ]
        }

        private func leaf(_ blocks: [BlockFfi], in screen: LeafOnScreen, title: String = "Page") throws -> String {
            let leaf = try screen.api.createLeaf(title: title)
            for (index, block) in blocks.enumerated() {
                let json = String(decoding: try JSONEncoder().encode(block), as: UTF8.self)
                try screen.api.insertBlockTree(leafId: leaf, blockJson: json, parentId: nil, index: UInt32(index))
            }
            return leaf
        }

        private func leaf(_ page: Page, in screen: LeafOnScreen) throws -> String {
            switch page {
            case .markdown: try leaf(UITestBlockKindsSeed.markdownBlocks(), in: screen)
            case .formulas: try leaf(UITestBlockKindsSeed.formulaBlocks(), in: screen)
            case .diagrams: try leaf(UITestBlockKindsSeed.diagramBlocks(), in: screen)
            case .asides: try leaf(UITestBlockKindsSeed.asideBlocks(), in: screen)
            case .callouts: try leaf(callouts(), in: screen)
            case .places:
                try leaf(UITestBlockKindsSeed.placeBlocks(
                    bread: try leaf(UITestBlockKindsSeed.breadBlocks(), in: screen, title: "Bread"),
                    pdf: try UITestBlockKindsSeed.writePDF()), in: screen)
            }
        }

        /// The card drawn without opening the leaf.
        private func drawn(_ screen: LeafOnScreen) async throws -> PagePicture {
            let card = try #require(screen.recents.current.cards.first)
            screen.openNothing()
            let studio = PagePhotographer.Studio(
                settings: screen.settings, ambient: screen.ambient, store: screen.store, textSize: .large)
            let window = try #require(screen.window)
            return try #require(await PagePhotographer(pictures: screen.pictures)
                .picture(of: card.id, api: screen.api, in: window, studio: studio))
        }

        @Test(arguments: Page.allCases)
        func theCardShowsWhatThePageShows(_ page: Page) async throws {
            let screen = try LeafOnScreen()
            defer { screen.cleanUp() }
            screen.settings.appearance = .dark
            screen.open(try leaf(page, in: screen))
            await screen.settle(1.5)
            for _ in 0..<40 where DiagramRenderer.shared.isDrawing { await screen.settle(0.25) }
            await screen.settle(0.5)
            await screen.close()
            await screen.settle(0.8)
            let card = try #require(screen.recents.current.cards.first)
            let taken = try #require(await screen.pictures.fullSize(card.id))
            let drawn = try await drawn(screen)
            Attachment.record(try #require(taken.image.pngData()), named: "card-\(page.rawValue)-taken.png")
            Attachment.record(try #require(drawn.image.pngData()), named: "card-\(page.rawValue)-drawn.png")
            let difference = try ReadingPlaceIntegrationTests.difference(taken.image, drawn.image)
            #expect(difference < 0.01, "\(difference)")
        }

        // MARK: - The web

        @Test func drawingACardAsksNothingOfTheWeb() async throws {
            let screen = try LeafOnScreen()
            defer { screen.cleanUp() }
            URLProtocol.registerClass(WebWitness.self)
            defer { URLProtocol.unregisterClass(WebWitness.self) }
            WebWitness.asked.removeAll()
            screen.settings.linkPreviewsEnabled = true

            // New addresses: what was shown stays in memory.
            let site = "https://pictures.invalid/\(UUID().uuidString)"
            let picture = "\(site)/picture.png", cover = "\(site)/cover.png"
            let bread = try leaf([
                block(.heading(level: 2, text: text("The dough"))),
                block(.image(file: "\(site)/passage.png", caption: [], width: .full)),
            ], in: screen, title: "Bread")
            let read = try leaf([block(.text(text("Opened")))], in: screen)
            screen.open(read)
            await screen.settle(1)
            await screen.close()
            await screen.settle(0.8)
            // Written by another device, since the leaf was opened.
            for added in [
                block(.image(file: picture, caption: [], width: .full)),
                block(.embed(url: "\(site)/article")),
                block(.embed(url: "pinkha://leaf/\(bread)#The%20dough")),
            ] {
                try screen.api.insertBlockTree(
                    leafId: read, blockJson: String(decoding: try JSONEncoder().encode(added), as: UTF8.self),
                    parentId: nil, index: 1)
            }
            try screen.api.updateLeafCover(id: read, cover: cover)

            let withheld = try await drawn(screen)
            await screen.settle(0.5)
            #expect(WebWitness.asked.isEmpty, "\(WebWitness.asked)")
            Attachment.record(try #require(withheld.image.pngData()), named: "card-web-withheld.png")

            // Opened, the leaf shows them; and then its card does, from memory.
            screen.open(read)
            await screen.settle(2)
            let addresses = try [picture, cover].map { try #require(URL(string: $0)) }
            for _ in 0..<40 where !addresses.allSatisfy({ WebPictures.shared.known($0) != nil }) { await screen.settle(0.25) }
            #expect(WebWitness.asked.isSuperset(of: addresses.map(\.absoluteString)))
            await screen.close()
            await screen.settle(0.8)
            WebWitness.asked.removeAll()
            let shown = try await drawn(screen)
            await screen.settle(0.5)
            #expect(WebWitness.asked.isEmpty, "\(WebWitness.asked)")
            Attachment.record(try #require(shown.image.pngData()), named: "card-web-shown.png")
            #expect(try ReadingPlaceIntegrationTests.difference(withheld.image, shown.image) > 0.05)
        }

        // MARK: - The place

        /// The rows a closed callout hides are not in the list: counted as if
        /// they were, every place after it was off by as many blocks.
        @Test func aClosedCalloutDoesNotMoveThePlace() async throws {
            let screen = try LeafOnScreen()
            defer { screen.cleanUp() }
            let hidden = (0..<30).map { block(.text(text("Hidden \($0)"))) }
            let lines = (0..<80).map { block(.text(text("Line \($0). " + String(repeating: "Some words to read. ", count: 6)))) }
            let read = try leaf(
                [block(.callout(kind: "note", title: text("Closed"), fold: .closed), hidden)] + lines, in: screen)
            screen.open(read)
            await screen.settle()
            try await screen.scroll(to: 3_000)
            let before = try screen.topParagraph()
            await screen.close()
            let card = try #require(screen.recents.current.cards.first)
            let page = try #require(try screen.api.recentPage(cardId: card.id))
            let kept = try JSONDecoder().decode(LeafFfi.self, from: Data(page.leafJson.utf8)).blocks
                .first { $0.id == page.place?.blockId }
            #expect(kept?.content.plainText.hasPrefix(before.text) == true, "the block that was read, not one thirty blocks away")
            try screen.relaunch()
            screen.open(read)
            await screen.settle()
            let after = try screen.topParagraph()
            #expect(after.text == before.text)
            #expect(abs(after.y - before.y) < 1)
        }
    }
}

/// Answers every request to `pictures.invalid` itself, and remembers it.
private final class WebWitness: URLProtocol, @unchecked Sendable {
    nonisolated(unsafe) static var asked: Set<String> = []

    override class func canInit(with request: URLRequest) -> Bool { request.url?.host() == "pictures.invalid" }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        guard let url = request.url else { return }
        DispatchQueue.main.async { Self.asked.insert(url.absoluteString) }
        let picture = UIGraphicsImageRenderer(size: CGSize(width: 300, height: 200)).pngData { context in
            UIColor.systemOrange.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 300, height: 200))
        }
        let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: ["Content-Type": "image/png"])
        client?.urlProtocol(self, didReceive: response ?? URLResponse(), cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: picture)
        client?.urlProtocolDidFinishLoading(self)
    }
}
