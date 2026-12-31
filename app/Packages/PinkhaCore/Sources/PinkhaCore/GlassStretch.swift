import CoreFoundation

/// How the system's glass buttons move when a page is pushed: the bubble
/// swells, dips and settles. Recorded frame by frame on iOS 27.3
/// (2026-12-31), as its height at each instant over its height at rest.
enum GlassStretch {
    struct Step {
        /// Seconds since the page changed.
        let time: CGFloat
        let scale: CGFloat
    }

    static let steps: [Step] = [
        (0, 1), (0.049, 1.009), (0.082, 1.036), (0.115, 1.114), (0.15, 1.186), (0.183, 1.211),
        (0.216, 1.18), (0.25, 1.123), (0.282, 1.064), (0.315, 1.02), (0.35, 0.991), (0.383, 0.98),
        (0.416, 0.977), (0.45, 0.982), (0.5, 0.989), (0.565, 0.998), (0.633, 1.002), (0.75, 1),
    ].map { Step(time: $0.0, scale: $0.1) }
}
