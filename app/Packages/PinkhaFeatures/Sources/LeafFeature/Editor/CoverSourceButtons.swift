import SwiftUI

/// Where a cover picture comes from, in every "Add cover" menu: the leaf's,
/// the book's, and the sheet that creates a leaf.
///
/// The icons are neutral: a menu tints its icons with the leaf's accent
/// otherwise. The Files one was `shelf`, a name SF Symbols does not have —
/// left by the renaming of "folder" across the code — and showed nothing.
public struct CoverSourceButtons: View {
    private let onPhotos: () -> Void
    private let onFiles: () -> Void

    public init(onPhotos: @escaping () -> Void, onFiles: @escaping () -> Void) {
        self.onPhotos = onPhotos
        self.onFiles = onFiles
    }

    static let photosIcon = "photo.on.rectangle"
    static let filesIcon = "folder"

    public var body: some View {
        Button(action: onPhotos) {
            Label {
                Text("Choose from Photos")
            } icon: {
                Image(uiImage: BlockRowView.neutralIcon(Self.photosIcon))
            }
        }
        Button(action: onFiles) {
            Label {
                Text("Choose from Files")
            } icon: {
                Image(uiImage: BlockRowView.neutralIcon(Self.filesIcon))
            }
        }
    }
}
