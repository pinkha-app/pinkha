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
}
