import PinkhaCore
import SwiftUI

/// The detail column before anything is opened, on iPad and Mac: says what
/// goes there, instead of an empty page that looks broken.
struct LibraryDetailPlaceholder: View {
    var body: some View {
        ContentUnavailableView(
            "No leaf open",
            systemImage: "doc.text",
            description: Text("Choose a leaf, a shelf or a book in the list."))
            .pinkhaPaper()
    }
}
