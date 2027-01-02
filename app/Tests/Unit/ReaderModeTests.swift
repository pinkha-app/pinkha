import Testing
@testable import LeafFeature
import Foundation
@testable import PinkhaCore

// Unit tests for the reader-mode controller and its settings. The
// `MultiFingerLongPress` UIView bridge is not unit-tested here — it
// needs a real touch session, which lands in a future UI test.

@MainActor
@Suite("ReaderMode — controller state")
struct ReaderModeTests {

    @Test func defaults_to_inactive() {
        let r = ReaderMode()
        #expect(r.isActive == false)
    }

    @Test func toggle_flips_state() {
        let r = ReaderMode()
        r.toggle()
        #expect(r.isActive == true)
        r.toggle()
        #expect(r.isActive == false)
    }

    @Test func exit_flips_when_active() {
        let r = ReaderMode()
        r.toggle()
        r.exit()
        #expect(r.isActive == false)
    }

    @Test func exit_noops_when_already_inactive() {
        let r = ReaderMode()
        // Should not throw, should not flip to true.
        r.exit()
        #expect(r.isActive == false)
    }

    // MARK: - #532 : full text that comes and goes with a locked leaf.

    @Test func automatic_full_text_leaves_with_its_leaf() {
        let r = ReaderMode()
        r.activateAutomatically(for: "a") {}
        #expect(r.isActive)
        r.leafLeft("a")
        #expect(!r.isActive)
        #expect(r.automaticLeafId == nil)
    }

    /// SwiftUI announces the leaf that arrives before the one that leaves.
    @Test func the_leaf_that_took_over_keeps_full_text() {
        let r = ReaderMode()
        r.activateAutomatically(for: "a") {}
        r.activateAutomatically(for: "b") {}
        r.leafLeft("a")
        #expect(r.isActive)
        r.leafLeft("b")
        #expect(!r.isActive)
    }

    @Test func an_unlocked_leaf_brings_the_chrome_back() {
        let r = ReaderMode()
        r.activateAutomatically(for: "a") {}
        r.unlockedLeafArrived()
        #expect(!r.isActive)
    }

    @Test func reader_mode_the_user_chose_stays_theirs() {
        let r = ReaderMode()
        r.toggle()
        r.activateAutomatically(for: "a") {}
        r.leafLeft("a")
        r.unlockedLeafArrived()
        #expect(r.isActive)
    }

    @Test func leaving_full_text_by_hand_forgets_the_leaf() {
        let r = ReaderMode()
        r.activateAutomatically(for: "a") {}
        r.exit()
        #expect(!r.isActive)
        r.toggle()
        r.leafLeft("a")
        #expect(r.isActive)
    }

    // MARK: - #568 : full text that came with a lock leaves with it.

    @Test(arguments: [true, false])
    func turning_off_automatic_full_text_unlocks_its_leaf_once(byPress: Bool) {
        let r = ReaderMode()
        var unlocked = 0
        r.activateAutomatically(for: "a") { unlocked += 1 }
        if byPress { r.toggle() } else { r.exit() }
        #expect(!r.isActive)
        #expect(r.automaticLeafId == nil)
        r.exit()
        #expect(unlocked == 1)
    }

    @Test func turning_off_full_text_the_user_chose_unlocks_nothing() {
        let r = ReaderMode()
        var unlocked = 0
        r.toggle()
        r.activateAutomatically(for: "a") { unlocked += 1 }
        r.exit()
        #expect(!r.isActive)
        #expect(unlocked == 0)
    }

    @Test func leaving_the_leaf_unlocks_nothing() {
        let r = ReaderMode()
        var unlocked = 0
        r.activateAutomatically(for: "a") { unlocked += 1 }
        r.leafLeft("a")
        r.activateAutomatically(for: "a") { unlocked += 1 }
        r.unlockedLeafArrived()
        #expect(!r.isActive)
        #expect(unlocked == 0)
    }

    /// Between two locked pages, before the second asks for full text.
    @Test func after_a_page_turn_only_the_page_on_screen_unlocks() {
        let r = ReaderMode()
        var unlocked: [String] = []
        r.activateAutomatically(for: "a") { unlocked.append("a") }
        r.lockedLeafArrived("b") { unlocked.append("b") }
        r.leafLeft("a")
        #expect(r.isActive)
        r.exit()
        #expect(unlocked == ["b"])
    }

    @Test func a_locked_leaf_that_arrives_alone_waits_its_turn() {
        let r = ReaderMode()
        r.lockedLeafArrived("a") {}
        #expect(!r.isActive)
        #expect(r.automaticLeafId == nil)
    }
}

@MainActor
@Suite("AppSettings — reader mode defaults & persistence")
struct AppSettingsReaderTests {

    /// Clears the reader-mode + accessory keys so each test starts
    /// from a clean UserDefaults — otherwise a previous test run's
    /// value leaks in.
    private func clearReaderKeys() {
        let keys = [
            "pinkha.settings.readerLongPressEnabled",
            "pinkha.settings.readerLongPressFingerCount",
            "pinkha.settings.readerHidesStatusBar",
            "pinkha.settings.locksLeafWhileReading",
            "pinkha.settings.locksLeafOnLeaving",
            "pinkha.settings.readsLockedLeavesInFullText",
            "pinkha.settings.doubleTapOpensEveryLock",
        ]
        for key in keys {
            UserDefaults.standard.removeObject(forKey: key)
        }
    }

    @Test func default_long_press_is_enabled() {
        clearReaderKeys()
        let s = AppSettings()
        #expect(s.readerLongPressEnabled == true)
    }

    @Test func default_finger_count_is_two() {
        clearReaderKeys()
        let s = AppSettings()
        #expect(s.readerLongPressFingerCount == 2)
    }

    @Test func default_status_bar_stays_visible() {
        clearReaderKeys()
        let s = AppSettings()
        #expect(s.readerHidesStatusBar == false)
    }

    @Test func finger_count_clamps_to_2_or_3() {
        clearReaderKeys()
        // The UI tests launch the same app with the same stored settings.
        defer { clearReaderKeys() }
        let s = AppSettings()
        s.readerLongPressFingerCount = 1
        #expect(s.readerLongPressFingerCount == 2) // clamped up
        s.readerLongPressFingerCount = 5
        #expect(s.readerLongPressFingerCount == 3) // clamped down
        s.readerLongPressFingerCount = 3
        #expect(s.readerLongPressFingerCount == 3) // accepted as-is
    }

    @Test func reset_to_defaults_restores_reader_settings() {
        clearReaderKeys()
        let s = AppSettings()
        s.readerLongPressEnabled = false
        s.readerLongPressFingerCount = 3
        s.readerHidesStatusBar = true
        s.resetToDefaults()
        #expect(s.readerLongPressEnabled == true)
        #expect(s.readerLongPressFingerCount == 2)
        #expect(s.readerHidesStatusBar == false)
    }

    // MARK: - #649 : lock while reading.

    @Test func lock_while_reading_is_off_by_default() {
        clearReaderKeys()
        let s = AppSettings()
        #expect(s.locksLeafWhileReading == false)
    }

    @Test func lock_while_reading_round_trips() {
        clearReaderKeys()
        let s = AppSettings()
        s.locksLeafWhileReading = true
        let s2 = AppSettings()
        #expect(s2.locksLeafWhileReading == true)
    }

    @Test func reset_to_defaults_turns_lock_while_reading_off() {
        clearReaderKeys()
        let s = AppSettings()
        s.locksLeafWhileReading = true
        s.resetToDefaults()
        #expect(s.locksLeafWhileReading == false)
    }

    // MARK: - #532 : locked leaves.

    @Test func locked_leaf_settings_are_off_by_default() {
        clearReaderKeys()
        let s = AppSettings()
        #expect(!s.locksLeafOnLeaving)
        #expect(!s.readsLockedLeavesInFullText)
        #expect(!s.doubleTapOpensEveryLock)
    }

    @Test func locked_leaf_settings_round_trip_and_reset() {
        clearReaderKeys()
        defer { clearReaderKeys() }
        let s = AppSettings()
        s.locksLeafOnLeaving = true
        s.readsLockedLeavesInFullText = true
        s.doubleTapOpensEveryLock = true
        let reopened = AppSettings()
        #expect(reopened.locksLeafOnLeaving)
        #expect(reopened.readsLockedLeavesInFullText)
        #expect(reopened.doubleTapOpensEveryLock)
        reopened.resetToDefaults()
        #expect(!reopened.locksLeafOnLeaving)
        #expect(!reopened.readsLockedLeavesInFullText)
        #expect(!reopened.doubleTapOpensEveryLock)
    }
}

@Suite("Full text — the bottom of a leaf on one clock")
struct ReaderChromeMotionTests {
    private let instants = stride(from: 0.0, through: 1.0, by: 0.01).map { CGFloat($0) }

    @Test func fullTextHasNoBarsAndTheControlsHaveAll() {
        #expect(ReaderChromeMotion.barsShare(at: 0) == 0)
        #expect(ReaderChromeMotion.blurShare(at: 0) == 0)
        #expect(ReaderChromeMotion.barsShare(at: 1) == 1)
        #expect(ReaderChromeMotion.blurShare(at: 1) == 1)
    }

    /// A bar that shows brings its whole blur at once: what is not yet up
    /// by then jumps.
    @Test func theBlurIsUpBeforeAnyBarShows() {
        for instant in instants where ReaderChromeMotion.barsShare(at: instant) > 0 {
            #expect(ReaderChromeMotion.blurShare(at: instant) == 1)
        }
    }

    @Test func nothingGoesBackOnItsWay() {
        for (before, after) in zip(instants, instants.dropFirst()) {
            #expect(ReaderChromeMotion.barsShare(at: before) <= ReaderChromeMotion.barsShare(at: after))
            #expect(ReaderChromeMotion.blurShare(at: before) <= ReaderChromeMotion.blurShare(at: after))
        }
    }

    /// A spring may read a hair outside its two ends.
    @Test func outsideTheEndsStaysAtTheEnds() {
        #expect(ReaderChromeMotion.barsShare(at: -0.01) == 0)
        #expect(ReaderChromeMotion.barsShare(at: 1.01) == 1)
        #expect(ReaderChromeMotion.blurShare(at: -0.01) == 0)
    }
}
