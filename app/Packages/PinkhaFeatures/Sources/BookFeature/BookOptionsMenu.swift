import SwiftUI
import PinkhaCore
import PinkhaDesignSystem

/// The « … » at the top of a book's page: the book's settings, as a leaf
/// keeps its own in the « … » of its page. The toolbar above the rows is
/// left with what changes the view — its picker, search, sort, filters,
/// and the « + ».
struct BookOptionsMenu: View {
    @Bindable var vm: BookViewModel
    let onShowProperties: () -> Void
    let onShowDateGrouping: () -> Void
    @Environment(AppSettings.self) private var settings

    var body: some View {
        Menu {
            Section {
                Button(action: onShowProperties) {
                    Label("Properties…", systemImage: "slider.horizontal.3")
                }
                Button(action: onShowDateGrouping) {
                    Label {
                        Text("Group by date…")
                    } icon: {
                        // A grouping in use says so, in the accent: the
                        // toolbar's calendar used to.
                        if vm.dateGrouping != nil {
                            Image(uiImage: SortMenuOption.tintedSymbol(
                                "calendar", color: UIColor(settings.accentColor)))
                        } else {
                            Image(systemName: "calendar")
                        }
                    }
                }
            }
            Section {
                Button {
                    Haptic.toggle()
                    vm.toggleLock()
                } label: {
                    if vm.locked {
                        Label("Unlock", systemImage: "lock.open")
                    } else {
                        Label("Lock", systemImage: "lock")
                    }
                }
            }
        } label: {
            Image(systemName: "ellipsis")
        }
        // Neutral rows: the TabView's accent would tint every icon.
        .tint(.primary)
        .accessibilityLabel("Book options")
    }
}
