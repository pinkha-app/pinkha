#if canImport(UIKit)
import UIKit

/// Carries the glass buttons from the bar of one tab to the bar of the next.
///
/// The system morphs its buttons when they change inside one navigation bar,
/// but each tab has a bar of its own, so between tabs it only cuts. The new
/// bar therefore opens with a picture of the buttons that were there, and
/// swaps them at once for its own: the system plays its own transition.
@MainActor
public final class BarHandover: NSObject {
    /// The bar seen last. Off the screen once the tab has changed, but it
    /// still holds the buttons it had.
    private weak var last: UINavigationBar?
    /// After SwiftUI's update, before Core Animation's commit (2 000 000):
    /// the new bar is never drawn with its own buttons first.
    private static let beforeCommit: CFIndex = 1_999_999

    /// Long enough for a tab opened for the first time to have its buttons.
    private static let patience: CFTimeInterval = 0.4
    private var watch: CFRunLoopObserver?

    /// To call once a tab has settled. False while it shows no bar.
    @discardableResult
    public func settle() -> Bool {
        last = Self.visibleBar()
        return last != nil
    }

    /// To call from the tab view's selection: UIKit has already put the new
    /// tab in place then, and nothing of it is drawn yet.
    public func arrive() {
        stopWatching()
        let old = last
        guard !UIAccessibility.isReduceMotionEnabled else { return }
        if handOver(from: old) { return }
        let deadline = CACurrentMediaTime() + Self.patience
        let observer = CFRunLoopObserverCreateWithHandler(
            nil, CFRunLoopActivity.beforeWaiting.rawValue, true, Self.beforeCommit
        ) { [weak self] _, _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                if self.handOver(from: old) || CACurrentMediaTime() > deadline { self.stopWatching() }
            }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
        watch = observer
    }

    private func stopWatching() {
        if let watch { CFRunLoopObserverInvalidate(watch) }
        watch = nil
    }

    /// False while the new bar has no buttons to receive the old ones.
    private func handOver(from old: UINavigationBar?) -> Bool {
        guard settle(), let bar = last, bar !== old, let item = bar.topItem,
              !(item.leadingItemGroups.isEmpty && item.trailingItemGroups.isEmpty) else { return false }
        // The Desk draws its buttons without a bar: the new ones then stretch
        // from themselves.
        let source = old ?? bar
        let sides = [
            Side(of: item, \.leadingItemGroups, pictures: Self.pictures(of: source, leading: true)),
            Side(of: item, \.trailingItemGroups, pictures: Self.pictures(of: source, leading: false)),
        ]
        guard sides.contains(where: { !$0.pictures.isEmpty }) else { return old != nil }

        let showPictures = {
            UIView.performWithoutAnimation {
                sides.forEach { $0.showPictures() }
                bar.layoutIfNeeded()
            }
        }
        showPictures()
        Self.onceBeforeCommit {
            showPictures()
            // The next frame, once they are drawn.
            DispatchQueue.main.async {
                showPictures()
                UIView.animate(springDuration: 0.5) {
                    sides.forEach { $0.showOwn() }
                    bar.layoutIfNeeded()
                }
            }
        }
        return true
    }

    /// The buttons on one side of a bar, and the pictures shown before them.
    @MainActor
    private final class Side {
        let pictures: [UIBarButtonItemGroup]
        private let item: UINavigationItem
        private let groups: ReferenceWritableKeyPath<UINavigationItem, [UIBarButtonItemGroup]>
        private var own: [UIBarButtonItemGroup] = []

        init(of item: UINavigationItem,
             _ groups: ReferenceWritableKeyPath<UINavigationItem, [UIBarButtonItemGroup]>,
             pictures: [UIBarButtonItemGroup]) {
            self.item = item
            self.groups = groups
            self.pictures = pictures
            own = item[keyPath: groups]
        }

        /// SwiftUI may set the bar's buttons again meanwhile: what it set
        /// last is what comes after the pictures.
        func showPictures() {
            guard item[keyPath: groups] != pictures else { return }
            own = item[keyPath: groups]
            item[keyPath: groups] = pictures
        }

        func showOwn() { item[keyPath: groups] = own }
    }

    private static func onceBeforeCommit(_ work: @escaping @MainActor () -> Void) {
        let observer = CFRunLoopObserverCreateWithHandler(
            nil, CFRunLoopActivity.beforeWaiting.rawValue, false, beforeCommit
        ) { _, _ in MainActor.assumeIsolated(work) }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
    }

    // MARK: - What is on screen

    private static func visibleBar() -> UINavigationBar? {
        let window = UIApplication.shared.connectedScenes
            .compactMap { ($0 as? UIWindowScene)?.keyWindow }.first
        guard let window else { return nil }
        return bars(in: window).last { bar in
            !bar.isHidden && bar.alpha > 0 && window.bounds.intersects(bar.convert(bar.bounds, to: nil))
        }
    }

    private static func bars(in view: UIView) -> [UINavigationBar] {
        if let bar = view as? UINavigationBar { return [bar] }
        return view.isHidden ? [] : view.subviews.flatMap(bars)
    }

    /// One group per side, as the system shares one glass between them.
    private static func pictures(of bar: UINavigationBar, leading: Bool) -> [UIBarButtonItemGroup] {
        let icons = bubbles(of: bar)
            .filter { ($0.convert($0.bounds, to: bar).midX < bar.bounds.midX) == leading }
            .flatMap(\.subviews)
        guard !icons.isEmpty else { return [] }
        let items = icons.map { icon in
            // The icon itself, without the margins its bubble adds.
            let content = icon.subviews.first ?? icon
            let picture = UIGraphicsImageRenderer(bounds: content.bounds).image { content.layer.render(in: $0.cgContext) }
            // A shape only: off the screen, a layer no longer knows the dark mode.
            let view = UIImageView(image: picture.withRenderingMode(.alwaysTemplate))
            view.tintColor = .label
            return UIBarButtonItem(customView: view)
        }
        return [.fixedGroup(representativeItem: nil, items: items)]
    }

    /// The outermost views as tall as a button and far from as wide as the
    /// bar, on the line of the buttons.
    static func bubbles(of bar: UINavigationBar) -> [UIView] {
        let line = CGRect(x: 0, y: 0, width: bar.bounds.width, height: 54).insetBy(dx: -1, dy: -1)
        func look(in view: UIView) -> [UIView] {
            view.subviews.flatMap { child -> [UIView] in
                guard !child.isHidden, child.alpha > 0 else { return [] }
                let place = child.convert(child.bounds, to: bar)
                if (40...50).contains(place.height), place.width >= 40, place.width < bar.bounds.width * 0.7,
                   line.contains(place), !child.subviews.isEmpty {
                    return [child]
                }
                return look(in: child)
            }
        }
        return look(in: bar)
    }
}
#endif
