import SwiftUI
import PinkhaComposer
import PinkhaCore

// The menu bar on the Mac, and the ⌘-hold overlay on an iPad with a keyboard.
// An iPhone shows neither, so nothing here reaches it.

extension FocusedValues {
    /// The composer of the window in front: the menus act on that window.
    @Entry var composer: Composer?
    /// False on a vault, where Rust refuses the classic library's imports.
    @Entry var offersClassicLibraryTools: Bool?
    @Entry var showsRecentsTab: Bool?
}

struct PinkhaCommands: Commands {
    @FocusedValue(\.composer) private var composer
    @FocusedValue(\.offersClassicLibraryTools) private var offersClassicLibraryTools
    @FocusedValue(\.showsRecentsTab) private var showsRecentsTab

    var body: some Commands {
        CommandGroup(replacing: .appSettings) {
            Button("Settings…") { composer?.showingSettings = true }
                .keyboardShortcut(",")
        }
        CommandGroup(replacing: .newItem) {
            Button("New Leaf") { composer?.openNewLeaf() }
                .keyboardShortcut("n")
            Button("New Book") { composer?.openNewBook() }
                .keyboardShortcut("n", modifiers: [.command, .shift])
            Button("New Shelf") { composer?.openNewShelf() }
                .keyboardShortcut("n", modifiers: [.command, .option])
        }
        CommandGroup(after: .newItem) {
            if offersClassicLibraryTools == true {
                Menu("Import From") {
                    Button("Notion…") { composer?.showingNotionImport = true }
                    Button("Bear…") { composer?.showingBearImport = true }
                    Button("Craft TextBundle…") { composer?.showingCraftTextBundleImport = true }
                    Button("Craft Database…") { composer?.showingCraftCombinedImport = true }
                }
            }
            Divider()
            Button("Backup…") { composer?.showingBackup = true }
            Button("Compost") { composer?.showingTrash = true }
                .keyboardShortcut(.delete, modifiers: [.command, .shift])
        }
        // The Mac's sidebar is ours (#636), the iPad's the system's.
        if UIDevice.current.userInterfaceIdiom == .mac {
            CommandGroup(replacing: .sidebar) {
                let title: LocalizedStringKey = composer?.showsSidebar == false ? "Show Sidebar" : "Hide Sidebar"
                Button(title) {
                    composer?.showsSidebar.toggle()
                }
                .keyboardShortcut("s", modifiers: [.control, .command])
            }
        } else {
            SidebarCommands()
        }
        // The Mac has no Dynamic Type: the app's own text size (`MacTextSize`).
        CommandGroup(after: .toolbar) {
            let size = MacTextSize.shared
            Button("Larger Text") { size.grow() }
                .keyboardShortcut("+")
                .disabled(!size.canGrow)
            Button("Smaller Text") { size.shrink() }
                .keyboardShortcut("-")
                .disabled(!size.canShrink)
            Button("Default Text Size") { size.reset() }
                .keyboardShortcut("0")
                .disabled(size.isDefault)
        }
        CommandMenu("Go") {
            ForEach(Section.shown(withRecents: showsRecentsTab ?? true), id: \.self) { section in
                Button(section.title) { composer?.selectedTab = section.tab }
                    .keyboardShortcut(section.key)
            }
            Divider()
            Button("Find") { composer?.selectedTab = .search }
                .keyboardShortcut("f")
        }
    }

    /// The five sections, in the sidebar's order: ⌘1 is the top one.
    enum Section: CaseIterable {
        case library, recents, books, inbox, search

        static func shown(withRecents: Bool) -> [Section] {
            allCases.filter { withRecents || $0 != .recents }
        }

        /// The section `step` rows below `tab` in the sidebar (above when
        /// negative), stopping at both ends like a list.
        static func tab(_ step: Int, from tab: Composer.TabKind, withRecents: Bool) -> Composer.TabKind {
            let sections = shown(withRecents: withRecents)
            guard let index = sections.firstIndex(where: { $0.tab == tab }) else { return tab }
            return sections[min(max(index + step, 0), sections.count - 1)].tab
        }

        var tab: Composer.TabKind {
            switch self {
            case .library: .leaves
            case .books: .books
            case .recents: .recents
            case .inbox: .inbox
            case .search: .search
            }
        }

        var title: LocalizedStringKey {
            switch self {
            case .library: "Library"
            case .books: "Books"
            case .recents: "Desk"
            case .inbox: "Inbox"
            case .search: "Search"
            }
        }

        var systemImage: String {
            switch self {
            case .library: "books.vertical.fill"
            case .books: "book.fill"
            case .recents: "square.on.square"
            case .inbox: "tray.fill"
            case .search: "magnifyingglass"
            }
        }

        var key: KeyEquivalent {
            switch self {
            case .library: "1"
            case .recents: "2"
            case .books: "3"
            case .inbox: "4"
            case .search: "5"
            }
        }
    }
}
