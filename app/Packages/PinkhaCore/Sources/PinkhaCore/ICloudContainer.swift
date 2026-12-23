import Foundation

/// The app's folder in iCloud Drive: the only way to ask for it.
///
/// - Important: blocking, both ask the iCloud daemon.
public enum ICloudContainer {
    /// For what one device keeps of itself: the classic library's snapshots,
    /// the launch log. `nil` without iCloud, and always on the Mac.
    ///
    /// The Mac's classic library is its own, empty at first. In the same
    /// folder its snapshots would push the iPhone's out of the rotation, and
    /// its launches would read as a lost library.
    public static func url(_ fileManager: FileManager = .default) -> URL? {
        #if targetEnvironment(macCatalyst)
        nil
        #else
        sharedURL(fileManager)
        #endif
    }

    /// For what every device shares: the library in files, and its
    /// snapshots, which each device keeps under a key of its own.
    public static func sharedURL(_ fileManager: FileManager = .default) -> URL? {
        fileManager.url(forUbiquityContainerIdentifier: nil)
    }
}
