#if canImport(UIKit)
import Foundation
import PinkhaFFI
import UIKit

/// `--ui-test-vault-late-picture` (#659): the app opens a throwaway vault
/// where another device left a leaf with a picture whose bytes iCloud has
/// not downloaded yet — a placeholder, replaced by the real file a few
/// seconds after the opening. The leaf first says it waits for iCloud, then
/// shows the picture without being reopened. Never the user's vault: a
/// fresh folder in the app's temporary directory, with its own registry.
enum UITestLatePictureSeed {
    static var isOn: Bool {
        ProcessInfo.processInfo.arguments.contains("--ui-test-vault-late-picture")
    }

    static let leafTitle = "Late picture"

    /// Seeds the vault; returns its key and the opener that reaches it.
    static func prepare() throws -> (key: String, opener: @Sendable (String) -> VaultOpening) {
        let base = FileManager.default.temporaryDirectory
            .appendingPathComponent("pinkha-ui-test-late-\(UUID().uuidString)", isDirectory: true)
        let root = base.appendingPathComponent("Library", isDirectory: true)
        let assets = root.appendingPathComponent("_assets", isDirectory: true)
        try FileManager.default.createDirectory(at: assets, withIntermediateDirectories: true)
        let registry = VaultRegistry(
            supportDirectory: base.appendingPathComponent("Support", isDirectory: true),
            cachesDirectory: base.appendingPathComponent("Caches", isDirectory: true),
            pinkhaRoot: { _ in root })
        let record = try registry.pinkhaVault(iCloudAvailable: false)

        // The other device: its own index, the same files.
        let other = try PinkhaApi.openVault(
            files: CoordinatedVaultFiles(root: root),
            indexPath: base.appendingPathComponent("other.db").path,
            cacheDir: base.appendingPathComponent("OtherCache").path)
        let leafId = try other.createLeaf(title: leafTitle)
        let name = UUID().uuidString.lowercased() + ".png"
        _ = try other.addBlock(leafId: leafId, blockContentJson: #"{"Image":{"file":"\#(name)"}}"#)

        let png = picture()
        let placeholder = assets.appendingPathComponent(VaultPlaceholder.placeholderName(for: name))
        try PropertyListSerialization.data(
            fromPropertyList: ["NSURLNameKey": name, "NSURLFileSizeKey": png.count],
            format: .binary, options: 0
        ).write(to: placeholder)
        Task.detached(priority: .utility) {
            try? await Task.sleep(for: .seconds(8))
            try? png.write(to: assets.appendingPathComponent(name), options: .atomic)
            try? FileManager.default.removeItem(at: placeholder)
        }
        return (record.key, { key in VaultOpener.open(key: key, registry: registry) })
    }

    private static func picture() -> Data {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let size = CGSize(width: 600, height: 400)
        return UIGraphicsImageRenderer(size: size, format: format).pngData { context in
            UIColor(red: 0.85, green: 0.45, blue: 0.35, alpha: 1).setFill()
            context.fill(CGRect(origin: .zero, size: size))
        }
    }
}
#endif
