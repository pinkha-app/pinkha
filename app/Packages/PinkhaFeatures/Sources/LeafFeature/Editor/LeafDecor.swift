import SwiftUI
import PhotosUI
import UniformTypeIdentifiers
import PinkhaCore
import PinkhaDesignSystem

/// Displays the leaf cover and emoji icon, with associated action menus.
public struct LeafDecorView: View {
    let cover: String?
    let icone: String?
    let recentEmojis: [String]
    let verrouille: Bool
    let onCouverture: (String?) -> Void
    let onImageData: (Data) -> Void
    let onImageFichier: (URL) -> Void
    let onIcone: (String?) -> Void
    @State private var photoSelection: PhotosPickerItem?
    @State private var photosPickerOuvert = false
    @State private var fichierOuvert = false
    @State private var emojiPickerOuvert = false
    @State private var coverPickerOpen = false
    /// Decoded UIImage for the local cover file, cached so the body
    /// stops re-reading it from disk on every re-eval. SwiftUI
    /// re-evaluates the body whenever an ancestor publishes (which
    /// happens many times during a scroll session), and
    /// `UIImage(contentsOfFile:)` decoded the JPEG every time —
    /// killing the scroll frame rate on docs with a cover.
    /// Re-loaded only when `cover` changes (`.task(id: cover)`).
    @State private var coverCache: UIImage?

    @Environment(\.readableColumnMargin) private var columnMargin

    /// How far the icon goes down under the cover.
    private static let iconOverhang: CGFloat = 42

    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let coverId = cover {
                coverView(coverId)
                    // Past the readable column, to the panel's edges.
                    .containerRelativeFrame(.horizontal) { width, _ in width + 2 * columnMargin }
                    .frame(height: 220)
                    .clipped()
                    .offset(x: -columnMargin)
                    .overlay(alignment: .bottomLeading) {
                        iconeBouton
                            .padding(.leading, 24)
                            .offset(y: Self.iconOverhang)
                    }
            } else if icone != nil {
                iconeBouton
                    .padding(.horizontal, 20)
                    .padding(.top, 14)
            }

            // A locked leaf gives the room of these buttons back to its text.
            // Whoever locks it does so in `ReaderMode.motion`: the row closes
            // in the animation of the change.
            if verrouille {
                Color.clear.frame(height: cover == nil ? 0 : Self.iconOverhang)
            } else {
                HStack(spacing: 22) {
                    coverButton
                    iconButton
                }
                .buttonStyle(.headerAction)
                .foregroundStyle(.secondary)
                .padding(.horizontal, 20)
                .padding(.top, cover == nil && icone == nil ? 12 : 50)
                .transition(.opacity)
            }
        }
        .containerRelativeFrame(.horizontal, alignment: .leading)
        .photosPicker(isPresented: $photosPickerOuvert, selection: $photoSelection, matching: .images)
        .fileImporter(isPresented: $fichierOuvert, allowedContentTypes: [.image]) { result in
            if case .success(let url) = result {
                onImageFichier(url)
            }
        }
        .onChange(of: photoSelection) { _, item in
            guard let item else { return }
            Task {
                if let data = try? await item.loadTransferable(type: Data.self) {
                    await MainActor.run {
                        onImageData(data)
                        photoSelection = nil
                    }
                }
            }
        }
        .sheet(isPresented: $coverPickerOpen) {
            CoverPickerSheet(cover: cover, onPhotos: { photosPickerOuvert = true },
                             onFiles: { fichierOuvert = true }, onPick: onCouverture)
        }
        .sheet(isPresented: $emojiPickerOuvert) {
            EmojiPickerSheet(selection: icone, recents: recentEmojis,
                             onRemove: icone == nil ? nil : { onIcone(nil) }, onSelect: { onIcone($0) })
        }
    }

    private var iconeBouton: some View {
        Button { emojiPickerOuvert = true } label: {
            IconView(icon: icone ?? "📝", size: 58, platesSymbol: cover != nil)
                .frame(width: 76, height: 76)
                .contentShape(Rectangle())
        }
        .buttonStyle(.icon)
        .disabled(verrouille)
        .accessibilityIdentifier("leaf-icon")
        .accessibilityValue(icone ?? "")
    }

    private var coverButton: some View {
        Button { coverPickerOpen = true } label: {
            Label(cover == nil ? "Add cover" : "Change cover", systemImage: "photo")
        }
    }

    private var iconButton: some View {
        Button { emojiPickerOuvert = true } label: {
            Label(icone == nil ? "Add icon" : "Change icon", systemImage: "face.smiling")
        }
    }

    @ViewBuilder
    private func coverView(_ id: String) -> some View {
        if id.hasPrefix("http://") || id.hasPrefix("https://"),
           let url = URL(string: id) {
            // Remote cover (typical case: Notion imports preserve the original
            // cover URL — Notion-hosted URLs expire after ~1h so a future
            // PR should download them locally at import time; for now we
            // resolve them on display).
            WebPicture(address: url) { phase in
                switch phase {
                case .waiting, .withheld:
                    Color.secondary.opacity(0.1)
                case .shown(let image):
                    image
                        .resizable()
                        .scaledToFill()
                        .clipped()
                case .failed:
                    // URL is dead (expired Notion-hosted file, network
                    // error, etc.) — show the same default gradient as
                    // when no cover is set, so the doc stays usable.
                    Color.secondary.opacity(0.15)
                }
            }
        } else if isLocalCoverId(id) {
            // Local cover : show the cached UIImage if we have one,
            // a soft placeholder otherwise. The cache is populated by
            // `.task(id:)` so the JPEG is decoded ONCE per identifier
            // change, off the main thread.
            Group {
                if let image = coverCache {
                    Image(uiImage: image)
                        .resizable()
                        .scaledToFill()
                        .clipped()
                        // Never spoken; lets a UI test see which file is shown.
                        .accessibilityIdentifier("leaf-cover-\(id)")
                } else {
                    Color.secondary.opacity(0.1)
                }
            }
            .task(id: id) { await loadCoverCache(id: id) }
        } else if let preset = CoverPreset.named(id) {
            CoverGradient(preset)
        } else {
            Color.secondary.opacity(0.1)
        }
    }

    /// Loads a cover from the covers directory (file name) or from a file URL.
    private func coverImage(_ id: String) -> UIImage? {
        if !id.hasPrefix("file://") && !id.hasPrefix("cover.") {
            guard let directory = try? LeafViewModel.coversDirectory() else { return nil }
            return UIImage(contentsOfFile: directory.appendingPathComponent(id).path)
        }
        guard let url = URL(string: id), url.isFileURL else { return nil }
        return UIImage(contentsOfFile: url.path)
    }

    /// Whether the cover identifier should be loaded from a local file
    /// (vs. a remote URL or a built-in gradient). Local files are
    /// either bare filenames inside the covers directory, or
    /// `file://` URLs (used by drag-and-drop imports).
    private func isLocalCoverId(_ id: String) -> Bool {
        if id.hasPrefix("file://") { return true }
        if id.hasPrefix("cover.") { return false }
        if id.hasPrefix("http://") || id.hasPrefix("https://") { return false }
        return true
    }

    /// Decodes the local cover image off the main thread and stores
    /// it in `coverCache`. Called once per `id` change via
    /// `.task(id:)`. A second call with the same id is short-circuited
    /// because SwiftUI doesn't restart the task unless the id flips.
    @MainActor
    private func loadCoverCache(id: String) async {
        // Resolve the file path on the main actor (covers directory is
        // main-isolated), then hand the bare path off to a background
        // task for the actual JPEG decode. Keeps the heavy bit off the
        // main thread without breaking actor isolation.
        let path: String?
        if id.hasPrefix("file://") {
            path = URL(string: id).flatMap { $0.isFileURL ? $0.path : nil }
        } else if id.hasPrefix("cover.") {
            path = nil
        } else if let directory = try? LeafViewModel.coversDirectory() {
            path = directory.appendingPathComponent(id).path
        } else {
            path = nil
        }
        guard let path else { coverCache = nil; return }
        let image = await Task.detached(priority: .userInitiated) {
            UIImage(contentsOfFile: path)
        }.value
        if !Task.isCancelled {
            coverCache = image
        }
    }
}
