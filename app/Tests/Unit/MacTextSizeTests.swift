import Testing
import SwiftUI
import UIKit
@testable import PinkhaCore

@Suite("MacTextSize — the Mac's own text size, untouched elsewhere")
@MainActor
struct MacTextSizeTests {

    private func freshDefaults() -> UserDefaults {
        let name = "MacTextSizeTests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: name)!
        defaults.removePersistentDomain(forName: name)
        return defaults
    }

    // The tests run on an iPhone simulator: the app's fonts must be the
    // system's own values there, not equivalents.
    @Test func iPhoneAndIPadKeepTheSystemStyles() {
        #expect(UIDevice.current.userInterfaceIdiom != .mac)
        #expect(Font.pinkha(.body) == .body)
        #expect(Font.pinkha(.caption) == .caption)
        #expect(Font.pinkha(.largeTitle) == .largeTitle)
        #expect(Font.pinkha(.headline) == .headline)
        #expect(UIFont.pinkhaPreferred(forTextStyle: .body) == .preferredFont(forTextStyle: .body))
        #expect(UIFont.pinkhaPreferred(forTextStyle: .footnote) == .preferredFont(forTextStyle: .footnote))
    }

    @Test func theDefaultBodyIsWellAboveTheMacs13Points() {
        let size = MacTextSize(defaults: freshDefaults(), arguments: [])
        #expect(size.body == 18)
        #expect(size.isDefault)
    }

    @Test func nothingIsDrawnUnder14Points() {
        for body in MacTextSize.bodySizes {
            for style in [Font.TextStyle.caption2, .caption, .footnote, .subheadline] {
                #expect(MacTextSize.pointSize(for: style, body: body) >= 14)
            }
        }
    }

    @Test func stylesKeepTheirRatioToTheBody() {
        #expect(MacTextSize.pointSize(for: .body, body: 17) == 17)
        #expect(MacTextSize.pointSize(for: .largeTitle, body: 17) == 34)
        #expect(MacTextSize.pointSize(for: .title, body: 22) > MacTextSize.pointSize(for: .title, body: 18))
    }

    @Test func growShrinkAndResetStepThroughTheSizes() {
        let size = MacTextSize(defaults: freshDefaults(), arguments: [])
        size.grow()
        #expect(size.body == 20)
        size.shrink(); size.shrink()
        #expect(size.body == 17)
        size.reset()
        #expect(size.body == 18)
        while size.canShrink { size.shrink() }
        #expect(size.body == MacTextSize.bodySizes.first)
        size.shrink()
        #expect(size.body == MacTextSize.bodySizes.first)
    }

    @Test func theChoiceSurvivesARelaunch() {
        let defaults = freshDefaults()
        MacTextSize(defaults: defaults, arguments: []).grow()
        #expect(MacTextSize(defaults: defaults, arguments: []).body == 20)
    }

    @Test func aLaunchArgumentDoesNotOverwriteTheChoice() {
        let defaults = freshDefaults()
        let size = MacTextSize(defaults: defaults, arguments: ["--mac-text-size", "25"])
        #expect(size.body == 25)
        size.grow()
        #expect(MacTextSize(defaults: defaults, arguments: []).body == 18)
    }

    @Test func aStoredValueOutsideTheScaleFallsBackToTheDefault() {
        let defaults = freshDefaults()
        defaults.set(3.0, forKey: MacTextSize.defaultsKey)
        #expect(MacTextSize(defaults: defaults, arguments: []).body == 18)
    }
}
