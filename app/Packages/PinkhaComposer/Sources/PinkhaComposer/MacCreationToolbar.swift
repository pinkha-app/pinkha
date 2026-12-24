import SwiftUI
import UIKit
import PinkhaCore

extension Composer.CreationContext {
    /// A book lands at the root or beside a shelf's leaves; inside a leaf or
    /// a book it has no place. One rule for the bubble and the Mac toolbar.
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
    /// in the toolbar, where the iPhone and iPad have the bubble at the
    /// bottom (Gloire's choice, 2026-12-24). Does nothing elsewhere.
    ///
    /// Each screen that can be on top carries it: a toolbar belongs to the
    /// page that is showing, it is not inherited from the stack's root.
    public func macCreationToolbar() -> some View {
        modifier(MacCreationToolbar())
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

/// Same actions and rules as the bubble's, through the `Composer`: the
/// sheets they open are hosted once, by the app.
private struct CreationButtons: View {
    @Environment(Composer.self) private var composer
    @Environment(PinkhaStore.self) private var store

    var body: some View {
        let context = composer.currentContext
        button("New Leaf", help: "New leaf (⌘N)", action: composer.openNewLeaf)
        button("New Book", help: "New book (⇧⌘N)", action: composer.openNewBook)
            .disabled(!context.acceptsNewBook)
        button("New Shelf", help: "New shelf (⌥⌘N)", action: composer.openNewShelf)
            .disabled(!context.acceptsNewShelf)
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
    private func button(_ title: LocalizedStringKey, help: LocalizedStringKey,
                        action: @escaping () -> Void) -> some View {
        Button(action: action) { ToolbarWord(title) }
            .help(Text(help))
    }

    /// The bubble's « … » menu, read top to bottom: on the Mac a toolbar menu
    /// opens downwards, so the bubble's bottom-up order is reversed here.
    private var moreMenu: some View {
        Menu {
            Button { composer.showingAllLeaves = true } label: {
                Label("All leaves", systemImage: "document.on.document")
            }
            Divider()
            if !store.isVaultMode {
                Menu {
                    Button { composer.showingNotionImport = true } label: {
                        Label("Notion", systemImage: "arrow.down.doc")
                    }
                    Menu {
                        Button { composer.showingCraftTextBundleImport = true } label: {
                            Label("TextBundle", systemImage: "doc.zipper")
                        }
                        Button { composer.showingCraftCombinedImport = true } label: {
                            Label("TextBundle + Realm", systemImage: "arrow.triangle.merge")
                        }
                    } label: {
                        Label("Craft", systemImage: "paintpalette")
                    }
                    Button { composer.showingBearImport = true } label: {
                        Label("Bear", systemImage: "pencil.and.list.clipboard")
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
        .help(Text("All leaves, import, backup, compost"))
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
