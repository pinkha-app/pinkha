import CoreGraphics

/// What the bottom of a leaf does while full text comes or goes, on the one
/// clock of `ReaderMode.motion`: 0 in full text, 1 with the controls.
///
/// The blur is up before the bars show. It cannot be otherwise: the system
/// gives them all of their blur as soon as their alpha passes 0.01, so what
/// is not yet up by then jumps. Read backwards, it is the way in: the bars go,
/// then the blur settles.
enum ReaderChromeMotion {
    /// Where the blur is up and the bars start.
    static let barsStart: CGFloat = 0.35
    /// How far below its place a control starts.
    static let rise: CGFloat = 12

    static func blurShare(at progress: CGFloat) -> CGFloat {
        eased(progress / barsStart)
    }

    static func barsShare(at progress: CGFloat) -> CGFloat {
        min(max((progress - barsStart) / (1 - barsStart), 0), 1)
    }

    /// Soft at both ends, so that the blur does not start or stop dead.
    private static func eased(_ value: CGFloat) -> CGFloat {
        let bounded = min(max(value, 0), 1)
        return bounded * bounded * (3 - 2 * bounded)
    }
}
