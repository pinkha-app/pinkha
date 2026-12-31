import SwiftUI
import UIKit
import PinkhaCore

/// What a leaf's bar holds while it gathers into the lock, while it is
/// gathered, and while it comes back (#690).
///
/// Left to the system, the glass swells as it travels, the lock with it (18 %,
/// measured), the title flies across the page, and coming back is one lock
/// fading into another. Here one lock goes one way and the other, at one size,
/// and all the rest fades where it stands.
struct GatheringControls<Lock: View, Title: View>: View {
    static var height: CGFloat { 44 }
    /// Between the way back and the edge of the page.
    static var edge: CGFloat { 16 }
    /// What the bar's glass leaves on each side of its first and last buttons.
    static var glassMargin: CGFloat { 6 }

    let isGathered: Bool
    let motion: Animation
    /// Where the bar has its buttons, on the screen.
    let places: [BarButton: CGRect]
    let isLocked: Bool
    /// `nil` when there is no title to see off.
    let titlePlace: CGRect?
    @ViewBuilder let lock: Lock
    @ViewBuilder let title: Title

    /// There is a way back.
    @Environment(\.isPresented) private var isPresented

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
                .modifier(BarGlyphs())
                .offset(x: spread.maxX - width - origin.x, y: spread.midY - Self.height / 2 - origin.y)
            Group {
                if isPresented {
                    Image(systemName: "chevron.backward")
                        .modifier(BarGlyphs())
                        .frame(width: Self.height, height: Self.height)
                        .glassEffect(.regular, in: .circle)
                        .offset(x: Self.edge, y: spread.midY - Self.height / 2 - origin.y)
                }
                if let titlePlace {
                    title.position(x: titlePlace.midX - origin.x, y: titlePlace.midY - origin.y)
                }
            }
            .opacity(isClosed ? 0 : 1)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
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

/// Drawn as the bar draws its own, at the reader's text size: at any other, the
/// lock would change size as it goes from one to the other.
private struct BarGlyphs: ViewModifier {
    func body(content: Content) -> some View {
        content
            .font(.body.weight(.medium))
            .imageScale(.large)
            .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
    }
}

/// Keeps the bar out of sight while `GatheringControls` plays in its place: it
/// takes its buttons away and brings them back at its own pace. A mask, not an
/// alpha: UIKit stops counting a bar it cannot see, and the page would jump.
/// Touches go through it to the bar.
struct BarCurtain: UIViewControllerRepresentable {
    let isDrawn: Bool

    func makeUIViewController(context: Context) -> Curtain { Curtain() }

    func updateUIViewController(_ curtain: Curtain, context: Context) { curtain.isDrawn = isDrawn }

    static func dismantleUIViewController(_ curtain: Curtain, coordinator: ()) { curtain.open() }

    final class Curtain: UIViewController {
        /// Kept for the way out, when the leaf may already be detached.
        private weak var bar: UINavigationBar?
        /// Lets nothing through.
        private let mask = CALayer()

        var isDrawn = false {
            didSet {
                guard isDrawn != oldValue else { return }
                if isDrawn { draw() } else { open() }
            }
        }

        override func viewWillDisappear(_ animated: Bool) {
            super.viewWillDisappear(animated)
            open()
        }

        private func draw() {
            bar = navigationController?.navigationBar
            bar?.layer.mask = mask
        }

        func open() {
            if let bar, bar.layer.mask === mask { bar.layer.mask = nil }
        }
    }
}
