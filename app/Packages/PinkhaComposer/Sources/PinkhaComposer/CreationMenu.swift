import SwiftUI
import UIKit
import PinkhaCore

/// The `+` of a screen that holds leaves: a new leaf, book or shelf, where
/// the reader is (`Composer.currentContext`). The Mac has the same three as
/// words in its toolbar (`macCreationToolbar`).
public struct CreationMenu: View {
    @Environment(Composer.self) private var composer

    public init() {}

    public var body: some View {
        if UIDevice.current.userInterfaceIdiom != .mac {
            Menu {
                CreationChoices(composer: composer)
            } label: {
                Label("Create", systemImage: "plus")
            }
            .tint(.primary)
            .accessibilityIdentifier("create-menu")
        }
    }
}

/// The choices of the « + » menu, on the iPhone, the iPad and the Mac.
struct CreationChoices: View {
    let composer: Composer

    var body: some View {
        let context = composer.currentContext
        Button("New Leaf", systemImage: "doc.badge.plus", action: composer.openNewLeaf)
            .accessibilityIdentifier("create-leaf")
        Button("New Book", systemImage: "book.badge.plus", action: composer.openNewBook)
            .disabled(!context.acceptsNewBook)
        Button("New Shelf", systemImage: "books.vertical", action: composer.openNewShelf)
            .disabled(!context.acceptsNewShelf)
    }
}
