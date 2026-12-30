import LeafFeature
import PinkhaDesignSystem
import SwiftUI
import UIKit

/// A card becoming the leaf: its page grows to the screen while the grid steps
/// back, then dissolves into the leaf.
///
/// Played in the window, above the tab bar, because the tab changes under it.
/// The render server holds these animations: the leaf is laid out beneath from
/// the start without making them stutter.
@MainActor
final class CardOpeningStage {
    private(set) var isRunning = false

    private static let growth: TimeInterval = 0.46
    private static let dissolve: TimeInterval = 0.2

    /// `land` opens the leaf; it is called once the picture of the grid
    /// covers the screen.
    func open(_ picture: PagePicture?, from face: CGRect, in window: UIWindow, land: @escaping () -> Void) {
        guard !isRunning, let grid = window.snapshotView(afterScreenUpdates: false) else { return land() }
        isRunning = true

        let stage = PageCurtain(frame: window.bounds)
        stage.isUserInteractionEnabled = false
        stage.accessibilityElementsHidden = true
        stage.backgroundColor = UIColor(Color.pinkhaGround)
        let shade = UIView(frame: grid.bounds)
        shade.backgroundColor = .black
        shade.alpha = 0
        grid.addSubview(shade)
        stage.addSubview(grid)
        let page = GrowingPage(picture)
        page.frame = face
        page.layer.cornerRadius = PinkhaRadius.page
        page.layoutIfNeeded()
        stage.addSubview(page)
        window.addSubview(stage)

        UIView.animate(springDuration: Self.growth, bounce: 0) {
            page.isOpen = true
            page.frame = window.bounds
            page.layer.cornerRadius = 0
            page.layoutIfNeeded()
            grid.transform = CGAffineTransform(scaleX: 0.92, y: 0.92)
            shade.alpha = 0.4
        }
        // Counted from the touch: UIKit declares a spring over long after it
        // has stopped moving, and the page would stand still meanwhile.
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.growth) {
            // The grid goes first: the page dissolves into the leaf, not into
            // the grid it left.
            grid.removeFromSuperview()
            stage.backgroundColor = .clear
            UIView.animate(withDuration: Self.dissolve) {
                page.alpha = 0
            } completion: { _ in
                stage.removeFromSuperview()
                self.isRunning = false
            }
        }
        // The movement leaves before the leaf takes the main thread.
        CATransaction.flush()
        Task { @MainActor in land() }
    }
}

/// The picture of the page at the width of the view. On a card it starts below
/// the room of the bar (`PagePicture.headroom`); open, it shows it.
private final class GrowingPage: UIView {
    var isOpen = false { didSet { setNeedsLayout() } }
    private let picture: PagePicture?
    private let image: UIImageView

    init(_ picture: PagePicture?) {
        self.picture = picture
        image = UIImageView(image: picture?.image)
        super.init(frame: .zero)
        backgroundColor = UIColor(Color.pinkhaSurface)
        clipsToBounds = true
        layer.cornerCurve = .continuous
        addSubview(image)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard let picture, picture.image.size.width > 0 else { return }
        let height = bounds.width * picture.image.size.height / picture.image.size.width
        let hidden = isOpen ? 0 : picture.headroom * bounds.width / max(picture.pageWidth, 1)
        image.frame = CGRect(x: 0, y: -hidden, width: bounds.width, height: height)
    }
}
