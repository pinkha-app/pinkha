import Foundation
import Testing
import UIKit
@testable import PinkhaCore

@Suite("What's new")
struct WhatsNewTests {
    private let defaults = UserDefaults(suiteName: "whats-new-\(UUID().uuidString)")!
    private var memory: WhatsNewMemory { WhatsNewMemory(defaults: defaults) }

    private func update(_ date: String) throws -> AppUpdate {
        try JSONDecoder().decode(AppUpdate.self, from: Data("""
            {"channel":"beta","version":"1.0","date":"\(date)","highlights":[]}
            """.utf8))
    }

    @Test func theAppCarriesItsUpdatesAndEverySymbolExists() {
        #expect(!AppUpdate.all.isEmpty)
        for highlight in AppUpdate.all.flatMap(\.highlights) {
            #expect(UIImage(systemName: highlight.symbol) != nil, "\(highlight.symbol)")
        }
    }

    @Test func aNewReaderIsToldNothing() throws {
        #expect(memory.unread(try update("2026-12-31"), hasUsedPinkhaBefore: false) == nil)
    }

    @Test func anUpdateIsToldOnce() throws {
        let newest = try update("2026-12-31")
        #expect(memory.unread(newest, hasUsedPinkhaBefore: true) == newest)
        memory.markSeen(newest)
        #expect(memory.unread(newest, hasUsedPinkhaBefore: true) == nil)
    }

    @Test func twoBetasOfOneVersionAreToldApart() throws {
        memory.markSeen(try update("2026-12-31"))
        let next = try update("2027-01-08")
        #expect(memory.unread(next, hasUsedPinkhaBefore: true) == next)
    }

    @Test func theWordsAndTheLinkFollowTheLanguage() {
        let wording = AppUpdate.Wording(en: "Faster", fr: "Plus rapide")
        #expect(wording(["fr-FR"]) == "Plus rapide")
        #expect(wording(["en"]) == "Faster")
        #expect(AppUpdate.archive(["fr"])?.path == "/fr/updates")
        #expect(AppUpdate.archive(["en"])?.path == "/updates")
    }
}
