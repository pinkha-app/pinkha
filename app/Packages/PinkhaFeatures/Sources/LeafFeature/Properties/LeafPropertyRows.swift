import SwiftUI
import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI

/// The properties under a leaf's title: icon, name, value, in three columns.
/// Drawn the same on a locked leaf: the text must not move when it locks.
struct LeafPropertyRows: View {
    let properties: LeafProperties
    /// The theme's text colour; the system's when it has none.
    let ink: Color?
    let onOpen: () -> Void
    let onOpenPublishDate: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(properties.shownCells) { cell in
                LeafPropertyLine(icon: PropertyIcon(cell.property.propertyType), name: Text(verbatim: cell.property.name),
                                 ink: ink, action: onOpen) { LeafPropertyValue(cell: cell) }
                    .accessibilityIdentifier("leaf-property-\(cell.property.name)")
            }
            if let date = properties.shownPublishDate {
                LeafPropertyLine(icon: PropertyIcon(symbol: "paperplane"), name: Text("Published"),
                                 ink: ink, action: onOpenPublishDate) {
                    Text(verbatim: PropertyDate(stored: date)?.text(withWeekday: true) ?? date)
                }
                .accessibilityIdentifier("leaf-property-published")
            }
            if properties.moreCount > 0 {
                Button(action: onOpen) {
                    HStack(spacing: 8) {
                        PropertyIcon(symbol: "chevron.down")
                        Text("\(properties.moreCount) more")
                    }
                    .font(.pinkha(.subheadline))
                    .foregroundStyle((ink ?? .primary).opacity(LeafPropertyLine<Text>.quiet))
                    .frame(minHeight: LeafPropertyLine<Text>.minHeight)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.pinkhaRowPress)
                .accessibilityIdentifier("leaf-properties-more")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// The list row around `LeafPropertyRows`, in the leaf and in its still page.
struct LeafPropertyRowsChrome: ViewModifier {
    func body(content: Content) -> some View {
        content
            .listRowBackground(Color.clear).listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 0, leading: 20, bottom: 14, trailing: 20))
            .moveDisabled(true).deleteDisabled(true)
    }
}

/// One line: the name in its column and the value beside it, or under it
/// once the text is too large for two columns.
struct LeafPropertyLine<Value: View>: View {
    /// The names, beside the values. Not `.secondary`: a theme brings its own
    /// text colour.
    static var quiet: Double { 0.72 }
    static var minHeight: CGFloat { 36 }

    let icon: PropertyIcon
    let name: Text
    let ink: Color?
    let action: () -> Void
    @ViewBuilder let value: Value

    @Environment(\.dynamicTypeSize) private var textSize
    @ScaledMetric(relativeTo: .subheadline) private var nameWidth: CGFloat = 112

    var body: some View {
        Button(action: action) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                icon
                let columns = textSize.isAccessibilitySize
                    ? AnyLayout(VStackLayout(alignment: .leading, spacing: 2))
                    : AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 12))
                columns {
                    name
                        .opacity(Self.quiet)
                        .frame(width: textSize.isAccessibilitySize ? nil : nameWidth, alignment: .leading)
                    value
                        .lineLimit(4)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .font(.pinkha(.subheadline))
            .foregroundStyle(ink ?? .primary)
            .multilineTextAlignment(.leading)
            .padding(.vertical, 7)
            .frame(minHeight: Self.minHeight)
            .contentShape(Rectangle())
        }
        .buttonStyle(.pinkhaRowPress)
        .accessibilityElement(children: .combine)
    }
}

struct LeafPropertyValue: View {
    let cell: LeafProperties.Cell

    var body: some View {
        if case .checkbox(let isOn) = cell.value {
            Image(systemName: isOn ? "checkmark.square.fill" : "square")
                .accessibilityLabel(isOn ? Text("Ticked") : Text("Not ticked"))
        } else if !cell.options.isEmpty {
            WrappingRow(spacing: 6) {
                ForEach(cell.options, id: \.self) { option in
                    OptionPill(option, color: cell.property.color(of: option))
                }
            }
        } else if let text = cell.text() {
            Text(verbatim: text)
        } else {
            Text("Empty").opacity(0.6)
        }
    }
}
