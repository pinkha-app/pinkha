import Foundation
import PinkhaFFI

/// Published pages are public: every image goes through `VaultImageEncoder`
/// before Rust names and uploads it — the last line of defence for images
/// that never passed through the app's insertion (older images, a Notion
/// import, a received `.pinkha` file). Called by Rust off the main thread.
///
/// A picture without location keeps its exact bytes; one with a location
/// is rewritten without it; one whose location survives is refused, and
/// Rust then refuses the whole page.
public final class LocationStrippingCleaner: PublishImageCleaner, @unchecked Sendable {
    public init() {}

    public func clean(data: Data, fileExtension: String) throws -> CleanImage {
        do {
            let prepared = try VaultImageEncoder.prepare(data, fileExtension: fileExtension)
            return CleanImage(data: prepared.data, fileExtension: prepared.fileExtension)
        } catch VaultImageEncoder.Failure.locationNotRemovable {
            throw ImageCleanError.LocationNotRemovable
        } catch {
            throw ImageCleanError.Failed(detail: error.localizedDescription)
        }
    }
}
