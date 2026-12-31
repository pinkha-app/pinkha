import Foundation
import PinkhaFFI
#if canImport(UIKit)
import UIKit
#endif

extension PinkhaStore {
    private static let deviceKey = "pinkha.device.id"

    /// This device's name among the files of the mirror, made once.
    private static var deviceID: String {
        if let known = UserDefaults.standard.string(forKey: deviceKey) { return known }
        let made = UUID().uuidString.lowercased()
        UserDefaults.standard.set(made, forKey: deviceKey)
        return made
    }

    /// The iPhone is what the others mirror when they first meet.
    private static var isReference: Bool {
        #if canImport(UIKit)
        UIDevice.current.userInterfaceIdiom == .phone
        #else
        false
        #endif
    }

    /// Removes again what was forgotten: settings read anew write their
    /// default back, which would then pass for a choice made here.
    public func forgetMirroredPreferences(recentStripKey: String) {
        MirroredPreferences(recentStripKey: recentStripKey).forget(forgottenPreferences)
    }

    /// Exchanges the Desk and the preferences with the other devices, through
    /// the library in files. One at a time; nothing on the classic library.
    public func mirrorDevices(recentStripKey: String) {
        guard let api, api.isVault(), !isMirroring else { return }
        isMirroring = true
        let preferences = MirroredPreferences(recentStripKey: recentStripKey)
        let local = preferences.read()
        let device = Self.deviceID
        let isReference = Self.isReference
        Task {
            let outcome = await Task.detached(priority: .utility) {
                Result {
                    try api.mirrorDevices(deviceId: device, isReference: isReference, preferences: local)
                }
            }.value
            isMirroring = false
            guard api === self.api else { return }
            // Even after a failure: what waits on the mirror must not wait
            // for ever.
            mirrorIsCurrent = true
            switch outcome {
            case .success(let taken):
                if !taken.preferences.isEmpty || !taken.forgottenPreferences.isEmpty {
                    preferences.apply(taken.preferences)
                    preferences.forget(taken.forgottenPreferences)
                    forgottenPreferences = taken.forgottenPreferences
                    mirroredPreferencesGeneration &+= 1
                }
                if taken.deskChanged { load() }
            case .failure(let error):
                // The next exchange tries again.
                VaultRegistry.log.error("mirror failed: \(String(describing: error), privacy: .public)")
            }
        }
    }
}
