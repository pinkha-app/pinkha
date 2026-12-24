import SwiftUI
import UIKit
import PinkhaFFI

/// The diagrams of a published page, as pictures: a page runs no script.
/// Called by Rust while it renders the page, off the main thread.
public final class PageDiagrams: DiagramDrawer {
    public init() {}

    public func draw(source: String, paper: String, ink: String) -> DiagramPictureFfi? {
        guard !Thread.isMainThread else { return nil }
        let done = DispatchSemaphore(value: 0)
        let answer = Answer()
        Task { @MainActor in
            defer { done.signal() }
            let style = DiagramRenderer.Style(paper: paper, ink: ink, fontSize: 17)
            guard let drawing = try? await DiagramRenderer.shared.drawing(of: source, style: style),
                  let data = drawing.image(scale: 2).pngData() else { return }
            answer.picture = DiagramPictureFfi(
                data: data, width: UInt32(drawing.size.width), height: UInt32(drawing.size.height), words: drawing.words)
        }
        done.wait()
        return answer.picture
    }

    /// Written before the signal, read after the wait.
    private final class Answer: @unchecked Sendable {
        var picture: DiagramPictureFfi?
    }
}
