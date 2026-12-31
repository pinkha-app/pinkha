import Foundation

/// Tagged union of every navigation destination reachable from the
/// Library tab's `NavigationStack`. Previously the stack only held
/// leaf ids (`[String]`) and shelves were pushed via closure-based
/// `NavigationLink(destination:)` — that mixed pattern caused the
/// "swipe back from a leaf created inside a shelf jumps to the root
/// tab" bug : appending a leaf id to the path while a closure-pushed
/// shelf was on the stack made iOS rebuild the stack to honour the
/// path, dropping the shelf.
///
/// With a single typed path each push is symmetric : append `.shelf(id)`
/// to drill into a shelf, append `.leaf(id)` to open an editor.
/// Swipe-back / programmatic pop just truncates the array — no surprise
/// jumps. Both cases are `Hashable` so `NavigationLink(value:)` accepts
/// them.
public enum LibraryRoute: Hashable, Codable {
    case leaf(String)
    case shelf(String)
    /// Only beside the list, on the iPad and the Mac. A book pushed by a
    /// destination of its own took the place of the wide column's stack, and
    /// no leaf opened after it (#677). In a single stack it is still pushed so.
    case book(String)
}

extension [LibraryRoute] {
    /// The same page is never stacked on itself: a double tap on a row pushes
    /// it twice, and the way back then seems to do nothing the first time.
    var withoutRepeats: [LibraryRoute] {
        reduce(into: []) { path, route in
            if path.last != route { path.append(route) }
        }
    }
}
