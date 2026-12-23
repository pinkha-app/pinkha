import Testing
import Foundation
@testable import LeafFeature

@Suite("Icon picker — skin tones, as Apple's emoji keyboard offers them")
struct SkinToneTests {

    private func item(_ emoji: String) throws -> IconCatalog.Item {
        try #require(IconCatalog.emoji.flatMap(\.items).first { $0.value == emoji })
    }

    // MARK: Catalogue

    @Test func theCatalogueParsesTonedFormsOffTheirBase() throws {
        let json = #"""
        [{"name":"People & Body","emojis":[
          {"e":"👋","en":"waving hand","fr":"signe de la main","k":["salut"],"v":"0.6",
           "t":["👋🏻","👋🏼","👋🏽","👋🏾","👋🏿"]},
          {"e":"👣","en":"footprints","fr":"traces de pas","v":"0.6"}]}]
        """#
        let raw = try JSONDecoder().decode([IconCatalog.EmojiGroup].self, from: Data(json.utf8))
        let items = IconCatalog.emojiSections(from: raw).flatMap(\.items)
        #expect(items.map(\.value) == ["👋", "👣"], "a toned form is not an item of its own")
        #expect(items[0].supportsSkinTones)
        #expect(items[0].toneVariants.count == 5)
        #expect(!items[1].supportsSkinTones)
    }

    @Test func peopleTakeTonesAndOthersDoNot() throws {
        #expect(try item("👋").supportsSkinTones)
        #expect(try item("🧑‍🚀").supportsSkinTones, "a ZWJ profession")
        #expect(try item("☝️").supportsSkinTones, "a base that needs VS16 on its own")
        #expect(try !item("😀").supportsSkinTones)
        #expect(try !item("🐶").supportsSkinTones)
        #expect(try !item("👪").supportsSkinTones, "Emoji_Modifier_Base, but no RGI toned form")
        let toned = IconCatalog.emoji.flatMap(\.items).filter(\.supportsSkinTones).count
        #expect(toned > 250, "every people emoji the system draws in five tones")
    }

    @Test func multiPersonEmojiShareOneToneForEveryone() throws {
        let pair = try item("🧑‍🤝‍🧑")
        #expect(pair.variant(.medium) == "🧑🏽‍🤝‍🧑🏽")
        let couple = try item("👫")
        #expect(couple.variant(.dark) == "👫🏿")
    }

    // MARK: Variants

    @Test func aVariantCarriesItsModifier() throws {
        let wave = try item("👋")
        #expect(wave.variant(nil) == "👋", "nil is the default yellow")
        for tone in SkinTone.allCases {
            let form = wave.variant(tone)
            #expect(form.unicodeScalars.contains(tone.modifier))
            #expect(form.count == 1, "one grapheme: a toned emoji is still one character")
        }
        #expect(try item("☝️").variant(.light) == "☝🏻", "the VS16 gives way to the modifier")
        #expect(try item("😀").variant(.dark) == "😀", "no tone, no change")
    }

    @Test func aTonedIconFindsItsFamily() throws {
        #expect(IconCatalog.toneFamily(of: "🙋🏾‍♀️")?.value == "🙋‍♀️")
        #expect(IconCatalog.toneFamily(of: "👋")?.value == "👋")
        #expect(IconCatalog.toneFamily(of: "📚") == nil)
    }

    @Test func searchFindsTheBaseThatCarriesTheTones() {
        let hits = IconCatalog.filter(IconCatalog.emoji, query: "signe de la main").flatMap(\.items)
        let wave = hits.first { $0.value == "👋" }
        #expect(wave?.variant(.mediumDark) == "👋🏾")
    }

    @Test func swatchesHaveDistinctNamesAndHandles() {
        let handles = Set(([nil] + SkinTone.allCases.map(Optional.some)).map(SkinTone.accessibilityIdentifier))
        #expect(handles.count == 6)
        #expect(SkinTone.medium.modifier == "\u{1F3FD}")
    }

    // MARK: Memory

    @Test func theLastToneIsRememberedPerEmoji() throws {
        let suite = "skin-tone-tests-\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let prefs = SkinTonePreferences(defaults: defaults)

        #expect(prefs.tone(for: "👋") == nil)
        prefs.remember(.mediumDark, for: "👋")
        prefs.remember(.light, for: "👍")
        #expect(prefs.tone(for: "👋") == .mediumDark)
        #expect(SkinTonePreferences(defaults: defaults).all == ["👋": .mediumDark, "👍": .light],
                "it survives a new reader: it is on disk")
        prefs.remember(nil, for: "👋")
        #expect(prefs.tone(for: "👋") == nil, "choosing yellow forgets the tone")
        #expect(prefs.tone(for: "👍") == .light)
    }
}
