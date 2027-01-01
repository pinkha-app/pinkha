import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI

/// Going from group to group, and making one by pulling past the last.
extension RecentsView {
    var currentRank: Int {
        recents.groups.firstIndex { $0.id == recents.current.id } ?? 0
    }

    func adoptTheLandedGroup() {
        let groups = recents.groups
        guard groups.indices.contains(pager.heading), groups[pager.heading].id != recents.current.id else { return }
        recents.select(group: groups[pager.heading].id)
    }

    func pageSwipe(across width: CGFloat) -> GroupSwipe {
        GroupSwipe(
            canBegin: { dragging == nil && !isRenamingGroup && !isCreatingGroup && !isSearching },
            onBegin: {
                pager.beginPageSwipe()
                reach.swipeOrigin = pager.position
            },
            onChange: { translation in pager.move(to: swiped(translation, across: width)) },
            onEnd: { translation, velocity in
                pager.move(to: swiped(translation, across: width))
                release(velocity: Double(velocity / max(width, 1)))
            })
    }

    private func swiped(_ translation: CGFloat, across width: CGFloat) -> Double {
        GroupPaging.resisted(
            reach.swipeOrigin + Double(translation / max(width, 1)), last: recents.groups.count - 1,
            canCreate: selection == nil)
    }

    func release(velocity: Double) {
        let count = recents.groups.count
        let landing = GroupPaging.landing(
            heading: pager.heading, position: pager.position, velocity: velocity, count: count,
            isAttracted: pager.isAttracted, canCreate: selection == nil)
        if landing == count {
            isCreatingGroup = true
            pager.settle(on: landing, velocity: velocity, duration: 0.6) { isCreatedNameFocused = true }
        } else {
            pager.settle(on: landing, velocity: velocity)
        }
        pager.endPageSwipe()
    }

    /// The group is made exactly where its card is. Without a name, it takes
    /// the one that was read there.
    func createPulledGroup() {
        let typed = createdGroupName.trimmingCharacters(in: .whitespacesAndNewlines)
        recents.addGroup(named: typed.isEmpty ? NewGroupReveal.defaultName : typed)
        // In the same frame: the new group is the last, no longer « past » it.
        pager.lastGroup = recents.groups.count - 1
        endCreatingGroup()
    }

    func cancelPulledGroup() {
        pager.settle(on: currentRank)
        endCreatingGroup()
    }

    private func endCreatingGroup() {
        isCreatedNameFocused = false
        createdGroupName = ""
        withAnimation(settling) { isCreatingGroup = false }
    }
}
