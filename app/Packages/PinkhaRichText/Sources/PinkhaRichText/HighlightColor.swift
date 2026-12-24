import UIKit
import PinkhaFFI

/// The colours of a highlight: the usual one and the six Obsidian writes as an
/// emoji (`==🟢Done==`). The same as on a published page (`page/palette.rs`),
/// where a test holds each to a contrast of 7 with the text on it.
enum HighlightColor: String, CaseIterable {
    case usual = ""
    case red, orange, yellow, green, blue, purple

    /// A name this build does not know is drawn as the usual colour.
    init(name: String) { self = HighlightColor(rawValue: name) ?? .usual }

    init?(emoji: Character) {
        guard let color = HighlightColor.allCases.first(where: { $0.emoji == emoji }) else { return nil }
        self = color
    }

    /// The very object that marks a run: UIKit keeps `.backgroundColor` on what
    /// is typed next, and drops attributes of our own.
    var band: UIColor { Self.bands[self] ?? .secondarySystemFill }

    /// The text on any band. A colour of its own would not stay readable.
    static let text = UIColor { $0.userInterfaceStyle == .dark ? .white : .black }

    static func of(_ attrs: [NSAttributedString.Key: Any]) -> HighlightColor? {
        guard let background = attrs[.backgroundColor] as? UIColor else { return nil }
        return allCases.first { $0.band == background }
    }

    var label: String {
        switch self {
        case .usual:  return String(localized: "Highlight")
        case .red:    return String(localized: "Red")
        case .orange: return String(localized: "Orange")
        case .yellow: return String(localized: "Yellow")
        case .green:  return String(localized: "Green")
        case .blue:   return String(localized: "Blue")
        case .purple: return String(localized: "Purple")
        }
    }

    /// In the menu, where a band made for a page would be too dark to tell.
    var swatch: UIColor {
        switch self {
        case .usual, .yellow: return .systemYellow
        case .red:    return .systemRed
        case .orange: return .systemOrange
        case .green:  return .systemGreen
        case .blue:   return .systemBlue
        case .purple: return .systemPurple
        }
    }

    private var emoji: Character? {
        switch self {
        case .usual:  return nil
        case .red:    return "🔴"
        case .orange: return "🟠"
        case .yellow: return "🟡"
        case .green:  return "🟢"
        case .blue:   return "🔵"
        case .purple: return "🟣"
        }
    }

    private static let bands: [HighlightColor: UIColor] = Dictionary(uniqueKeysWithValues: allCases.map { color in
        let (dark, light): (UInt32, UInt32) = switch color {
        case .red:    (0x8A2020, 0xFFB8B2)
        case .orange: (0x7F4300, 0xFFC78A)
        case .green:  (0x1F6130, 0xA9E5B4)
        case .blue:   (0x1F4E8C, 0xAFD4FF)
        case .purple: (0x5E3A8C, 0xDCC2FF)
        // One more in the last place, or the two could not be told apart.
        case .usual:  (0x6B5601, 0xFFE067)
        case .yellow: (0x6B5600, 0xFFE066)
        }
        return (color, UIColor { rgb($0.userInterfaceStyle == .dark ? dark : light) })
    })

    private static func rgb(_ hex: UInt32) -> UIColor {
        UIColor(red: CGFloat(hex >> 16 & 0xFF) / 255, green: CGFloat(hex >> 8 & 0xFF) / 255,
                blue: CGFloat(hex & 0xFF) / 255, alpha: 1)
    }
}
