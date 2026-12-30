import AVFoundation
import PinkhaFFI
import UIKit
import UniformTypeIdentifiers

/// The videos of the leaves, files beside the pictures. A video is big: it
/// goes from file to file, never through memory.
public enum VideoStorage {
    /// What both iOS plays and Obsidian shows.
    public static let types: [UTType] = [.mpeg4Movie, .quickTimeMovie]
        + [UTType("com.apple.m4v-video")].compactMap(\.self)

    public enum Refusal: LocalizedError, Equatable {
        case format
        /// The video says where it was taken, and that could not be removed.
        case locationNotRemovable

        public var errorDescription: String? {
            switch self {
            case .format:
                String(localized: "This video can't be played here. Choose an MP4 or MOV file.")
            case .locationNotRemovable:
                String(localized: "This video says where it was taken, and that could not be removed, so it was not added.")
            }
        }
    }

    /// Copies a video beside the pictures and returns its new name, which
    /// keeps the one it came with. As for a picture, where it was taken is
    /// left out: a leaf is shared and published.
    public static func save(from source: URL) async throws -> String {
        let asset = AVURLAsset(url: source)
        guard isVideo(source), try await asset.load(.isPlayable),
              try await !asset.loadTracks(withMediaType: .video).isEmpty else { throw Refusal.format }
        let name = freshVideoName(original: source.lastPathComponent)
        let target = try ImageStorage.directory().appendingPathComponent(name)
        if try await hasLocation(asset) {
            try await copyWithoutLocation(asset, to: target)
        } else {
            try FileManager.default.copyItem(at: source, to: target)
        }
        VaultAssets.share(name, at: target)
        return name
    }

    private static func isVideo(_ url: URL) -> Bool {
        ["mp4", "mov", "m4v"].contains(url.pathExtension.lowercased())
    }

    static func hasLocation(_ asset: AVURLAsset) async throws -> Bool {
        let places: [AVMetadataIdentifier] = [
            .commonIdentifierLocation, .quickTimeMetadataLocationISO6709, .quickTimeUserDataLocationISO6709,
            .identifier3GPUserDataLocation,
        ]
        let metadata = try await asset.load(.metadata)
        return places.contains { !AVMetadataItem.metadataItems(from: metadata, filteredByIdentifier: $0).isEmpty }
    }

    /// Passthrough: the picture and the sound are copied, not encoded again.
    private static func copyWithoutLocation(_ asset: AVURLAsset, to target: URL) async throws {
        guard let export = AVAssetExportSession(asset: asset, presetName: AVAssetExportPresetPassthrough) else {
            throw Refusal.locationNotRemovable
        }
        export.metadataItemFilter = .forSharing()
        let type: AVFileType = switch target.pathExtension.lowercased() {
        case "mov": .mov
        case "m4v": .m4v
        default: .mp4
        }
        do {
            try await export.export(to: target, as: type)
            guard try await !hasLocation(AVURLAsset(url: target)) else { throw Refusal.locationNotRemovable }
        } catch {
            try? FileManager.default.removeItem(at: target)
            throw error
        }
    }
}

/// What a video shows before it is played.
public struct VideoPoster: Sendable {
    public let image: UIImage?
    /// The right way up, in pixels.
    public let size: CGSize
    public let seconds: Double

    /// `nil` when the file is missing or is not a video.
    public init?(of file: String, maxPixelSize: CGFloat) async {
        guard let url = ImageStorage.url(for: file), FileManager.default.fileExists(atPath: url.path) else { return nil }
        let asset = AVURLAsset(url: url)
        guard let track = try? await asset.loadTracks(withMediaType: .video).first,
              let (natural, turn) = try? await track.load(.naturalSize, .preferredTransform) else { return nil }
        let turned = CGRect(origin: .zero, size: natural).applying(turn)
        guard turned.width > 0, turned.height > 0 else { return nil }
        size = turned.size
        seconds = (try? await asset.load(.duration).seconds) ?? 0
        let generator = AVAssetImageGenerator(asset: asset)
        generator.appliesPreferredTrackTransform = true
        generator.maximumSize = CGSize(width: maxPixelSize, height: maxPixelSize)
        // The first frame is often black.
        let moment = CMTime(seconds: min(1, seconds / 4), preferredTimescale: 600)
        image = (try? await generator.image(at: moment)).map { UIImage(cgImage: $0.image) }
    }
}
