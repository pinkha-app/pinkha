// The names the two interface kits give to the same things.

import SwiftUI
#if canImport(UIKit)
import UIKit

public typealias PlatformFont = UIFont
public typealias PlatformColor = UIColor
public typealias PlatformImage = UIImage

public extension UIFont {
    /// The PostScript names of a family's faces.
    static func faceNames(ofFamily family: String) -> [String] {
        fontNames(forFamilyName: family)
    }

    var family: String { familyName }
    var isItalicFace: Bool { fontDescriptor.symbolicTraits.contains(.traitItalic) }
}
#else
import AppKit

public typealias PlatformFont = NSFont
public typealias PlatformColor = NSColor
public typealias PlatformImage = NSImage

public extension NSFont {
    /// The PostScript names of a family's faces.
    static func faceNames(ofFamily family: String) -> [String] {
        (NSFontManager.shared.availableMembers(ofFontFamily: family) ?? [])
            .compactMap { $0.first as? String }
    }

    var family: String { familyName ?? fontName }
    var isItalicFace: Bool { fontDescriptor.symbolicTraits.contains(.italic) }
}
#endif

public extension PlatformImage {
    static func drawn(_ picture: CGImage) -> PlatformImage {
        #if canImport(UIKit)
        UIImage(cgImage: picture)
        #else
        NSImage(cgImage: picture, size: .zero)
        #endif
    }
}

/// What the app asks of the device, whichever kit it runs on.
@MainActor
public enum Platform {
    /// True on the Mac, under Catalyst and natively.
    public static var isMac: Bool {
        #if canImport(UIKit)
        UIDevice.current.userInterfaceIdiom == .mac
        #else
        true
        #endif
    }

    public static func copy(_ text: String) {
        #if canImport(UIKit)
        UIPasteboard.general.string = text
        #else
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #endif
    }

    /// Runs work that must not be cut short: the iPhone's screen stays on and
    /// iOS is asked for time, the Mac is kept from sleeping.
    public static func keepingAwake(_ reason: String, _ work: () async -> Void) async {
        #if canImport(UIKit)
        UIApplication.shared.isIdleTimerDisabled = true
        let background = UIApplication.shared.beginBackgroundTask(withName: reason)
        await work()
        if background != .invalid { UIApplication.shared.endBackgroundTask(background) }
        UIApplication.shared.isIdleTimerDisabled = false
        #else
        let activity = ProcessInfo.processInfo.beginActivity(
            options: [.userInitiated, .idleSystemSleepDisabled], reason: reason)
        await work()
        ProcessInfo.processInfo.endActivity(activity)
        #endif
    }
}

public extension View {
    /// The iPhone's wheels; a Mac has none, and takes its menu.
    @ViewBuilder
    func spinningPickerStyle() -> some View {
        #if os(iOS)
        pickerStyle(.wheel)
        #else
        pickerStyle(.menu)
        #endif
    }

    /// A title kept in the bar. A Mac window has one kind of title only.
    @ViewBuilder
    func inlineNavigationTitle() -> some View {
        #if os(iOS)
        navigationBarTitleDisplayMode(.inline)
        #else
        self
        #endif
    }
}

public extension ToolbarItemPlacement {
    /// The trailing end of the bar, or the Mac window's primary actions.
    static var barTrailing: ToolbarItemPlacement {
        #if os(iOS)
        .topBarTrailing
        #else
        .primaryAction
        #endif
    }
}

public extension Color {
    /// The page behind content.
    static var page: Color {
        #if canImport(UIKit)
        Color(uiColor: .systemBackground)
        #else
        Color(nsColor: .windowBackgroundColor)
        #endif
    }

    /// The page behind grouped rows.
    static var groupedPage: Color {
        #if canImport(UIKit)
        Color(uiColor: .systemGroupedBackground)
        #else
        Color(nsColor: .underPageBackgroundColor)
        #endif
    }
}
