import Foundation
#if canImport(UIKit)
import UIKit
#endif

/// Pinkha's own icons: a picture of an object modelled in 3D.
public enum OwnIcon: String, CaseIterable, Sendable {
    case pot, bible

    /// Written as a symbol: the Rust core and the files of a vault already
    /// carry it, and a Pinkha that does not know it draws a page.
    public var stored: String { IconKind.symbolPrefix + "pinkha." + rawValue }

    public init?(stored: String) {
        guard let icon = Self.allCases.first(where: { $0.stored == stored }) else { return nil }
        self = icon
    }

    /// In the app's asset catalogue.
    public var assetName: String {
        switch self {
        case .pot: "PotIcon"
        case .bible: "BibleIcon"
        }
    }

    public var label: LocalizedStringResource {
        switch self {
        case .pot: "Clay pot"
        case .bible: "Bible"
        }
    }
}

/// What a stored icon string holds.
///
/// Leaves, books, shelves and callouts keep their icon as one `String`.
/// These kinds share that field, told apart by a prefix:
///
/// | stored             | kind                         |
/// |--------------------|------------------------------|
/// | `"📕"`             | `.emoji("📕")`               |
/// | `"sf:book.closed"` | `.symbol("book.closed")`     |
/// | `"sf:pinkha.pot"`  | `.own(.pot)`, one of Pinkha's 3D objects |
/// | `nil`, `""`        | `.none`                      |
///
/// The prefix is the contract with the icon picker and with the Rust core
/// (`domain::leaf::SYMBOL_ICON_PREFIX`), which drops symbol icons from the
/// Markdown export. Lives in PinkhaCore rather than the design system so
/// the UIKit tab switcher, one layer down, can read it too.
public enum IconKind: Equatable, Sendable {
    case emoji(String)
    case symbol(String)
    case own(OwnIcon)
    case none

    public static let symbolPrefix = "sf:"

    /// Drawn in place of a symbol name this OS does not know — a name
    /// picked on a newer iOS, or a typo in imported data. A neutral page
    /// rather than an empty gap.
    public static let fallbackSymbol = "doc"

    public static func parse(_ stored: String?) -> IconKind {
        guard let stored,
              !stored.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else { return .none }
        if let own = OwnIcon(stored: stored) { return .own(own) }
        if stored.hasPrefix(symbolPrefix) {
            return .symbol(String(stored.dropFirst(symbolPrefix.count)))
        }
        return .emoji(stored)
    }

    /// The string to store for an SF Symbol: `"sf:<name>"`.
    public static func storedValue(forSymbol name: String) -> String {
        symbolPrefix + name
    }

    /// `name` when `isAvailable` accepts it, `fallbackSymbol` otherwise.
    /// The availability check is injected so the rule is testable without
    /// depending on which symbols a given OS ships.
    public static func resolvedSymbolName(
        _ name: String,
        isAvailable: (String) -> Bool
    ) -> String {
        !name.isEmpty && isAvailable(name) ? name : fallbackSymbol
    }

    #if canImport(UIKit)
    /// `name` when this OS ships the symbol, `fallbackSymbol` otherwise.
    public static func resolvedSymbolName(_ name: String) -> String {
        resolvedSymbolName(name) { UIImage(systemName: $0) != nil }
    }

    /// UIKit counterpart of `IconView` for a symbol icon: the image for
    /// `name`, or the fallback symbol when this OS lacks it. Tint it from a
    /// semantic colour (`.label`), never a fixed one.
    public static func symbolImage(
        named name: String,
        configuration: UIImage.SymbolConfiguration? = nil
    ) -> UIImage? {
        UIImage(systemName: resolvedSymbolName(name), withConfiguration: configuration)
    }
    #endif
}
