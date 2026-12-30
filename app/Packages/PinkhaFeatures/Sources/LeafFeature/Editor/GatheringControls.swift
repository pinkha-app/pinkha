import SwiftUI
import UIKit
import PinkhaCore

/// The controls at the right of a leaf's bar while they gather into the lock,
/// while they are gathered, and while they come back (#690).
///
/// Left to the system, the glass swells as it travels, the lock with it (18 %,
/// measured), and coming back is one lock fading into another. Here one lock
/// goes one way and the other, at one size, over what the bar shows at rest.
struct GatheringControls<Lock: View>: View {
    static var height: CGFloat { 44 }
    /// What the bar's glass leaves on each side of its first and last buttons.
    static var glassMargin: CGFloat { 6 }

    let isGathered: Bool
    let motion: Animation
    /// Where the bar has its buttons, on the screen.
    let places: [BarButton: CGRect]
    let isLocked: Bool
    @ViewBuilder let lock: Lock

    /// Starts spread: it takes over from the bar as the bar stands.
    @State private var isClosed = false

    var body: some View {
        GeometryReader { page in
            let origin = page.frame(in: .global).origin
            let spread = Self.glass(around: places)
            let width = isClosed ? Self.height : spread.width
            lock
                .frame(width: Self.height, height: Self.height)
                .contentShape(Circle())
                .offset(x: isClosed ? 0 : (places[.lock]?.midX ?? 0) - spread.minX - Self.height / 2)
                .frame(width: width, height: Self.height, alignment: .leading)
                .glassEffect(.regular.interactive(), in: .capsule)
                // Over the glass, not in it: glass shows what it holds or does
                // not, and nothing in between.
                .overlay(alignment: .trailing) { others(in: spread) }
                .font(.system(size: 17, weight: .medium))
                .imageScale(.large)
                .offset(x: spread.maxX - width - origin.x, y: spread.midY - Self.height / 2 - origin.y)
        }
        .onChange(of: isGathered, initial: true) {
            withAnimation(motion) { isClosed = isGathered }
        }
    }

    /// They stay where they are while the lock passes over them: gone before
    /// it comes, back once it has left.
    private func others(in spread: CGRect) -> some View {
        ZStack(alignment: .trailing) {
            ForEach(BarButton.besideLock.filter { places[$0] != nil }, id: \.self) { button in
                glyph(of: button)
                    .frame(width: Self.height, height: Self.height)
                    .offset(x: (places[button]?.midX ?? 0) + Self.height / 2 - spread.maxX)
            }
        }
        .opacity(isClosed ? 0 : 1)
        .animation(isClosed ? .easeOut(duration: 0.12) : .easeIn(duration: 0.2).delay(0.14), value: isClosed)
        .accessibilityHidden(true)
        .allowsHitTesting(false)
    }

    static func glass(around places: [BarButton: CGRect]) -> CGRect {
        places.values.reduce(CGRect.null) { $0.union($1) }.insetBy(dx: -glassMargin, dy: 0)
    }

    @ViewBuilder
    private func glyph(of button: BarButton) -> some View {
        switch button {
        case .lock: EmptyView()
        case .select: Image(systemName: "arrow.up.arrow.down").opacity(isLocked ? 0.3 : 1)
        case .published: Image(systemName: "globe").foregroundStyle(.secondary)
        case .options: Image(systemName: "ellipsis")
        }
    }
}

/// Keeps what the bar does at its right out of sight while `GatheringControls`
/// plays over it: the bar takes its buttons away and brings them back at its
/// own pace. A mask, not an alpha: UIKit stops counting a bar it cannot see,
/// and the page would jump. Touches go through it to the bar.
struct BarCurtain: UIViewControllerRepresentable {
    /// On the screen; nothing is hidden when it is nil.
    let hidden: CGRect?

    func makeUIViewController(context: Context) -> Curtain { Curtain() }

    func updateUIViewController(_ curtain: Curtain, context: Context) { curtain.hidden = hidden }

    static func dismantleUIViewController(_ curtain: Curtain, coordinator: ()) { curtain.hidden = nil }

    final class Curtain: UIViewController {
        /// Kept for the way out, when the leaf may already be detached.
        private weak var bar: UINavigationBar?
        private let mask = CAShapeLayer()

        var hidden: CGRect? { didSet { if hidden != oldValue { draw() } } }

        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            draw()
        }

        override func viewWillDisappear(_ animated: Bool) {
            super.viewWillDisappear(animated)
            open()
        }

        private func draw() {
            guard let hidden, let bar = navigationController?.navigationBar else { return open() }
            self.bar = bar
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            let far: CGFloat = 400
            // The rim of the glass included.
            let left = bar.convert(hidden, from: nil).minX - 6
            mask.path = CGPath(
                rect: CGRect(x: -far, y: -far, width: left + far, height: bar.bounds.height + 2 * far), transform: nil)
            bar.layer.mask = mask
            CATransaction.commit()
        }

        private func open() {
            if let bar, bar.layer.mask === mask { bar.layer.mask = nil }
        }
    }
}
