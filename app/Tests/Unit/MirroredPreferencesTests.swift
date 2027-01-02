import Foundation
import PinkhaCore
import Testing

@Suite("Preferences that follow from one device to the others")
struct MirroredPreferencesTests {
    private struct Device {
        let name = "mirror-tests-\(UUID().uuidString)"
        let defaults: UserDefaults
        let preferences: MirroredPreferences

        init(recentStripKey: String) throws {
            defaults = try #require(UserDefaults(suiteName: name))
            preferences = MirroredPreferences(
                recentStripKey: recentStripKey, defaults: defaults, domain: name)
        }

        func forget() { defaults.removePersistentDomain(forName: name) }
    }

    @Test("sorts, settings and the Recent strip travel; where the library is stays")
    func whatTravels() throws {
        let phone = try Device(recentStripKey: "strip.vault.of-the-phone")
        let mac = try Device(recentStripKey: "strip.vault.of-the-mac")
        defer { phone.forget(); mac.forget() }
        phone.defaults.set("title", forKey: "leaves.sortKey")
        phone.defaults.set(true, forKey: "pinned.sortAsc")
        phone.defaults.set("b,a", forKey: "shelf.leaves.arrangement.s")
        phone.defaults.set("pink", forKey: "pinkha.settings.accentColor")
        phone.defaults.set(["b", "a"], forKey: "strip.vault.of-the-phone")
        phone.defaults.set("vault:of-the-phone", forKey: "pinkha.settings.libraryBackend")
        phone.defaults.set(420.0, forKey: "pinkha.mac.listWidth")

        let sent = phone.preferences.read()
        #expect(Set(sent.keys) == ["leaves.sortKey", "pinned.sortAsc", "shelf.leaves.arrangement.s", "pinkha.settings.accentColor",
                                   "recentlyViewed"])
        mac.preferences.apply(sent)

        #expect(mac.defaults.string(forKey: "leaves.sortKey") == "title")
        #expect(mac.defaults.bool(forKey: "pinned.sortAsc"))
        #expect(mac.defaults.string(forKey: "pinkha.settings.accentColor") == "pink")
        #expect(mac.defaults.stringArray(forKey: "strip.vault.of-the-mac") == ["b", "a"])
        // Read back, they are the very same texts: nothing seems to change.
        #expect(mac.preferences.read() == sent)
    }

    @Test("a name that is not shared is never written, whatever a file says")
    func foreignNamesAreRefused() throws {
        let mac = try Device(recentStripKey: "strip")
        defer { mac.forget() }
        let phone = try Device(recentStripKey: "strip")
        defer { phone.forget() }
        phone.defaults.set("x", forKey: "leaves.sortKey")
        let text = try #require(phone.preferences.read()["leaves.sortKey"])

        mac.preferences.apply(["pinkha.settings.libraryBackend": text, "AppleLanguages": text])

        #expect(mac.defaults.persistentDomain(forName: mac.name)?.isEmpty ?? true)
    }

    @Test("what the iPhone never set is removed, so the default shows")
    func forgetting() throws {
        let mac = try Device(recentStripKey: "strip.vault.mac")
        defer { mac.forget() }
        mac.defaults.set("pink", forKey: "pinkha.settings.accentColor")
        mac.defaults.set(["a"], forKey: "strip.vault.mac")
        mac.defaults.set("vault:x", forKey: "pinkha.settings.libraryBackend")

        mac.preferences.forget(["pinkha.settings.accentColor", "recentlyViewed",
                                "pinkha.settings.libraryBackend"])

        #expect(mac.defaults.object(forKey: "pinkha.settings.accentColor") == nil)
        #expect(mac.defaults.object(forKey: "strip.vault.mac") == nil)
        #expect(mac.defaults.string(forKey: "pinkha.settings.libraryBackend") == "vault:x")
    }

    @Test("the same settings encoded in another order read the same")
    func encodedSettingsAreStable() throws {
        let one = try Device(recentStripKey: "strip")
        let other = try Device(recentStripKey: "strip")
        defer { one.forget(); other.forget() }
        one.defaults.set(Data(#"{"a":1,"b":2}"#.utf8), forKey: "pinkha.settings.recentsClosing")
        other.defaults.set(Data(#"{"b":2,"a":1}"#.utf8), forKey: "pinkha.settings.recentsClosing")

        #expect(one.preferences.read() == other.preferences.read())
    }
}
