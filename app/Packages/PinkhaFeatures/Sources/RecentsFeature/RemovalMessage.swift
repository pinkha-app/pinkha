import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI

extension BriefMessage {
    /// Says what left the Desk, and offers to put it back.
    static func removed(
        _ removal: RecentsRemovalFfi, from recents: RecentsModel, settling: Animation?
    ) -> BriefMessage {
        let text = if let group = removal.deletedGroup {
            String(localized: "Group “\(group)” deleted")
        } else {
            String(localized: "\(Int(removal.closedCards)) leaves taken off the Desk")
        }
        return BriefMessage(text, systemImage: removal.deletedGroup == nil ? "xmark.square" : "trash") {
            withAnimation(settling) { recents.reopen(removal) }
        }
    }

    /// Says where cards went, and offers to send them back.
    static func moved(
        _ relocation: RecentsRelocationFfi, in recents: RecentsModel, settling: Animation?
    ) -> BriefMessage? {
        guard let group = recents.groups.first(where: { $0.id == relocation.groupId }) else { return nil }
        let text = String(localized: "\(Int(relocation.movedCards)) leaves moved to “\(group.title)”")
        return BriefMessage(text, systemImage: "arrow.right.square") {
            withAnimation(settling) { recents.sendBack(relocation) }
        }
    }
}
