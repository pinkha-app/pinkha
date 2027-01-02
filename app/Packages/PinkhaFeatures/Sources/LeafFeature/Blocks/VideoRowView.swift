import AVKit
import PinkhaCore
import PinkhaFFI
import SwiftUI

/// `![[clip.mp4]]`: its poster, then the system's player in its place, with
/// its full screen. Nothing plays before it is asked to.
struct VideoRowView: View {
    let file: String
    let width: ImageWidthFfi

    @Environment(\.displayScale) private var displayScale
    @State private var columnWidth: CGFloat = 0
    @State private var poster: VideoPoster?
    @State private var isMissing = false
    @State private var missingState = MissingFileState.notFound
    @State private var downloadRequested = false
    @State private var isPlaying = false

    /// Where the row starts, before the file has said its size.
    private static let usualSize = CGSize(width: 1600, height: 900)
    /// A row that comes back has its height at once.
    @MainActor private static var knownSizes: [String: CGSize] = [:]

    private var sizing: ImageSizing {
        ImageSizing(picture: poster?.size ?? Self.knownSizes[file] ?? Self.usualSize,
                    screenHeight: ImageSizing.currentScreenHeight)
    }

    var body: some View {
        Group {
            if isMissing {
                missing
            } else {
                ImageFrame(sizing: sizing, width: width) {
                    if isPlaying, let url = ImageStorage.url(for: file) {
                        InlinePlayer(url: url).clipShape(.rect(cornerRadius: 10, style: .continuous))
                    } else {
                        cover
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 4)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { columnWidth = $0 }
        .task(id: LoadKey(file: file, width: columnWidth,
                          arrivals: VaultAssets.arrivals.generation)) { await load() }
        .fetchesMissingFile(file, isMissing: isMissing, requested: downloadRequested, state: $missingState)
    }

    private var cover: some View {
        Button { isPlaying = true } label: {
            ZStack {
                if let image = poster?.image {
                    Image(uiImage: image).resizable()
                } else {
                    Color(.secondarySystemFill)
                }
                Image(systemName: "play.fill")
                    .font(.system(size: 30, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(width: 72, height: 72)
                    .background(.black.opacity(0.75), in: .circle)
                    .overlay { Circle().stroke(.white, lineWidth: 2) }
            }
            .overlay(alignment: .bottomTrailing) { if let poster { length(poster.seconds) } }
            .clipShape(.rect(cornerRadius: 10, style: .continuous))
            .contentShape(.rect)
        }
        .buttonStyle(.pinkhaRowPress)
        .disabled(poster == nil)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("Video, \(videoTitle(file: file))"))
        .accessibilityValue(poster.map { Text(Self.spoken($0.seconds)) } ?? Text(verbatim: ""))
        .accessibilityAddTraits([.isButton, .startsMediaSession])
        .accessibilityIdentifier("video-block")
    }

    private func length(_ seconds: Double) -> some View {
        Text(Duration.seconds(seconds.rounded()), format: .time(pattern: seconds < 3600 ? .minuteSecond : .hourMinuteSecond))
            .font(.pinkha(.subheadline).weight(.semibold).monospacedDigit())
            .foregroundStyle(.white)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(.black.opacity(0.75), in: .capsule)
            .padding(8)
    }

    private static func spoken(_ seconds: Double) -> String {
        Duration.seconds(seconds.rounded()).formatted(.units(allowed: [.hours, .minutes, .seconds], width: .wide))
    }

    private var missing: some View {
        VStack(alignment: .leading, spacing: 4) {
            MissingFileLabel(state: missingState, notFound: "Video not found on this device",
                             notFoundIcon: "video.slash") { downloadRequested = true }
                .font(.pinkha(.body).weight(.semibold))
            Text(videoTitle(file: file)).font(.pinkha(.subheadline))
        }
        .foregroundStyle(.primary)
        .padding(12)
        .frame(maxWidth: .infinity, minHeight: 80, alignment: .leading)
        .background(Color(.secondarySystemFill), in: .rect(cornerRadius: 10, style: .continuous))
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("video-missing")
    }

    private struct LoadKey: Equatable {
        let file: String
        let width: CGFloat
        /// Files reached the device (#659): a missing one may be there now.
        let arrivals: Int
    }

    private func load() async {
        guard columnWidth > 0 else { return }
        let loaded = await VideoPoster(of: file, maxPixelSize: columnWidth * displayScale)
        guard !Task.isCancelled else { return }
        poster = loaded
        isMissing = loaded == nil
        if let loaded { Self.knownSizes[file] = loaded.size }
    }
}

/// The system's player: its controls, its full screen, its subtitles. It
/// starts because the poster was tapped, and stops with its row.
private struct InlinePlayer: UIViewControllerRepresentable {
    let url: URL

    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let controller = AVPlayerViewController()
        controller.player = AVPlayer(url: url)
        controller.allowsPictureInPicturePlayback = false
        controller.view.accessibilityIdentifier = "video-player"
        // Asked for by hand: heard with the silent switch on, as in Photos.
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        controller.player?.play()
        return controller
    }

    func updateUIViewController(_ controller: AVPlayerViewController, context: Context) {}

    static func dismantleUIViewController(_ controller: AVPlayerViewController, coordinator: ()) {
        controller.player?.pause()
        controller.player = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }
}
