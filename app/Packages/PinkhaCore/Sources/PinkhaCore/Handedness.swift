import SwiftUI

/// The hand that holds the phone: floating buttons sit on its side, under
/// the thumb.
public enum Handedness: String, CaseIterable, Identifiable, Sendable {
    case left, right

    public var id: String { rawValue }

    public var label: LocalizedStringKey {
        switch self {
        case .left:  return "Left-handed"
        case .right: return "Right-handed"
        }
    }

    /// The side of the screen, whatever the direction of the language.
    public func edge(in direction: LayoutDirection) -> HorizontalAlignment {
        (self == .right) == (direction == .leftToRight) ? .trailing : .leading
    }
}
