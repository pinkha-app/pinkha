import SwiftUI
import UIKit

/// Keeps a leaf's text dissolving at the top of the screen at all times.
///
/// The system draws the scroll edge effect under what stands over the list,
/// and shrinks it when that leaves: scrolling down retracts the navigation
/// bar, and the blur went with it and came back on scrolling up. This stands
/// where the open bar stands and never leaves.
///
/// Measured on iOS 27.3: the effect is 156 pt tall under the open bar and 102
/// once it has retracted; with this, 156 at all times. It takes a container of
/// the bar's own frame **and** glass in it, at an alpha above 0.01: a label,
/// an image or a button leaves the text under the bar sharp.
///
/// It only shapes the effect: no inset and no safe area changes, so it cannot
/// feed the loop described in `LeafNavBarMinimizationModifier`.
struct SteadyScrollEdges: UIViewRepresentable {
    func makeUIView(context: Context) -> EdgeHolder { EdgeHolder() }
    func updateUIView(_ holder: EdgeHolder, context: Context) { holder.setNeedsLayout() }

    final class EdgeHolder: UIView {
        let band = UIView()
        private let interaction = UIScrollEdgeElementContainerInteraction()

        override init(frame: CGRect) {
            super.init(frame: frame)
            isUserInteractionEnabled = false
            accessibilityElementsHidden = true
            interaction.edge = .top
            band.addInteraction(interaction)
            let unseen = UIVisualEffectView(effect: UIGlassEffect())
            unseen.alpha = 0.011
            unseen.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            unseen.frame = band.bounds
            band.addSubview(unseen)
            addSubview(band)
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
            // A retracted bar keeps its frame.
            if let bar = navigationBar { band.frame = convert(bar.bounds, from: bar) }
            if interaction.scrollView?.window == nil { interaction.scrollView = nearestList }
        }

        private var navigationBar: UINavigationBar? {
            var responder: UIResponder? = self
            while let current = responder {
                if let navigation = (current as? UIViewController)?.navigationController {
                    return navigation.navigationBar
                }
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
