import SwiftUI
import UIKit

/// Shapes the blur in which a leaf's text dissolves, at both ends of the
/// screen.
///
/// The system draws the scroll edge effect under what stands over the list,
/// as tall as what stands there. Two cases where that is not wanted:
/// - **the top**: scrolling down retracts the navigation bar, and the blur
///   went with it and came back on scrolling up. A band stands where the open
///   bar stands and never leaves;
/// - **the bottom, in full text**: the tab bar and the create bubble are gone,
///   and a blur of their height covers text for nothing. A band takes over at
///   their height and eases down to a short dissolve.
///
/// Measured on iOS 27.3: the effect reaches 40 pt past the band. It takes a
/// container **and** glass in it, at an alpha above 0.01: a label, an image or
/// a button leaves the text sharp.
///
/// It only shapes the effect: no inset and no safe area changes, so it cannot
/// feed the loop described in `LeafNavBarMinimizationModifier`.
struct SteadyScrollEdges: View, @MainActor Animatable {
    /// 0 in full text, 1 with the controls. Animatable because the system redraws the effect in one step,
    /// whatever animation the band's frame is in: the band itself has to move
    /// a little at every frame.
    var controlsShare: CGFloat
    /// 0 once the top bar has gathered into its lock, 1 when it is spread.
    var topBarShare: CGFloat

    var animatableData: AnimatablePair<CGFloat, CGFloat> {
        get { AnimatablePair(controlsShare, topBarShare) }
        set { (controlsShare, topBarShare) = (newValue.first, newValue.second) }
    }

    var body: some View {
        EdgeBands(bottomBarsShare: ReaderChromeMotion.blurShare(at: controlsShare), topBarShare: topBarShare)
    }

    /// Where the band at the top stands: over the spread bar, or as far up as
    /// the status bar once the bar is gathered. It slides rather than shrinks:
    /// the system wants some glass in it.
    static func topBand(over bar: CGRect, share: CGFloat) -> CGRect {
        bar.offsetBy(dx: 0, dy: -bar.height * (1 - min(max(share, 0), 1)))
    }
}

private struct EdgeBands: UIViewRepresentable {
    let bottomBarsShare: CGFloat
    let topBarShare: CGFloat

    func makeUIView(context: Context) -> EdgeHolder { EdgeHolder() }

    func updateUIView(_ holder: EdgeHolder, context: Context) {
        holder.bottomBarsShare = bottomBarsShare
        holder.topBarShare = topBarShare
        holder.setNeedsLayout()
    }

    final class EdgeHolder: UIView {
        /// Of the band: the blur is 40 pt taller, 60 pt from the screen edge.
        private static let shortBottom: CGFloat = 20
        /// The system starts the bars' blur this far above their glass, on
        /// top of the 40 pt it adds to any band.
        private static let barsMargin: CGFloat = 10
        /// How long the band stays once the bars are back, so that the blur
        /// is never without either of them.
        private static let handover: Duration = .milliseconds(150)

        var bottomBarsShare: CGFloat = 1 {
            didSet { if bottomBarsShare != oldValue { settleBottom() } }
        }
        var topBarShare: CGFloat = 1 {
            didSet { if topBarShare != oldValue { settleTop() } }
        }
        private let top = EdgeBand(edge: .top)
        private let bottom = EdgeBand(edge: .bottom)

        override init(frame: CGRect) {
            super.init(frame: frame)
            isUserInteractionEnabled = false
            accessibilityElementsHidden = true
            addSubview(top)
            addSubview(bottom)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { nil }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            setNeedsLayout()
        }

        override func safeAreaInsetsDidChange() {
            super.safeAreaInsetsDidChange()
            setNeedsLayout()
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            guard window != nil else { return }
            settleTop()
            settleBottom()
        }

        private func settleTop() {
            guard window != nil else { return }
            if let bar = navigationController?.navigationBar {
                UIView.performWithoutAnimation {
                    top.frame = SteadyScrollEdges.topBand(over: convert(bar.bounds, from: bar), share: topBarShare)
                    top.layoutIfNeeded()
                }
            }
            top.stand(over: nearestList)
        }

        private func settleBottom() {
            guard window != nil else { return }
            guard bottomBarsShare < 1 || bottom.isStanding else { return }
            let height = Self.shortBottom + (bottomBarsHeight - Self.shortBottom) * bottomBarsShare
            UIView.performWithoutAnimation {
                bottom.frame = CGRect(x: 0, y: bounds.height - height, width: bounds.width, height: height)
                bottom.layoutIfNeeded()
            }
            bottom.stand(over: nearestList)
            guard bottomBarsShare == 1 else { return }
            Task { @MainActor in
                try? await Task.sleep(for: Self.handover)
                if self.bottomBarsShare == 1 { self.bottom.leave() }
            }
        }

        /// From the screen edge to the top of the bars' own blur. Read each
        /// time: the bars can minimise or open while they are hidden.
        private var bottomBarsHeight: CGFloat {
            guard let tabs = navigationController?.tabBarController else { return Self.shortBottom }
            let glass = tabs.bottomAccessory?.contentView.window != nil
                ? tabs.bottomAccessory?.contentView
                : tabs.tabBar
            guard let glass else { return Self.shortBottom }
            let top = Self.restingTop(of: glass)
            // iPad has its tab bar at the top.
            guard top > bounds.midY else { return Self.shortBottom }
            return max(Self.shortBottom, bounds.height - top + Self.barsMargin)
        }

        /// Where a view stands in its window, without the drift that
        /// `ReaderChromeFade` gives to hidden bars.
        private static func restingTop(of view: UIView) -> CGFloat {
            var top: CGFloat = 0
            var current: UIView? = view
            while let view = current {
                top += view.frame.minY - (view.superview?.bounds.minY ?? 0)
                current = view.superview
            }
            return top
        }

        private var navigationController: UINavigationController? {
            var responder: UIResponder? = self
            while let current = responder {
                if let navigation = (current as? UIViewController)?.navigationController { return navigation }
                responder = current.next
            }
            return nil
        }

        private var nearestList: UICollectionView? {
            var ancestor = superview
            while let view = ancestor {
                if let list = Self.firstList(in: view) { return list }
                ancestor = view.superview
            }
            return nil
        }

        private static func firstList(in view: UIView) -> UICollectionView? {
            if let list = view as? UICollectionView { return list }
            return view.subviews.lazy.compactMap(firstList).first
        }
    }
}

/// What the system takes for a bar at one edge of a list.
private final class EdgeBand: UIView {
    /// The glass draws a line around itself, one grey level away from the
    /// page. It is cut off; the glass keeps the band's frame, which is what
    /// the system measures.
    private static let rim: CGFloat = 4
    private let interaction = UIScrollEdgeElementContainerInteraction()

    init(edge: UIRectEdge) {
        super.init(frame: CGRect(x: 0, y: 0, width: 100, height: 100))
        interaction.edge = edge
        let clip = UIView()
        let unseen = UIVisualEffectView(effect: UIGlassEffect())
        unseen.alpha = 0.011
        unseen.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        unseen.frame = clip.bounds.insetBy(dx: -Self.rim, dy: -Self.rim)
        clip.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        clip.frame = bounds.insetBy(dx: Self.rim, dy: Self.rim)
        clip.clipsToBounds = true
        clip.addSubview(unseen)
        addSubview(clip)
        addInteraction(interaction)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    var isStanding: Bool { interaction.scrollView != nil }

    /// The list can be replaced under the leaf; asked again for the one it
    /// already has, this does nothing.
    func stand(over list: UIScrollView?) {
        guard interaction.scrollView !== list else { return }
        interaction.scrollView = list
    }

    func leave() { interaction.scrollView = nil }
}
