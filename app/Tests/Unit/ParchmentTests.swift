import PinkhaCore
import PinkhaDesignSystem
import SwiftUI
import Testing
import UIKit

@Suite("Parchment")
struct ParchmentTests {
    private func rgb(_ color: UIColor, parchment: Bool, style: UIUserInterfaceStyle = .light) -> [Int] {
        let traits = UITraitCollection {
            $0[ParchmentTrait.self] = parchment
            $0.userInterfaceStyle = style
        }
        var (r, g, b): (CGFloat, CGFloat, CGFloat) = (0, 0, 0)
        color.resolvedColor(with: traits).getRed(&r, green: &g, blue: &b, alpha: nil)
        return [r, g, b].map { Int(($0 * 255).rounded()) }
    }

    @Test func surfacesTakeThePaper() {
        #expect(rgb(.pinkhaGroupedPage, parchment: true) == [250, 245, 235])
        #expect(rgb(.pinkhaPage, parchment: true) == [250, 245, 235])
        #expect(rgb(.pinkhaRow, parchment: true) == [255, 252, 246])
        #expect(rgb(UIColor(Color.pinkhaSurface), parchment: true) == [250, 245, 235])
    }

    @Test func otherAppearancesKeepTheSystemsColours() {
        #expect(rgb(.pinkhaPage, parchment: false) == rgb(.systemBackground, parchment: false))
        #expect(rgb(.pinkhaRow, parchment: false)
                == rgb(.secondarySystemGroupedBackground, parchment: false))
    }

    /// A leaf with a dark theme opened from a parchment library.
    @Test func aDarkPageStaysDark() {
        #expect(rgb(.pinkhaPage, parchment: true, style: .dark)
                == rgb(.systemBackground, parchment: true, style: .dark))
    }

    /// An empty screen is not a list: it has to lay the paper itself.
    @Test @MainActor func anEmptyScreenLiesOnThePaper() throws {
        func corner(parchment: Bool) throws -> [Int] {
            let screen = Text("Nothing here").pinkhaPaper()
                .frame(width: 60, height: 60)
                .environment(\.isParchment, parchment)
            let renderer = ImageRenderer(content: screen)
            let image = try #require(renderer.cgImage)
            var pixel = [UInt8](repeating: 0, count: 4)
            let context = try #require(CGContext(
                data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
            context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
            return pixel.map(Int.init)
        }
        #expect(try corner(parchment: true) == [250, 245, 235, 255])
        #expect(try corner(parchment: false)[3] == 0)
    }

    @Test @MainActor func theAccentIsParchmentsOwnAndTheChosenOneComesBack() {
        let settings = AppSettings()
        let before = settings.appearance
        defer { settings.appearance = before }
        settings.appearance = .parchment
        let accent = UIColor(settings.accentColor)
        let verse = UIColor(settings.verseAccentColor)
        #expect(rgb(accent, parchment: true) == [66, 27, 38])
        #expect(rgb(verse, parchment: true) == [166, 135, 79])
        #expect(rgb(accent, parchment: true, style: .dark) == [205, 190, 131])
        #expect(rgb(verse, parchment: true, style: .dark) == [205, 190, 131])
        settings.appearance = .light
        #expect(settings.accentColor == settings.accentChoice.color)
        #expect(settings.verseAccentColor == settings.accentChoice.color)
    }

    @Test @MainActor func aLeafFollowsTheAppUnlessItHasItsTheme() {
        let settings = AppSettings()
        let before = settings.appearance
        defer { settings.appearance = before }
        settings.appearance = .parchment
        #expect(settings.paper(of: .original, darkVariant: false) == Parchment.page)
        #expect(settings.ink(of: .original, darkVariant: false) == Parchment.ink)
        #expect(settings.paper(of: .original, darkVariant: true) == nil)
        #expect(settings.paper(of: .calme, darkVariant: false)
                == AppSettings.Theme.calme.backgroundColor)
        settings.appearance = .light
        #expect(settings.paper(of: .original, darkVariant: false) == nil)
    }
}
