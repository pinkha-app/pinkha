import SwiftUI
import PinkhaFFI

/// The icon of a property's kind, in a column of its own: the symbols have
/// different widths, and the names after them would not line up.
public struct PropertyIcon: View {
    private let symbol: String
    @ScaledMetric(relativeTo: .body) private var width: CGFloat = 26

    public init(_ type: PropertyTypeFfi) { symbol = type.icon }
    public init(symbol: String) { self.symbol = symbol }

    public var body: some View {
        Image(systemName: symbol)
            .foregroundStyle(Color.pinkhaLabelSecondary)
            .frame(width: width)
            .accessibilityHidden(true)
    }
}
