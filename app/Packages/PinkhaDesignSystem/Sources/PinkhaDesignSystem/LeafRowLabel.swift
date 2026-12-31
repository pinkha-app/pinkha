import PinkhaCore
import SwiftUI

/// Icon, name and date of a leaf or a book: a row of the Library, and the
/// block that leads to a leaf inside another one.
public struct LeafRowLabel: View {
    public enum Style: Sendable {
        /// A line of a list: name and date.
        case row
        /// A card of its own: the icon and the name, on one line so that every
        /// card has the same height.
        case card
    }

    private let style: Style
    private let icon: String?
    private let symbolWithoutIcon: String
    private let title: String
    private let dateIso: String?

    public init(icon: String?, symbolWithoutIcon: String = "doc.text", title: String, dateIso: String?, style: Style = .row) {
        self.style = style
        self.icon = icon
        self.symbolWithoutIcon = symbolWithoutIcon
        self.title = title
        self.dateIso = dateIso
    }

    public var body: some View {
        HStack(spacing: 12) {
            iconSlot
            VStack(alignment: .leading, spacing: 4) {
                Group {
                    if title.isEmpty { Text("Untitled") } else { Text(verbatim: title) }
                }
                .font(.pinkha(.body).weight(.medium))
                .lineLimit(style == .card ? 1 : nil)
                if style == .row, let date = dateIso.flatMap(parsePinkhaDate) {
                    Text(date.formatted(.relative(presentation: .named, unitsStyle: .wide)))
                        .font(.pinkha(.caption))
                        .pinkhaQuiet()
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    @ViewBuilder
    private var iconSlot: some View {
        let side = MacTextSize.metric(34)
        if let icon, !icon.isEmpty {
            IconView(icon: icon, textStyle: .title2).frame(width: side, height: side)
        } else {
            Image(systemName: symbolWithoutIcon)
                .font(.pinkha(.body).weight(.medium))
                .foregroundStyle(.secondary)
                .frame(width: side, height: side)
                .background(.secondary.opacity(style == .row ? 0.12 : 0), in: .rect(cornerRadius: 8, style: .continuous))
        }
    }
}
