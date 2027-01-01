import Foundation
import PinkhaCore
import Testing

/// What the Mac's folded sidebar leaves behind (#790).
@MainActor
@Suite(.serialized)
struct FoldedSidebarTests {
    private let key = "pinkha.settings.hidesFoldedSidebar"

    @Test func the_strip_of_icons_is_the_default() {
        UserDefaults.standard.removeObject(forKey: key)
        #expect(!AppSettings().hidesFoldedSidebar)
    }

    @Test func the_choice_survives_a_relaunch_and_a_reset_forgets_it() {
        UserDefaults.standard.removeObject(forKey: key)
        AppSettings().hidesFoldedSidebar = true
        let relaunched = AppSettings()
        #expect(relaunched.hidesFoldedSidebar)

        relaunched.resetToDefaults()
        #expect(!relaunched.hidesFoldedSidebar)
    }
}
