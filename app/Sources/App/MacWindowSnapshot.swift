#if DEBUG && targetEnvironment(macCatalyst)
import UIKit
import PinkhaComposer

/// A development aid: the app draws its own window into a PNG, so a layout
/// can be checked without bringing the window in front of whoever uses the
/// Mac. Launched behind (`open -g`), a window may only exist as a Stage
/// Manager thumbnail, which `screencapture` would return instead.
///
///     --snapshot <file.png> [--window-size 1440x900] [--snapshot-dark]
///
/// The title bar and the native toolbar are drawn by the system, outside
/// the window's layers: they are not in the picture.
enum MacWindowSnapshot {
    @MainActor
    static func runIfRequested() async {
        let args = ProcessInfo.processInfo.arguments
        guard let path = value(after: "--snapshot", in: args) else { return }
        guard let scene = UIApplication.shared.connectedScenes
            .compactMap({ $0 as? UIWindowScene }).first else { return }
        // A geometry request made before the window is up is dropped.
        try? await Task.sleep(for: .seconds(2))
        applyWindowSize(to: scene, args: args)
        // Past the splash, and past the screen `--screen` opens.
        try? await Task.sleep(for: .seconds(4))
        guard let window = scene.windows.first(where: \.isKeyWindow) ?? scene.windows.first else { return }
        if args.contains("--snapshot-dark") {
            window.overrideUserInterfaceStyle = .dark
            try? await Task.sleep(for: .seconds(1))
        }
        write(window, to: path)
    }

    /// Checks, without a click, that a section keeps its state when another
    /// is shown (#636): the sidebar only sets `selectedTab`, and the hidden
    /// `TabView` is what keeps each section alive.
    ///
    ///     --store-screenshots --screen leaf --mac-section-roundtrip <prefix>
    ///
    /// Scrolls the list and the open leaf, shows Recents, comes back to the
    /// Library, and writes a picture at each step plus `<prefix>-report.txt`:
    /// the same scroll views back at the same offsets mean the path and the
    /// reading position both survived.
    @MainActor
    static func runSectionRoundTripIfRequested(composer: Composer) async {
        let args = ProcessInfo.processInfo.arguments
        guard let prefix = value(after: "--mac-section-roundtrip", in: args),
              let scene = UIApplication.shared.connectedScenes
                .compactMap({ $0 as? UIWindowScene }).first else { return }
        try? await Task.sleep(for: .seconds(2))
        applyWindowSize(to: scene, args: args)
        try? await Task.sleep(for: .seconds(4))
        guard let window = scene.windows.first(where: \.isKeyWindow) ?? scene.windows.first else { return }
        window.overrideUserInterfaceStyle = .dark
        var report: [String] = []
        defer {
            try? report.joined(separator: "\n")
                .write(toFile: "\(prefix)-report.txt", atomically: true, encoding: .utf8)
        }
        // Every column that can scroll: the list and the open page.
        let scrolled = visibleScrollViews(in: window).filter { $0.contentSize.height > $0.bounds.height }
        guard !scrolled.isEmpty else {
            report.append("no scrollable view on screen")
            return
        }
        for view in scrolled {
            let reachable = view.contentSize.height - view.bounds.height + view.adjustedContentInset.bottom
            view.setContentOffset(CGPoint(x: 0, y: view.contentOffset.y + min(300, reachable)), animated: false)
        }
        try? await Task.sleep(for: .seconds(1))
        let before = scrolled.map(\.contentOffset.y)
        write(window, to: "\(prefix)-1-library.png")

        composer.selectedTab = .recents
        try? await Task.sleep(for: .seconds(2))
        write(window, to: "\(prefix)-2-recents.png")
        let shownOnRecents = scrolled.map(isVisible)

        composer.selectedTab = .leaves
        try? await Task.sleep(for: .seconds(2))
        write(window, to: "\(prefix)-3-library-again.png")
        let after = visibleScrollViews(in: window)

        for (i, view) in scrolled.enumerated() {
            let x = Int(view.superview?.convert(view.frame, to: window).minX ?? 0)
            report.append("""
                scroll view at x=\(x): offset \(Int(before[i])) → \(Int(view.contentOffset.y)), \
                visible on Recents: \(shownOnRecents[i]), back on screen: \(after.contains { $0 === view })
                """)
        }
    }

    private static func applyWindowSize(to scene: UIWindowScene, args: [String]) {
        guard let size = value(after: "--window-size", in: args).flatMap(parseSize) else { return }
        scene.sizeRestrictions?.maximumSize = CGSize(width: 4000, height: 4000)
        scene.requestGeometryUpdate(.Mac(systemFrame: CGRect(origin: CGPoint(x: 60, y: 60), size: size))) { error in
            print("MacWindowSnapshot: geometry refused: \(error)")
        }
    }

    private static func write(_ window: UIWindow, to path: String) {
        let image = UIGraphicsImageRenderer(bounds: window.bounds).image { _ in
            window.drawHierarchy(in: window.bounds, afterScreenUpdates: true)
        }
        try? image.pngData()?.write(to: URL(fileURLWithPath: path))
    }

    private static func visibleScrollViews(in view: UIView) -> [UIScrollView] {
        var found: [UIScrollView] = []
        func walk(_ view: UIView) {
            if let scroll = view as? UIScrollView, isVisible(scroll) { found.append(scroll) }
            view.subviews.forEach(walk)
        }
        walk(view)
        return found
    }

    private static func isVisible(_ view: UIView) -> Bool {
        guard view.window != nil else { return false }
        var current: UIView? = view
        while let v = current {
            if v.isHidden || v.alpha < 0.01 { return false }
            current = v.superview
        }
        return true
    }

    private static func value(after flag: String, in args: [String]) -> String? {
        guard let i = args.firstIndex(of: flag), i + 1 < args.count else { return nil }
        return args[i + 1]
    }

    private static func parseSize(_ text: String) -> CGSize? {
        let parts = text.split(separator: "x").compactMap { Double($0) }
        guard parts.count == 2 else { return nil }
        return CGSize(width: parts[0], height: parts[1])
    }
}
#endif
