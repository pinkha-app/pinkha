import Foundation

/// The preferences that follow from one device to the others, as text Rust
/// compares and merges. A value nobody ever set is not here: the other
/// devices' then applies.
public struct MirroredPreferences: @unchecked Sendable {
    private static let prefixes = ["pinkha.settings.", "leaves.", "shelf.leaves.", "pinned.", "shelves.", "books."]
    private static let names: Set<String> = ["leaf.icon.recentEmojis", "pdfDarkPages"]
    /// Where this device's library is: never another's.
    private static let ofThisDevice: Set<String> = ["pinkha.settings.libraryBackend"]
    /// The Recent strip is kept under this device's own name of the library.
    private static let recentStrip = "recentlyViewed"

    private let defaults: UserDefaults
    private let domain: String
    private let recentStripKey: String

    public init(
        recentStripKey: String, defaults: UserDefaults = .standard,
        domain: String = Bundle.main.bundleIdentifier ?? ""
    ) {
        self.recentStripKey = recentStripKey
        self.defaults = defaults
        self.domain = domain
    }

    public func read() -> [String: String] {
        var values: [String: String] = [:]
        for (key, value) in defaults.persistentDomain(forName: domain) ?? [:] {
            guard let name = name(of: key), let text = Self.text(of: value) else { continue }
            values[name] = text
        }
        return values
    }

    public func forget(_ names: [String]) {
        for name in names {
            guard let key = key(of: name) else { continue }
            defaults.removeObject(forKey: key)
        }
    }

    public func apply(_ values: [String: String]) {
        for (name, text) in values {
            guard let key = key(of: name), let value = Self.value(of: text) else { continue }
            defaults.set(value, forKey: key)
        }
    }

    private func name(of key: String) -> String? {
        if key == recentStripKey { return Self.recentStrip }
        guard !Self.ofThisDevice.contains(key) else { return nil }
        let isShared = Self.names.contains(key) || Self.prefixes.contains { key.hasPrefix($0) }
        return isShared ? key : nil
    }

    private func key(of name: String) -> String? {
        if name == Self.recentStrip { return recentStripKey }
        return self.name(of: name) == nil ? nil : name
    }

    /// One text per value, the same from one launch to the next: an encoder
    /// may order a dictionary's keys differently each time, which would read
    /// as a change.
    private static func text(of value: Any) -> String? {
        var value = value
        if let data = value as? Data,
           let object = try? JSONSerialization.jsonObject(with: data),
           let sorted = try? JSONSerialization.data(withJSONObject: object, options: .sortedKeys) {
            value = sorted
        }
        let plist = try? PropertyListSerialization.data(fromPropertyList: [value], format: .xml, options: 0)
        return plist.flatMap { String(data: $0, encoding: .utf8) }
    }

    private static func value(of text: String) -> Any? {
        let list = try? PropertyListSerialization.propertyList(from: Data(text.utf8), format: nil)
        return (list as? [Any])?.first
    }
}
