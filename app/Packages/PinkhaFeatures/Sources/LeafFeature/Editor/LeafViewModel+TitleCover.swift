import SwiftUI
import PhotosUI
import UniformTypeIdentifiers
import PinkhaComposer
import PinkhaCore
import PinkhaFFI

// ── Title and cover ───────────────────────────────────────────────────────────

public extension LeafViewModel {

    func saveTitle() {
        let oldTitle = lastPersistedTitle
        let newTitle = title
        guard oldTitle != newTitle else { return }
        do {
            try api.updateLeafTitle(id: leafId, newTitle: newTitle)
            lastPersistedTitle = newTitle
            // Broadcast so every mounted LeafView refreshes the
            // copy of this doc it keeps in `docMetaById` for its
            // breadcrumb — otherwise a child still shows the stale
            // parent title until you pop back to root and re-enter.
            NotificationCenter.default.post(
                name: Composer.docTitleChangedNotification,
                object: nil,
                userInfo: ["leafId": leafId])
            undoMgr.registerUndo(withTarget: self) { vm in
                vm.title = oldTitle
                vm.saveTitle()
            }
        } catch { report(error) }
    }

    func saveCover(_ newCover: String?) {
        let oldCover = self.cover
        guard oldCover != newCover else {
            cover = newCover
            return
        }
        do {
            cover = newCover
            try api.updateLeafCover(id: leafId, cover: newCover)
            undoMgr.registerUndo(withTarget: self) { vm in vm.saveCover(oldCover) }
        } catch { report(error) }
    }

    /// Sets the page icon and persists to SQLite via the FFI. Mirrors
    /// `saveCover` for the icon slot — emoji, filename, or remote URL.
    func saveIcon(_ newIcon: String?) {
        let oldIcon = self.icon
        guard oldIcon != newIcon else {
            icon = newIcon
            return
        }
        do {
            icon = newIcon
            try api.updateLeafIcon(id: leafId, icon: newIcon)
            undoMgr.registerUndo(withTarget: self) { vm in vm.saveIcon(oldIcon) }
        } catch { report(error) }
    }

    /// Sets (or clears with `nil`) the per-leaf Books-style theme.
    /// Same optimistic-then-FFI pattern as `saveAccentColor`.
    func saveTheme(_ newTheme: String?) {
        guard theme != newTheme else { return }
        let previous = theme
        theme = newTheme
        do {
            try api.updateLeafTheme(id: leafId, theme: newTheme)
            undoMgr.registerUndo(withTarget: self) { vm in
                vm.saveTheme(previous)
            }
        } catch {
            report(error)
            theme = previous
        }
    }

    /// PRO-62 : persists the leaf's `ReaderSettings` bundle (font
    /// scale / family / bold / 4 spacings / justify / dark variant
    /// / custom-layout flag). Round-trips through JSON to mirror the
    /// Rust shape. Optimistic update, FFI persist, undo registration.
    func saveReaderSettings(_ newSettings: LeafReaderSettings) {
        // Editing from the leaf makes its settings its own — even when the
        // values happen to equal the default, the leaf now keeps them.
        guard readerSettings != newSettings || !hasOwnReaderSettings else { return }
        persistReaderSettings(newSettings)
    }

    /// Drops the leaf's own settings: it renders with the app-wide default
    /// again, and follows it from now on. Undoable.
    func useDefaultReaderSettings() {
        guard hasOwnReaderSettings else { return }
        persistReaderSettings(nil)
    }

    /// Hands in the app-wide default. A leaf that follows it re-renders at
    /// once; a leaf with its own settings only remembers it.
    func followDefaultReaderSettings(_ defaults: LeafReaderSettings) {
        defaultReaderSettings = defaults
        if !hasOwnReaderSettings, readerSettings != defaults {
            readerSettings = defaults
        }
    }

    /// After « Apply to all leaves »: the library already dropped this
    /// leaf's theme and settings (one Rust call for every leaf), so only the
    /// memory follows — nothing is persisted, and no undo step is added.
    func followDefaultRenderingAfterReset(_ defaults: LeafReaderSettings) {
        theme = nil
        hasOwnReaderSettings = false
        defaultReaderSettings = defaults
        readerSettings = defaults
    }

    /// `nil` = follow the default. Optimistic, persisted through the FFI,
    /// with its inverse registered for undo.
    private func persistReaderSettings(_ own: LeafReaderSettings?) {
        let previous: LeafReaderSettings? = hasOwnReaderSettings ? readerSettings : nil
        let previousEffective = readerSettings
        hasOwnReaderSettings = own != nil
        readerSettings = own ?? defaultReaderSettings
        do {
            let json: String? = try own.map {
                String(decoding: try JSONEncoder().encode($0), as: UTF8.self)
            }
            try api.updateLeafReaderSettings(id: leafId, settingsJson: json)
            undoMgr.registerUndo(withTarget: self) { vm in
                vm.persistReaderSettings(previous)
            }
        } catch {
            report(error)
            hasOwnReaderSettings = previous != nil
            readerSettings = previousEffective
        }
    }

    /// Sets (or clears with `nil`) the per-leaf writing direction.
    /// Same pattern as `saveAccentColor` — optimistic UI update, then
    /// FFI persist, then undo registration.
    func saveTextDirection(_ newDirection: String?) {
        guard textDirection != newDirection else { return }
        let previous = textDirection
        textDirection = newDirection
        do {
            try api.updateLeafTextDirection(id: leafId, textDirection: newDirection)
            undoMgr.registerUndo(withTarget: self) { vm in
                vm.saveTextDirection(previous)
            }
        } catch {
            report(error)
            textDirection = previous
        }
    }

    /// Sets (or clears with `nil`) the per-leaf accent color and
    /// persists. Mutates the published value first so SwiftUI repaints
    /// the chrome immediately, then registers the inverse on the undo
    /// manager so cmd-Z restores the previous choice.
    func saveAccentColor(_ newColor: String?) {
        guard accentColor != newColor else { return }
        let previous = accentColor
        accentColor = newColor
        do {
            try api.updateLeafAccentColor(id: leafId, accentColor: newColor)
            undoMgr.registerUndo(withTarget: self) { vm in
                vm.saveAccentColor(previous)
            }
        } catch {
            report(error)
            accentColor = previous
        }
    }

    /// Toggles the read-only lock and persists. Source of truth for the lock
    /// flag — replaces the legacy per-doc UserDefaults entry. The toolbar
    /// reads `vm.locked` for the icon and calls this on tap; imports default
    /// the flag to `true` on the Rust side, the lock UI inherits naturally.
    /// Written first: a refused write leaves the lock as it was on screen
    /// too, not only on disk.
    func saveLocked(_ newLocked: Bool) {
        guard locked != newLocked else { return }
        if isLockedByReading {
            unlockAfterReading()
            staysOpen = !locked
            return
        }
        let oldLocked = locked
        do {
            try api.updateLeafLocked(id: leafId, locked: newLocked)
            locked = newLocked
            staysOpen = !newLocked
            undoMgr.registerUndo(withTarget: self) { vm in vm.saveLocked(oldLocked) }
        } catch { report(error) }
    }

    /// Locks the leaf because the user left it (« Lock a leaf when leaving
    /// it »).
    ///
    /// What was typed is written first, and the lock waits if it could not
    /// be: a refused save must be met by an editor the user can still act
    /// in. A leaf its reader locked is not written again. Not an undo step —
    /// nobody did it, and ↩︎ should bring back the last edit, not the lock.
    func lockOnLeaving() {
        guard !locked || isLockedByReading else { return }
        flushAllBursts()
        saveTitle()
        guard conflict == nil, errorMessage == nil else { return }
        do {
            try api.updateLeafLocked(id: leafId, locked: true)
            locked = true
        } catch { report(error) }
    }

    /// Stores a picked cover — re-encoded and without its location, off
    /// the main thread (`CoverImageStorage.save`) — then points the leaf at it.
    func saveCoverImage(data: Data, fileExtension: String = "jpg") async {
        do {
            let name = try await Task.detached(priority: .userInitiated) {
                try Self.writeCoverImage(data: data, fileExtension: fileExtension)
            }.value
            saveCover(name)
        } catch { report(error) }
    }

    func saveCoverImageFromFile(_ url: URL) async {
        let acces = url.startAccessingSecurityScopedResource()
        defer {
            if acces { url.stopAccessingSecurityScopedResource() }
        }
        do {
            let data = try Data(contentsOf: url)
            await saveCoverImage(data: data, fileExtension: Self.imageExtension(url.pathExtension))
        } catch { report(error) }
    }

    /// Every cover gets a name of its own, as a book's does. Named after the
    /// leaf, a second photo overwrote the first under the same name: the leaf
    /// saw no change and kept showing the old one, and undo had nothing to
    /// go back to. The extension follows the bytes (a HEIC lands as `.jpg`).
    nonisolated static func writeCoverImage(data: Data, fileExtension: String) throws -> String {
        try CoverImageStorage.save(data, baseName: UUID().uuidString.lowercased(), fileExtension: fileExtension)
    }

    /// Storage directory for cover images. Accessible by `LeafDecorView`.
    static func coversDirectory() throws -> URL {
        let base = try FileManager.default.url(
            for: .applicationSupportDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: true
        )
        let directory = base.appendingPathComponent("Pinkha/Covers", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        return directory
    }

    static func imageExtension(_ ext: String) -> String {
        let cleaned = ext.lowercased()
        return ["jpg", "jpeg", "png", "heic", "webp"].contains(cleaned) ? cleaned : "jpg"
    }
}
