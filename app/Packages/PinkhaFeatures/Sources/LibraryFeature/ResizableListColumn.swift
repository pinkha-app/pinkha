import PinkhaCore
import SwiftUI

/// The Mac's list column and the edge that widens it, which a split view
/// gave for free before the list left its sidebar.
struct ResizableListColumn<Content: View>: View {
    /// What the column and the page beside it share.
    let sharedWidth: Double
    @ViewBuilder let content: Content

    /// 0 until the edge has been dragged once: the width then follows the
    /// text size.
    @AppStorage("pinkha.mac.listWidth") private var chosenWidth: Double = 0
    @State private var widthAtDragStart: Double?

    /// The page keeps room for its bar: under this, « + Leaf » reads « +… ».
    private var widths: ClosedRange<Double> {
        let narrowest: Double = 300
        let roomLeft = sharedWidth - Double(MacTextSize.metric(360))
        return narrowest...max(narrowest, min(620, roomLeft))
    }

    private var width: Double {
        let preferred = chosenWidth == 0 ? Double(MacTextSize.metric(360)) : chosenWidth
        return clamped(preferred)
    }

    private func clamped(_ proposed: Double) -> Double {
        min(max(proposed, widths.lowerBound), widths.upperBound)
    }

    var body: some View {
        HStack(spacing: 0) {
            content.frame(width: width)
            Divider()
                .ignoresSafeArea()
                .overlay { handle }
                // Above the page, or half of the grab area would be under it.
                .zIndex(1)
        }
    }

    private var handle: some View {
        Color.clear
            .frame(width: 10)
            .contentShape(Rectangle())
            .ignoresSafeArea()
            .onHover { ResizeCursor.show($0) }
            .gesture(
                // Global: the handle moves with the width it is changing.
                DragGesture(minimumDistance: 1, coordinateSpace: .global)
                    .onChanged { drag in
                        let start = widthAtDragStart ?? width
                        widthAtDragStart = start
                        chosenWidth = clamped(start + drag.translation.width)
                    }
                    .onEnded { _ in widthAtDragStart = nil }
            )
            .accessibilityElement()
            .accessibilityLabel(Text("List width"))
            .accessibilityValue(Text(verbatim: "\(Int(width))"))
            .accessibilityAdjustableAction { direction in
                let step: Double = direction == .increment ? 40 : -40
                chosenWidth = clamped(width + step)
            }
    }
}

/// Catalyst has no pointer style for a column edge: AppKit's cursor is
/// reached by name.
@MainActor
private enum ResizeCursor {
    static func show(_ resizing: Bool) {
        let name = resizing ? "resizeLeftRightCursor" : "arrowCursor"
        let cursors = NSClassFromString("NSCursor") as AnyObject
        let cursor = cursors.value(forKey: name) as AnyObject
        _ = cursor.perform(NSSelectorFromString("set"))
    }
}
