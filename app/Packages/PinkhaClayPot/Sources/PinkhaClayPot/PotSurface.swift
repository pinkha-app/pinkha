#if canImport(UIKit)
import Metal
import QuartzCore
import UIKit
import simd

/// The layer the pot is drawn in. It asks the screen for images only while
/// something moves and someone can see it: a still pot draws nothing, and a
/// hidden one neither.
final class PotSurface: UIView, UIGestureRecognizerDelegate {
    private(set) var motion = PotMotion()
    private(set) var drawnImages = 0

    var isShown = false { didSet { refresh() } }
    /// See `PotStudio.Pose.widestAspect`.
    var widestAspect: Float = 1
    var reducesMotion = false {
        didSet {
            motion.turnsByItself = !reducesMotion
            refresh()
        }
    }

    private var studio: PotStudio?
    private var clock: CADisplayLink?
    private var imagesInFlight = 0
    /// Images still due though nothing moves: after a resize, a new pose…
    private var imagesDue = 0
    private var panAnchor = CGPoint.zero

    private struct Opening {
        /// Nil while the pot waits in the dark.
        var share: Float?
        let whenItBegins: () -> Void
        let whenDarkAgain: () -> Void

        var isOver: Bool { (share ?? 0) >= 1 }
        var light: PotOpening { .at(share ?? 0) }
    }
    /// Kept once over: the pot stays in the dark.
    private var opening: Opening?
    private var isOpening: Bool { opening.map { !$0.isOver } ?? false }
    /// The first images are drawn before every texture is ready.
    private static let imagesInTheDark = 5

    override class var layerClass: AnyClass { CAMetalLayer.self }
    private var metalLayer: CAMetalLayer? { layer as? CAMetalLayer }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isOpaque = false
        backgroundColor = .clear
        if let metalLayer {
            metalLayer.device = MTLCreateSystemDefaultDevice()
            metalLayer.pixelFormat = .bgra8Unorm_srgb
            metalLayer.framebufferOnly = false
            metalLayer.isOpaque = false
        }
        addGestures()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("PotSurface is made in code") }

    func present(_ studio: PotStudio) {
        self.studio = studio
        askForImage()
    }

    /// Keeps the pot in the dark until it can be drawn whole, then lets the
    /// light of `PotOpening` go over it.
    func open(whenItBegins: @escaping () -> Void, whenDarkAgain: @escaping () -> Void) {
        opening = Opening(whenItBegins: whenItBegins, whenDarkAgain: whenDarkAgain)
        askForImage()
    }

    /// Whether the screen is being asked for images right now.
    var isDrawing: Bool { clock != nil }

    // MARK: Images

    override func didMoveToWindow() {
        super.didMoveToWindow()
        refresh()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let scale = window?.screen.scale ?? traitCollection.displayScale
        let size = CGSize(width: (bounds.width * scale).rounded(), height: (bounds.height * scale).rounded())
        guard let metalLayer, metalLayer.drawableSize != size else { return }
        metalLayer.contentsScale = scale
        metalLayer.drawableSize = size
        askForImage()
    }

    private func askForImage() {
        // The layer may refuse the first one while it changes size.
        imagesDue = 2
        refresh()
    }

    private func refresh() {
        let needed = isShown && window != nil && studio != nil && (motion.isMoving || isOpening || imagesDue > 0)
        guard needed != isDrawing else { return }
        if needed {
            let clock = CADisplayLink(target: Tick(self), selector: #selector(Tick.fire))
            clock.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 120, preferred: 60)
            clock.add(to: .main, forMode: .common)
            self.clock = clock
        } else {
            clock?.invalidate()
            clock = nil
        }
    }

    /// A display link holds its target: this one does not hold the view.
    private final class Tick: NSObject {
        private weak var surface: PotSurface?
        init(_ surface: PotSurface) { self.surface = surface }
        @MainActor @objc func fire(_ link: CADisplayLink) {
            guard let surface else { return link.invalidate() }
            surface.advance(by: link.targetTimestamp - link.timestamp)
        }
    }

    private func advance(by seconds: CFTimeInterval) {
        motion.advance(by: Float(min(seconds, 0.1)))
        advanceOpening(by: Float(min(seconds, 0.05)))
        draw()
        refresh()
    }

    private func advanceOpening(by seconds: Float) {
        guard isOpening, let opening else { return }
        guard let share = opening.share else {
            guard drawnImages >= Self.imagesInTheDark else { return }
            self.opening?.share = 0
            return opening.whenItBegins()
        }
        self.opening?.share = min(share + seconds / PotOpening.duration, 1)
        guard !isOpening else { return }
        imagesDue = 2
        opening.whenDarkAgain()
    }

    private func draw() {
        guard let studio, let metalLayer, imagesInFlight < 2,
              metalLayer.drawableSize.width > 1, metalLayer.drawableSize.height > 1,
              let drawable = metalLayer.nextDrawable() else { return }
        let pose = PotStudio.Pose(orientation: motion.orientation, zoom: motion.zoom,
                                  light: opening?.light ?? .fullLight,
                                  aspect: Float(metalLayer.drawableSize.width / metalLayer.drawableSize.height),
                                  widestAspect: widestAspect)
        imagesInFlight += 1
        let finished = DrawableBox(drawable: drawable)
        do {
            try studio.draw(pose, into: drawable.texture) { [weak self] in
                finished.drawable.present()
                Task { @MainActor in self?.imagesInFlight -= 1 }
            }
            drawnImages += 1
            imagesDue = max(imagesDue - 1, 0)
        } catch {
            imagesInFlight -= 1
        }
    }

    /// `CAMetalDrawable` may be presented from any thread but does not say so.
    private struct DrawableBox: @unchecked Sendable {
        let drawable: CAMetalDrawable
    }

    // MARK: Hands

    func move(_ change: (inout PotMotion) -> Void) {
        change(&motion)
        askForImage()
    }

    private func addGestures() {
        let pan = UIPanGestureRecognizer(target: self, action: #selector(panned))
        pan.maximumNumberOfTouches = 1
        let pinch = UIPinchGestureRecognizer(target: self, action: #selector(pinched))
        let wheel = UIPanGestureRecognizer(target: self, action: #selector(scrolled))
        wheel.allowedScrollTypesMask = .all
        wheel.allowedTouchTypes = []
        let doubleTap = UITapGestureRecognizer(target: self, action: #selector(doubleTapped))
        doubleTap.numberOfTapsRequired = 2
        for gesture in [pan, pinch, wheel, doubleTap] {
            gesture.delegate = self
            addGestureRecognizer(gesture)
        }
    }

    /// The belly follows the finger: one belly radius under it is one radian.
    private var radiansPerPoint: CGFloat {
        let half = tan(CGFloat(PotStudio.fieldOfView) / 2 * .pi / 180) * CGFloat(PotStudio.distance)
        let side = min(bounds.width, bounds.height * CGFloat(widestAspect))
        let radius = max(side, 1) / 2 / half * CGFloat(motion.zoom)
        return 1 / radius
    }

    @objc private func panned(_ gesture: UIPanGestureRecognizer) {
        let scale = radiansPerPoint
        switch gesture.state {
        case .began:
            panAnchor = .zero
            move { $0.hold() }
        case .changed:
            let now = gesture.translation(in: self)
            let step = SIMD2(Float((now.x - panAnchor.x) * scale), Float((now.y - panAnchor.y) * scale))
            panAnchor = now
            move { $0.drag(by: step) }
        case .ended:
            let speed = gesture.velocity(in: self)
            move { $0.release(speed: SIMD2(Float(speed.x * scale), Float(speed.y * scale))) }
        case .cancelled, .failed:
            move { $0.release(speed: .zero) }
        default:
            break
        }
    }

    @objc private func pinched(_ gesture: UIPinchGestureRecognizer) {
        guard gesture.state == .changed else { return }
        let factor = Float(gesture.scale)
        gesture.scale = 1
        move { $0.scale(by: factor) }
    }

    @objc private func scrolled(_ gesture: UIPanGestureRecognizer) {
        guard gesture.state == .changed else { return }
        let factor = exp(Float(gesture.translation(in: self).y) * 0.004)
        gesture.setTranslation(.zero, in: self)
        move { $0.scale(by: factor) }
    }

    @objc private func doubleTapped() { move { $0.goHome() } }

    func gestureRecognizer(_ gesture: UIGestureRecognizer,
                           shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
        gesture.view === other.view
    }

    /// Turning the pot downwards must not close the sheet it is in, nor
    /// turning it rightwards go back. The edge of the screen still goes back.
    func gestureRecognizer(_ gesture: UIGestureRecognizer,
                           shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
        other.view !== self && other is UIPanGestureRecognizer
            && !(other is UIScreenEdgePanGestureRecognizer)
    }
}
#endif
