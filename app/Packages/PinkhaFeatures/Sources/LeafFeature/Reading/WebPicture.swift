import SwiftUI
import UIKit

/// The pictures of the web shown since the app was started, so that a page
/// drawn again does not ask for them again.
@MainActor
public final class WebPictures {
    public static let shared = WebPictures()
    private static let memory = 64 * 1024 * 1024

    private let shown = NSCache<NSURL, UIImage>()
    private let session: URLSession

    init(session: URLSession = .shared) {
        self.session = session
        shown.totalCostLimit = Self.memory
    }

    /// Never asks the web.
    func known(_ address: URL) -> UIImage? { shown.object(forKey: address as NSURL) }

    func keep(_ picture: UIImage, for address: URL) {
        let pixels = picture.size.width * picture.size.height * picture.scale * picture.scale
        shown.setObject(picture, forKey: address as NSURL, cost: Int(pixels * 4))
    }

    /// `nil` when it cannot be read as a picture.
    func load(_ address: URL) async -> UIImage? {
        if let known = known(address) { return known }
        guard let (data, _) = try? await session.data(from: address),
              let picture = await UIImage(data: data)?.byPreparingForDisplay() else { return nil }
        keep(picture, for: address)
        return picture
    }
}

extension EnvironmentValues {
    /// False for a page drawn for its picture (`StillPage`): nobody opened it
    /// at that moment, so no site is told that it was. What was already shown
    /// is shown again; the rest keeps its place.
    @Entry var asksTheWeb = true
    /// True for a page drawn whole, in a PDF (`WholePage`): nothing in it can
    /// be scrolled, and its text is taken from its text views.
    @Entry var drawsWholePage = false
}

enum WebPicturePhase {
    case waiting, shown(Image), failed
    /// Not shown before, and not asked for.
    case withheld
}

/// `AsyncImage`, but for a page that must not ask the web.
struct WebPicture<Content: View>: View {
    let address: URL
    @ViewBuilder let content: (WebPicturePhase) -> Content
    @Environment(\.asksTheWeb) private var asksTheWeb
    @State private var loaded: (address: URL, picture: UIImage?)?

    private var phase: WebPicturePhase {
        if let known = WebPictures.shared.known(address) { return .shown(Image(uiImage: known)) }
        guard asksTheWeb else { return .withheld }
        guard let loaded, loaded.address == address else { return .waiting }
        return loaded.picture.map { .shown(Image(uiImage: $0)) } ?? .failed
    }

    var body: some View {
        content(phase).task(id: address) {
            guard asksTheWeb else { return }
            let picture = await WebPictures.shared.load(address)
            if !Task.isCancelled { loaded = (address, picture) }
        }
    }
}
