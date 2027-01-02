#if canImport(UIKit)
import PinkhaCore
import SwiftUI
import UIKit

/// A sort key a `SortMenuSections` can list: the Library's, the Books tab's.
public protocol SortMenuKey: Hashable, Identifiable, CaseIterable
where AllCases: RandomAccessCollection {
    var label: LocalizedStringKey { get }
    var systemImage: String { get }
}

/// The icon of a sort menu: filled while the list is sorted or grouped,
/// empty while it is in the order made by hand.
public struct SortMenuIcon: View {
    public enum Place: String, CaseIterable, Sendable {
        case topBar = "line.3.horizontal.decrease.circle"
        case sectionHeader = "arrow.up.arrow.down.circle"
    }

    private let isSorted: Bool
    private let place: Place

    public init(isSorted: Bool, in place: Place = .topBar) {
        self.isSorted = isSorted
        self.place = place
    }

    static func symbol(isSorted: Bool, in place: Place) -> String {
        isSorted ? place.rawValue + ".fill" : place.rawValue
    }

    public var body: some View {
        Image(systemName: Self.symbol(isSorted: isSorted, in: place))
    }
}

/// One row of a sort menu, as Mail.app draws it: the selected row trades
/// its icon for a checkmark in the accent colour; the others keep their
/// icon in `.primary`, so the eye finds the active row at a glance.
public struct SortMenuOption: View {
    let label: LocalizedStringKey
    let systemImage: String
    let isSelected: Bool
    let accent: Color

    public init(label: LocalizedStringKey, systemImage: String, isSelected: Bool, accent: Color) {
        self.label = label
        self.systemImage = systemImage
        self.isSelected = isSelected
        self.accent = accent
    }

    public var body: some View {
        Label {
            Text(label)
        } icon: {
            // The Mac's menu draws the check mark itself (`MenuChoice`).
            if isSelected && !Platform.isMac {
                Image(uiImage: Self.tintedSymbol("checkmark", color: UIColor(accent)))
            } else {
                Image(systemName: systemImage)
            }
        }
    }

    /// iOS strips `.foregroundStyle` from an SF Symbol inside a Menu's
    /// `Button` label. A `UIImage` painted beforehand with `.alwaysOriginal`
    /// is one UIKit did not generate, so it cannot re-tint it.
    public static func tintedSymbol(_ name: String, color: UIColor) -> UIImage {
        let configuration = UIImage.SymbolConfiguration(textStyle: .body)
        let base = UIImage(systemName: name, withConfiguration: configuration) ?? UIImage()
        return base.withTintColor(color, renderingMode: .alwaysOriginal)
    }
}

/// A row of a menu of choices. The Mac's menus draw no icons, so a check
/// mark drawn as one is invisible there: only a toggle gets the system's own.
public struct MenuChoice<RowLabel: View>: View {
    private let isSelected: Bool
    private let select: () -> Void
    private let label: RowLabel

    public init(isSelected: Bool, select: @escaping () -> Void, @ViewBuilder label: () -> RowLabel) {
        self.isSelected = isSelected
        self.select = select
        self.label = label()
    }

    public var body: some View {
        if Platform.isMac {
            Toggle(isOn: Binding(get: { isSelected }, set: { _ in select() })) { label }
        } else {
            Button(action: select) { label }
        }
    }
}

/// « Sort by » and « Order », to put inside a `Menu`. Plain `Button`s, not
/// an inline `Picker`: on iOS 26 an inline Picker swallows the title of the
/// `Section` around it.
public struct SortMenuSections<Key: SortMenuKey>: View {
    @Binding var key: Key
    @Binding var ascending: Bool
    /// False for an order the user arranged by hand: reversing it silently
    /// would surprise.
    let showsOrder: Bool
    let accent: Color

    public init(key: Binding<Key>, ascending: Binding<Bool>, showsOrder: Bool, accent: Color) {
        self._key = key
        self._ascending = ascending
        self.showsOrder = showsOrder
        self.accent = accent
    }

    public var body: some View {
        Section("Sort by") {
            ForEach(Key.allCases) { option in
                MenuChoice(isSelected: key == option) { key = option } label: {
                    SortMenuOption(label: option.label, systemImage: option.systemImage,
                                   isSelected: key == option, accent: accent)
                }
            }
        }
        if showsOrder {
            Section("Order") {
                MenuChoice(isSelected: ascending) { ascending = true } label: {
                    SortMenuOption(label: "Ascending", systemImage: "arrow.up",
                                   isSelected: ascending, accent: accent)
                }
                MenuChoice(isSelected: !ascending) { ascending = false } label: {
                    SortMenuOption(label: "Descending", systemImage: "arrow.down",
                                   isSelected: !ascending, accent: accent)
                }
            }
        }
    }
}
#endif
