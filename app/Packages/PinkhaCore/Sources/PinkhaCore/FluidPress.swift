import SwiftUI

/// What is pressed answers like a material: it gives way under the finger,
/// lights up where it is touched, and comes back a little past its size.
///
/// The movement starts at the contact, the light waits to be sure. In a list
/// the system waits a tenth of a second before telling `isPressed`, and tells
/// nothing of a very short touch: one gives way at once, lets go if the
/// finger starts to slide, and lights only what is really pressed.
private struct FluidPress: ViewModifier {
    let isPressed: Bool
    let pressedScale: CGFloat
    /// What the light does not go past. `nil`: it fades out around a glyph.
    let surface: AnyShape?

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.colorScheme) private var colorScheme
    @State private var isSunk = false
    @State private var isLit = false
    @State private var isFingerDown = false
    @State private var pressedAt = Date.distantPast
    @State private var touchPoint: CGPoint?
    @State private var size = CGSize.zero

    private static let shortestPress: TimeInterval = 0.13
    #if canImport(UIKit)
    private static let slop = TouchDown.Observer.slop
    #else
    private static let slop: CGFloat = 10
    #endif

    func body(content: Content) -> some View {
        content
            .overlay {
                // Not before the first touch: a long list is made of these.
                if let touchPoint {
                    TouchGlow(
                        isLit: isLit, radius: min(max(size.width, size.height, 44), 120),
                        intensity: colorScheme == .dark ? 0.5 : 0.35
                    )
                    .position(touchPoint)
                    .clipShape(surface ?? AnyShape(Rectangle().inset(by: -120)))
                    .allowsHitTesting(false)
                }
            }
            .scaleEffect(isSunk && !reduceMotion ? pressedScale : 1)
            .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
            #if canImport(UIKit)
            .gesture(TouchDown(in: .view, yieldsToScrolling: true, fingerMoved))
            #endif
            .onChange(of: isPressed) { _, pressed in
                #if !canImport(UIKit)
                // A pointer clicks at once: the button tells the contact.
                fingerMoved(isDown: pressed, to: CGPoint(x: size.width / 2, y: size.height / 2))
                #endif
                // Without a finger, the system is late: a card dragged away
                // was told « pressed » and never told the end, and stayed sunk.
                if pressed, isFingerDown {
                    sink()
                    isLit = true
                } else if !pressed, !isFingerDown {
                    rise()
                }
            }
    }

    private func fingerMoved(isDown: Bool, to location: CGPoint) {
        isFingerDown = isDown
        guard isEnabled else { return }
        if isDown {
            touchPoint = location
            pressedAt = .now
            sink()
            if reduceMotion { isLit = true }
        } else if let start = touchPoint,
            hypot(location.x - start.x, location.y - start.y) <= Self.slop {
            isLit = true
            rise()
        } else {
            letGo()
        }
    }

    private func sink() {
        guard !isSunk else { return }
        withAnimation(.easeOut(duration: 0.1)) { isSunk = true }
    }

    /// A short touch is seen whole; what it does never waits for this.
    private func rise() {
        guard isSunk || isLit else { return }
        let press = pressedAt
        let remaining = Self.shortestPress - Date.now.timeIntervalSince(press)
        Task { @MainActor in
            if remaining > 0 { try? await Task.sleep(for: .seconds(remaining)) }
            guard press == pressedAt else { return }
            isLit = false
            withAnimation(.spring(duration: 0.4, bounce: 0.5)) { isSunk = false }
        }
    }

    /// The finger wanted to scroll: no bounce.
    private func letGo() {
        isLit = false
        withAnimation(.easeOut(duration: 0.15)) { isSunk = false }
    }
}

public enum PinkhaPress {
    /// A button, a card.
    public static let control: CGFloat = 0.94
    /// A line as wide as its page moves more for the same scale.
    public static let row: CGFloat = 0.97
    /// The light of a row stays in its row.
    public static let rowSurface = AnyShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
}

extension View {
    /// For a button style that draws more than its press.
    public func pinkhaPress(
        _ isPressed: Bool, scale: CGFloat = PinkhaPress.control, in surface: AnyShape? = nil
    ) -> some View {
        modifier(FluidPress(isPressed: isPressed, pressedScale: scale, surface: surface))
    }

    /// The label of a link that a list opens by itself: the list never tells
    /// it is pressed, the contact is all there is.
    public func pinkhaListRowPress() -> some View {
        frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
            .pinkhaPress(false, scale: PinkhaPress.row, in: PinkhaPress.rowSurface)
    }
}

/// The press of everything that is not glass, in place of `.plain`, which
/// answers nothing. Interactive glass answers by itself: leave it `.plain`.
public struct PinkhaPressStyle: ButtonStyle {
    let scale: CGFloat
    var surface: AnyShape?
    @Environment(\.isEnabled) private var isEnabled

    public func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .pinkhaPress(configuration.isPressed, scale: scale, in: surface)
            .opacity(isEnabled ? 1 : 0.5)
    }
}

extension ButtonStyle where Self == PinkhaPressStyle {
    public static var pinkhaPress: PinkhaPressStyle { PinkhaPressStyle(scale: PinkhaPress.control) }
    public static var pinkhaRowPress: PinkhaPressStyle {
        PinkhaPressStyle(scale: PinkhaPress.row, surface: PinkhaPress.rowSurface)
    }

    /// For a card, a cover, a filled button: the light keeps to its shape.
    public static func pinkhaPress(in surface: some Shape) -> PinkhaPressStyle {
        PinkhaPressStyle(scale: PinkhaPress.control, surface: AnyShape(surface))
    }
}
