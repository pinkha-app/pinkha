import Foundation

/// A library of made-up leaves in a database of its own, opened in place of
/// the reader's from Settings › Super user, until the reader's is chosen again.
public enum InventedLibrary: String, CaseIterable, Sendable {
    case demo, empty

    private static let key = "pinkha.superUser.library"

    /// The one left open, across launches. Developer builds only: a tester's
    /// build installed over one of them finds the choice on the device, and
    /// has no setting to leave it.
    static var chosen: InventedLibrary? {
        get {
            #if DEBUG
            UserDefaults.standard.string(forKey: key).flatMap(InventedLibrary.init)
            #else
            nil
            #endif
        }
        set { UserDefaults.standard.set(newValue?.rawValue, forKey: key) }
    }
}
