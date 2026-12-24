#if DEBUG && targetEnvironment(macCatalyst)
import UIKit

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
        if let size = value(after: "--window-size", in: args).flatMap(parseSize) {
            scene.sizeRestrictions?.maximumSize = CGSize(width: 4000, height: 4000)
            scene.requestGeometryUpdate(.Mac(systemFrame: CGRect(origin: CGPoint(x: 60, y: 60), size: size))) { error in
                print("MacWindowSnapshot: geometry refused: \(error)")
            }
        }
        // Past the splash, and past the screen `--screen` opens.
        try? await Task.sleep(for: .seconds(4))
        guard let window = scene.windows.first(where: \.isKeyWindow) ?? scene.windows.first else { return }
        if args.contains("--snapshot-dark") {
            window.overrideUserInterfaceStyle = .dark
            try? await Task.sleep(for: .seconds(1))
        }
        let image = UIGraphicsImageRenderer(bounds: window.bounds).image { _ in
            window.drawHierarchy(in: window.bounds, afterScreenUpdates: true)
        }
        try? image.pngData()?.write(to: URL(fileURLWithPath: path))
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
