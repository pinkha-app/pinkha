import SwiftUI
import UIKit

/// A view that fills the space, pinch- and double-tap-zoomable. UIScrollView
/// does the zoom: SwiftUI's MagnifyGesture has no bounded, bouncing zoom of
/// its own.
struct Zoomable: UIViewRepresentable {
    let maximumZoom: CGFloat
    let makeContent: () -> UIView

    func makeUIView(context: Context) -> UIScrollView {
        let scroll = FillingScrollView()
        scroll.backgroundColor = .clear
        scroll.minimumZoomScale = 1
        scroll.maximumZoomScale = maximumZoom
        scroll.showsHorizontalScrollIndicator = false
        scroll.showsVerticalScrollIndicator = false
        scroll.delegate = context.coordinator
        let content = makeContent()
        content.isUserInteractionEnabled = true
        scroll.content = content
        scroll.addSubview(content)
        context.coordinator.content = content
        let doubleTap = UITapGestureRecognizer(target: context.coordinator,
                                               action: #selector(Coordinator.doubleTapped(_:)))
        doubleTap.numberOfTapsRequired = 2
        scroll.addGestureRecognizer(doubleTap)
        return scroll
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UIScrollView, context: Context) -> CGSize? {
        proposal.replacingUnspecifiedDimensions()
    }

    func updateUIView(_ scroll: UIScrollView, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator() }

    /// Its content is the size of the screen, until it is zoomed.
    private final class FillingScrollView: UIScrollView {
        weak var content: UIView?
        private var filled = CGSize.zero

        override func layoutSubviews() {
            super.layoutSubviews()
            guard bounds.size != filled, let content else { return }
            filled = bounds.size
            zoomScale = 1
            content.frame = CGRect(origin: .zero, size: bounds.size)
            contentSize = bounds.size
        }
    }

    final class Coordinator: NSObject, UIScrollViewDelegate {
        weak var content: UIView?

        func viewForZooming(in scrollView: UIScrollView) -> UIView? { content }

        @objc func doubleTapped(_ recognizer: UITapGestureRecognizer) {
            guard let scroll = recognizer.view as? UIScrollView else { return }
            if scroll.zoomScale > 1 {
                scroll.setZoomScale(1, animated: true)
            } else {
                let point = recognizer.location(in: content)
                let size = CGSize(width: scroll.bounds.width / 2.5, height: scroll.bounds.height / 2.5)
                scroll.zoom(to: CGRect(origin: CGPoint(x: point.x - size.width / 2,
                                                       y: point.y - size.height / 2),
                                       size: size), animated: true)
            }
        }
    }
}
