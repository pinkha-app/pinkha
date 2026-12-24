import Testing
import UIKit
import PinkhaFFI
import PinkhaCore
@testable import PinkhaRichText
@testable import LeafFeature

/// An empty callout is one line tall, like a callout holding one word. On the
/// author's iPhone (2026-12-23) a locked one stood more than twice as tall and
/// covered the bottom of the title.
@MainActor
@Suite("Empty callout — as tall as a one-line callout", .serialized)
struct EmptyCalloutTests {

    /// Room between the paragraph above and the paragraph below.
    private func room(_ surface: RenderSurface, callout: String, spacing: Double,
                      editable: Bool, fontScale: Double = 1) async throws -> CGFloat {
        let rendered = await RenderedBlocks(
            surface,
            blocks: [textBlock("Before."), calloutBlock(callout), textBlock("After.")],
            settings: customSettings { $0.paragraphSpacing = spacing; $0.fontScale = fontScale },
            editable: editable)
        defer { rendered.close() }
        return try rendered.text(containing: "After").frame.minY
            - rendered.text(containing: "Before").frame.maxY
    }

    @Test(arguments: RenderSurface.allCases, [true, false])
    func anEmptyCalloutIsAsTallAsAOneLineOne(surface: RenderSurface, editable: Bool) async throws {
        for spacing in [0.0, 0.6, 1.5, 3.0] {
            let written = try await room(surface, callout: "Word", spacing: spacing, editable: editable)
            let empty = try await room(surface, callout: "", spacing: spacing, editable: editable)
            #expect(abs(empty - written) <= 1, "empty \(empty), written \(written) at \(spacing)")
        }
    }

    @Test(arguments: [1.0, 1.4, 2.0])
    func itHoldsAtEveryTextSize(fontScale: Double) async throws {
        let empty = try await room(.leaf, callout: "", spacing: 0.6, editable: false, fontScale: fontScale)
        let written = try await room(.leaf, callout: "Word", spacing: 0.6, editable: false, fontScale: fontScale)
        #expect(abs(empty - written) <= 1, "empty \(empty), written \(written)")
    }

    /// A locked page's icon keeps its colours: what is drawn is the same
    /// picture, locked or not.
    @Test func lockingDoesNotDimTheIcon() async throws {
        func picture(editable: Bool) async throws -> Data {
            let rendered = await RenderedBlocks(.leaf, blocks: [calloutBlock("Word", icon: "🟥")],
                                          settings: customSettings(), height: 200, editable: editable)
            defer { rendered.close() }
            let view = try #require(rendered.host.view)
            return UIGraphicsImageRenderer(bounds: view.bounds).pngData { _ in
                view.drawHierarchy(in: view.bounds, afterScreenUpdates: true)
            }
        }
        #expect(try await picture(editable: true) == picture(editable: false))
    }
}
