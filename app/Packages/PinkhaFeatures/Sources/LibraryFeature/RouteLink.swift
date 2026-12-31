import PinkhaCore
import SwiftUI

/// Opens a page beside the list, on the iPad and the Mac.
struct RouteOpener {
    /// The page the wide column was opened with.
    let current: LibraryRoute?
    /// `nil`: the way the settings say.
    let open: @MainActor (LibraryRoute, PageOpenMode?) -> Void
}

extension EnvironmentValues {
    /// Set on the list that stands beside its pages; `nil` in a single stack.
    @Entry var routeOpener: RouteOpener?
}

/// A row that opens a leaf or a shelf.
///
/// Beside the pages, a `NavigationLink(value:)` never opened anything: the
/// list has a selection of its own, for « Select », and keeps the tap (#677).
/// There the row opens the page itself.
struct RouteLink<Label: View>: View {
    let route: LibraryRoute
    /// Drawn as a card apart from its neighbours, not as a line of the list.
    var isCard = false
    @ViewBuilder let label: Label

    @Environment(\.routeOpener) private var opener

    var body: some View {
        if let opener {
            let isCurrent = opener.current == route
            Button { opener.open(route, nil) } label: {
                HStack {
                    label
                        .frame(maxWidth: .infinity, alignment: .leading)
                    // The iPhone's rows say they open something.
                    if Platform.isMac {
                        Image(systemName: "chevron.forward")
                            .font(.pinkha(.footnote).weight(.semibold))
                            .foregroundStyle(.tertiary)
                            .accessibilityHidden(true)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(isCurrent ? .isSelected : [])
            .listRowBackground(background(isCurrent: isCurrent))
            .listRowSeparator(isCard ? .hidden : .automatic)
        } else {
            NavigationLink(value: route) { label }
                .listRowBackground(background(isCurrent: false))
                .listRowSeparator(isCard ? .hidden : .automatic)
        }
    }

    /// `nil` leaves the row its system background.
    private func background(isCurrent: Bool) -> AnyView? {
        let current = Color.primary.opacity(isCurrent ? 0.16 : 0)
        if isCard {
            return AnyView(
                RoundedRectangle(cornerRadius: 20, style: .continuous)
                    .fill(Color(uiColor: .secondarySystemGroupedBackground))
                    .overlay(current, in: .rect(cornerRadius: 20, style: .continuous))
                    .padding(.vertical, 3))
        }
        return isCurrent ? AnyView(current) : nil
    }
}
