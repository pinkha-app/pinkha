import PinkhaFFI
import SwiftUI

/// The colours of a selection's options: Rust's `OPTION_COLORS`, and none.
public enum OptionColor: String, CaseIterable, Identifiable, Sendable {
    case none = ""
    case brown, orange, yellow, green, blue, purple, pink, red

    /// A name this build does not know is drawn without colour.
    public init(name: String?) { self = name.flatMap(OptionColor.init(rawValue:)) ?? .none }

    public var id: String { rawValue }
    /// What Rust stores, `nil` for no colour.
    public var name: String? { self == .none ? nil : rawValue }

    public var label: LocalizedStringKey {
        switch self {
        case .none:   "No color"
        case .brown:  "Brown"
        case .orange: "Orange"
        case .yellow: "Yellow"
        case .green:  "Green"
        case .blue:   "Blue"
        case .purple: "Purple"
        case .pink:   "Pink"
        case .red:    "Red"
        }
    }

    /// Dark in the dark and pale in the light, so the label colour reads on
    /// all of them. The same family as the highlights of a page.
    public var fill: Color {
        guard let shades else { return Color.primary.opacity(0.12) }
        return Color(uiColor: UIColor { Self.color($0.userInterfaceStyle == .dark ? shades.dark : shades.light) })
    }

    private var shades: (dark: UInt32, light: UInt32)? {
        switch self {
        case .none:   nil
        case .brown:  (0x5F4632, 0xE6CDB8)
        case .orange: (0x7F4300, 0xFFC78A)
        case .yellow: (0x6B5600, 0xFFE066)
        case .green:  (0x1F6130, 0xA9E5B4)
        case .blue:   (0x1F4E8C, 0xAFD4FF)
        case .purple: (0x5E3A8C, 0xDCC2FF)
        case .pink:   (0x8A2459, 0xFFBBD6)
        case .red:    (0x8A2020, 0xFFB8B2)
        }
    }

    private static func color(_ hex: UInt32) -> UIColor {
        UIColor(red: CGFloat(hex >> 16 & 0xFF) / 255, green: CGFloat(hex >> 8 & 0xFF) / 255,
                blue: CGFloat(hex & 0xFF) / 255, alpha: 1)
    }
}

/// One option of a selection, the same wherever it shows. Its text is always
/// the label colour: a coloured one would not stay readable.
public struct OptionPill: View {
    public enum Size { case small, regular }

    private let label: String
    private let color: OptionColor
    private let size: Size
    private let isTicked: Bool

    public init(_ label: String, color: OptionColor, size: Size = .regular, isTicked: Bool = false) {
        self.label = label; self.color = color; self.size = size; self.isTicked = isTicked
    }

    public var body: some View {
        HStack(spacing: 5) {
            if isTicked { Image(systemName: "checkmark").imageScale(.small) }
            Text(verbatim: label)
        }
        .font(.pinkha(size == .small ? .caption : .subheadline).weight(isTicked ? .semibold : .medium))
        // Not `.primary`: inside a borderless button it is the accent.
        .foregroundStyle(Color(uiColor: .label))
        .padding(.horizontal, size == .small ? 8 : 12)
        .padding(.vertical, size == .small ? 3 : 6)
        // A radius of its own, not half the height: a name on two lines would
        // turn a capsule into an egg.
        .background(color.fill, in: .rect(cornerRadius: size == .small ? PinkhaRadius.xs : PinkhaRadius.s,
                                          style: .continuous))
    }
}

public extension PropertyFfi {
    func color(of option: String) -> OptionColor { OptionColor(name: optionColors[option]) }
}
