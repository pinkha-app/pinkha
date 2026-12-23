import Foundation

/// The app's folder in iCloud Drive: the only way to ask for it.
public enum ICloudContainer {
    /// `nil` without iCloud, and always on the Mac.
    ///
    /// The Mac has a library of its own, empty at first, and nothing syncs
    /// the two. In the same folder, its snapshots would push the iPhone's
    /// out of the rotation, and its launches would read as a lost library.
    ///
    /// - Important: blocking, it asks the iCloud daemon.
    public static func url(_ fileManager: FileManager = .default) -> URL? {
        #if targetEnvironment(macCatalyst)
        nil
        #else
        fileManager.url(forUbiquityContainerIdentifier: nil)
        #endif
    }
}
