import Foundation
import SwiftUI

// ── Skin tones ────────────────────────────────────────────────────────────────

/// The five Fitzpatrick modifiers Unicode applies to people emoji
/// (U+1F3FB–U+1F3FF), light to dark — the order of Apple's emoji keyboard.
/// `nil` wherever a tone is optional means the default yellow.
public enum SkinTone: Int, CaseIterable, Sendable, Identifiable {
    case light, mediumLight, medium, mediumDark, dark

    public var id: Int { rawValue }

    /// The modifier code point itself.
    public var modifier: Unicode.Scalar {
        // 0x1F3FB…0x1F3FF are all valid scalars.
        Unicode.Scalar(0x1F3FB + UInt32(rawValue)) ?? "\u{1F3FB}"
    }

    /// What VoiceOver reads on the palette's swatch (CLDR names).
    public var accessibilityName: LocalizedStringKey {
        switch self {
        case .light: "Light skin tone"
        case .mediumLight: "Medium-light skin tone"
        case .medium: "Medium skin tone"
        case .mediumDark: "Medium-dark skin tone"
        case .dark: "Dark skin tone"
        }
    }

    /// Stable test handle of a swatch; the default one is `skin-tone-default`.
    static func accessibilityIdentifier(_ tone: SkinTone?) -> String {
        tone.map { "skin-tone-\($0.rawValue + 1)" } ?? "skin-tone-default"
    }
}

/// The last tone chosen for each emoji, as Apple's keyboard remembers it:
/// a local preference keyed by the base emoji, never synced, never in the
/// library. Removing the entry brings the yellow back.
public struct SkinTonePreferences {
    public static let key = "leaf.icon.skinTones"
    private let defaults: UserDefaults

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    /// Every remembered tone, by base emoji.
    public var all: [String: SkinTone] {
        let raw = defaults.dictionary(forKey: Self.key) as? [String: Int] ?? [:]
        return raw.compactMapValues(SkinTone.init(rawValue:))
    }

    public func tone(for base: String) -> SkinTone? {
        all[base]
    }

    /// Remembers `tone` for `base`; `nil` forgets it (back to yellow).
    public func remember(_ tone: SkinTone?, for base: String) {
        var raw = defaults.dictionary(forKey: Self.key) as? [String: Int] ?? [:]
        raw[base] = tone?.rawValue
        defaults.set(raw, forKey: Self.key)
    }
}
