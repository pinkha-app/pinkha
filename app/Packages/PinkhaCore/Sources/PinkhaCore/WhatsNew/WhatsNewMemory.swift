import Foundation

/// Which update the reader has already been told about.
public struct WhatsNewMemory {
    static let key = "whats-new.last-seen"
    private let defaults: UserDefaults

    public init(defaults: UserDefaults = .standard) { self.defaults = defaults }

    /// Someone who has just installed Pinkha has nothing to compare it with:
    /// everything is new to them, and nothing is announced.
    public func unread(_ newest: AppUpdate?, hasUsedPinkhaBefore: Bool) -> AppUpdate? {
        guard let newest else { return nil }
        guard let lastSeen = defaults.string(forKey: Self.key) else { return hasUsedPinkhaBefore ? newest : nil }
        return lastSeen == newest.id ? nil : newest
    }

    public var isEmpty: Bool { defaults.string(forKey: Self.key) == nil }

    public func markSeen(_ update: AppUpdate?) {
        guard let update else { return }
        defaults.set(update.id, forKey: Self.key)
    }
}
