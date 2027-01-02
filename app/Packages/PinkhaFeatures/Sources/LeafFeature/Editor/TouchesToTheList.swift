import SwiftUI
import UIKit

/// Hands the touches it gets to the list under it.
///
/// SwiftUI keeps the touches that fall in the room a `safeAreaPadding` adds,
/// whether or not anything is drawn there: a button of the list seen in that
/// room did nothing but close the keyboard. Neither `allowsHitTesting(false)`
/// on an inset nor a larger `contentShape` gives them back.
struct TouchesToTheList: UIViewRepresentable {
    func makeUIView(context: Context) -> Relay { Relay() }
    func updateUIView(_ relay: Relay, context: Context) {}

    final class Relay: UIView {
        override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
            guard bounds.contains(point), let list = nearestList else { return nil }
            return list.hitTest(convert(point, to: list), with: event)
        }

        /// The pages beside this one have lists too: the nearest is ours.
        private var nearestList: UICollectionView? {
            var ancestor = superview
            while let current = ancestor {
                if let list = Self.list(in: current) { return list }
                ancestor = current.superview
            }
            return nil
        }

        private static func list(in view: UIView) -> UICollectionView? {
            if let list = view as? UICollectionView { return list }
            for child in view.subviews {
                if let list = list(in: child) { return list }
            }
            return nil
        }
    }
}
