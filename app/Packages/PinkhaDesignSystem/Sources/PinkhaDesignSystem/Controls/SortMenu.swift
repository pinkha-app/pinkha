#if canImport(UIKit)
import SwiftUI
import UIKit

/// A sort key a `SortMenuSections` can list: the Library's, the Books tab's.
public protocol SortMenuKey: Hashable, Identifiable, CaseIterable
where AllCases: RandomAccessCollection {
    var label: LocalizedStringKey { get }
    var systemImage: String { get }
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
            if isSelected {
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
                Button { key = option } label: {
                    SortMenuOption(label: option.label, systemImage: option.systemImage,
                                   isSelected: key == option, accent: accent)
                }
            }
        }
        if showsOrder {
            Section("Order") {
                Button { ascending = true } label: {
                    SortMenuOption(label: "Ascending", systemImage: "arrow.up",
                                   isSelected: ascending, accent: accent)
                }
                Button { ascending = false } label: {
                    SortMenuOption(label: "Descending", systemImage: "arrow.down",
                                   isSelected: !ascending, accent: accent)
                }
            }
        }
    }
}
#endif
