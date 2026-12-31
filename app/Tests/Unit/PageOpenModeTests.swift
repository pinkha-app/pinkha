import Foundation
import PinkhaCore
import Testing

/// How the Mac opens a leaf (#703).
@MainActor
@Suite(.serialized)
struct PageOpenModeTests {
    private let key = "pinkha.settings.pageOpenMode"

    @Test func side_peek_is_the_default() {
        UserDefaults.standard.removeObject(forKey: key)
        #expect(AppSettings().pageOpenMode == .side)
    }

    @Test func the_choice_survives_a_relaunch_and_a_reset_forgets_it() {
        UserDefaults.standard.removeObject(forKey: key)
        AppSettings().pageOpenMode = .center
        let relaunched = AppSettings()
        #expect(relaunched.pageOpenMode == .center)

        relaunched.resetToDefaults()
        #expect(relaunched.pageOpenMode == .side)
    }
}
