import SwiftUI
import UIKit
import PinkhaCore

// ── Cover image view ─────────────────────────────────────────────────────────

/// Renders a leaf cover from the value stored on `Leaf.cover` —
/// local filename in the covers directory, `file://` URL, remote
/// `http(s)://` URL, a built-in preset from `CoverPreset.all`, or a soft
/// default when the value is empty, nil or unknown.
///
/// Shared between the leaf editor's banner and the home view's
/// recent cards so a doc looks the same in both places (Notion-style).
public struct CoverImageView: View {
    public init(cover: String?) { self.cover = cover }
    public let cover: String?

    public var body: some View {
        // Read so the cover is drawn again when files reach the device: one
        // that was missing may be there now (#659).
        let _ = VaultAssets.arrivals.generation
        Group {
            if let id = cover, !id.isEmpty {
                content(for: id)
            } else {
                placeholder
            }
        }
    }

    @ViewBuilder
    private func content(for id: String) -> some View {
        if let image = localImage(id) {
            Image(uiImage: image)
                .resizable()
                .scaledToFill()
        } else if id.hasPrefix("http://") || id.hasPrefix("https://"),
                  let url = URL(string: id) {
            AsyncImage(url: url) { phase in
                switch phase {
                case .empty:
                    Color.pinkhaFillTertiary
                case .success(let image):
                    image.resizable().scaledToFill()
                case .failure:
                    placeholder
                @unknown default:
                    placeholder
                }
            }
        } else if let preset = CoverPreset.named(id) {
            CoverGradient(preset)
        } else {
            placeholder
        }
    }

    private var placeholder: some View {
        LinearGradient(
            colors: [Color.pinkhaFill, Color.pinkhaFillQuaternary],
            startPoint: .topLeading,
            endPoint: .bottomTrailing
        )
    }

    private func localImage(_ id: String) -> UIImage? {
        if !id.hasPrefix("file://") && !id.hasPrefix("cover.") {
            guard let directory = try? CoverImageStorage.directory() else { return nil }
            return UIImage(contentsOfFile: directory.appendingPathComponent(id).path)
        }
        guard let url = URL(string: id), url.isFileURL else { return nil }
        return UIImage(contentsOfFile: url.path)
    }
}
