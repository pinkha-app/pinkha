import SwiftUI
import UIKit
import PinkhaCore

extension Composer.CreationContext {
    /// A book lands at the root or beside a shelf's leaves; inside a leaf or
    /// a book it has no place. One rule for `CreationMenu` and the Mac toolbar.
    public var acceptsNewBook: Bool {
        switch self {
        case .root, .shelf: true
        case .leaf, .book: false
        }
    }

    /// Shelves hold shelves; a leaf or a book does not.
    public var acceptsNewShelf: Bool { acceptsNewBook }
}

extension View {
    /// The Mac's creation buttons — leaf, book, shelf, and the library menu —
    /// in the toolbar, where the iPhone and iPad have `CreationMenu` (Gloire's choice, 2026-12-24). Does nothing elsewhere.
    ///
    /// Each screen that can be on top carries it: a toolbar belongs to the
    /// page that is showing, it is not inherited from the stack's root.
    public func macCreationToolbar() -> some View {
        modifier(MacCreationToolbar())
    }
}

extension View {
    /// Brings back a sidebar that folded away entirely (#790), from the top
    /// left of a section's first screen. Does nothing elsewhere.
    public func macShowSidebarButton(isShown: Bool = true) -> some View {
        modifier(MacShowSidebarButton(isShown: isShown, floats: false))
    }

    /// The same, over the page: for a screen without a bar, the Desk.
    public func macFloatingShowSidebarButton() -> some View {
        modifier(MacShowSidebarButton(isShown: true, floats: true))
    }
}

private struct MacShowSidebarButton: ViewModifier {
    let isShown: Bool
    let floats: Bool
    @Environment(Composer.self) private var composer
    @Environment(AppSettings.self) private var settings

    /// A leaf in full page hides the sidebar on its own: nothing to bring back.
    private var isNeeded: Bool {
        isShown && !composer.showsSidebar && settings.hidesFoldedSidebar
            && !(composer.pageFillsWindow && composer.selectedTab == .leaves)
    }

    func body(content: Content) -> some View {
        if UIDevice.current.userInterfaceIdiom != .mac {
            content
        } else if floats {
            content.overlay(alignment: .topLeading) {
                if isNeeded {
                    button
                        .labelStyle(.iconOnly)
                        .buttonStyle(.glass)
                        .padding(12)
                }
            }
        } else {
            content.toolbar {
                if isNeeded {
                    ToolbarItem(placement: .topBarLeading) { button }
                }
            }
        }
    }

    private var button: some View {
        Button {
            composer.showsSidebar = true
        } label: {
            Label("Show Sidebar", systemImage: "sidebar.leading")
        }
        .tint(.primary)
        .help(Text("Show Sidebar"))
    }
}

private struct MacCreationToolbar: ViewModifier {
    func body(content: Content) -> some View {
        if UIDevice.current.userInterfaceIdiom == .mac {
            content.toolbar {
                ToolbarItemGroup(placement: .primaryAction) {
                    CreationButtons()
                }
            }
        } else {
            content
        }
    }
}

/// Same actions and rules as `CreationMenu`, through the `Composer`: the
/// sheets they open are hosted once, by the app.
private struct CreationButtons: View {
    @Environment(Composer.self) private var composer
    @Environment(PinkhaStore.self) private var store

    var body: some View {
        // Beside an open leaf, shelf or book the bar cuts any word of ours
        // (« +… ») and keeps icons whole: one « + » there, its menu written
        // out, as on the iPhone (Gloire's choice, 2026-12-31).
        if case .root = composer.currentContext {
            button("+ Leaf", spokenAs: "New Leaf", help: "New leaf (⌘N)",
                   action: composer.openNewLeaf)
            button("+ Book", spokenAs: "New Book", help: "New book (⇧⌘N)",
                   action: composer.openNewBook)
            button("+ Shelf", spokenAs: "New Shelf", help: "New shelf (⌥⌘N)",
                   action: composer.openNewShelf)
        } else {
            Menu {
                CreationChoices(composer: composer)
            } label: {
                Label("Create", systemImage: "plus")
            }
            .tint(.primary)
        }
        moreMenu
    }

    /// Words, not icons — and at the text size the user chose: a label of our
    /// own keeps its font where the bar's own `Button(title)` is drawn at the
    /// system's 13 pt.
    /// Words, not icons: Gloire reads a word more easily than a small glyph.
    /// The bar keeps only the icon of a button that has one, whatever its
    /// label style (`.titleAndIcon`, a custom view, a plain style — tried on
    /// the Mac build, 2026-12-24; `windowToolbarLabelStyle` does not exist on
    /// iOS). A word alone stays a word. The tooltip names the shortcut.
    /// « + Leaf », not « New Leaf »: beside a leaf's own buttons the long names
    /// were cut to « N… » in a small window (Gloire's choice, 2026-12-31).
    private func button(_ title: LocalizedStringKey, spokenAs name: LocalizedStringKey,
                        help: LocalizedStringKey,
                        action: @escaping () -> Void) -> some View {
        Button(action: action) { ToolbarWord(title) }
            .help(Text(help))
            .accessibilityLabel(Text(name))
    }

    /// What Settings lists under « Library », within reach on the Mac.
    private var moreMenu: some View {
        Menu {
            if !store.isVaultMode {
                Menu {
                    Button { composer.showingNotionImport = true } label: {
                        Label("Notion", image: "import.notion")
                    }
                    Menu {
                        Button { composer.showingCraftTextBundleImport = true } label: {
                            Label("TextBundle", systemImage: "doc.zipper")
                        }
                        Button { composer.showingCraftCombinedImport = true } label: {
                            Label("TextBundle + Realm", systemImage: "arrow.triangle.merge")
                        }
                    } label: {
                        Label("Craft", image: "import.craft")
                    }
                    Button { composer.showingBearImport = true } label: {
                        Label("Bear", image: "import.bear")
                    }
                } label: {
                    Label("Import from…", systemImage: "square.and.arrow.down")
                }
                Divider()
            }
            Button { composer.showingDuplicates = true } label: {
                Label("Find duplicates", systemImage: "square.on.square")
            }
            Button { composer.showingBackup = true } label: {
                Label("Backup", systemImage: "externaldrive.badge.timemachine")
            }
            Divider()
            Button { composer.showingTrash = true } label: {
                Label("Trash", systemImage: "trash")
            }
            if !store.items.isEmpty {
                Divider()
                Button(role: .destructive) { composer.showingDeleteAllConfirm = true } label: {
                    Label("Delete all", systemImage: "trash.slash")
                }
            }
        } label: {
            // Everything in it acts on the library as a whole — and beside
            // a leaf's own « ··· » menu, « More » said nothing of which is which.
            ToolbarWord("Library")
        }
        .help(Text("Import, backup, compost"))
    }
}

/// A toolbar word at the app's text size. A custom label keeps its font in
/// the bar, but loses the bar's colours: they are set here, dimmed when the
/// button is disabled.
private struct ToolbarWord: View {
    let title: LocalizedStringKey
    @Environment(\.isEnabled) private var isEnabled

    init(_ title: LocalizedStringKey) { self.title = title }

    var body: some View {
        Text(title)
            .font(.pinkha(.body).weight(.semibold))
            .foregroundStyle(isEnabled ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
    }
}
