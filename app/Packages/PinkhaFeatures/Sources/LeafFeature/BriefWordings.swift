import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI

/// Every word said after an action (#824), in one place.
extension BriefMessage {
    public static var copied: BriefMessage {
        BriefMessage(String(localized: "brief.copied", defaultValue: "Copied"), systemImage: "doc.on.doc")
    }

    public static var restored: BriefMessage {
        BriefMessage(
            String(localized: "brief.restored", defaultValue: "Restored"), systemImage: "arrow.uturn.backward")
    }

    /// Into a book, or into a group of the Desk.
    public static func added(to name: String) -> BriefMessage {
        BriefMessage(String(localized: "Added to “\(name)”"), systemImage: "checkmark")
    }

    public static func composted(undo: @escaping @MainActor () -> Void) -> BriefMessage {
        BriefMessage(String(localized: "In the compost"), systemImage: "trash", undo: undo)
    }

    /// `shelf` is `nil` for the Library.
    public static func moved(toShelf shelf: String?, undo: @escaping @MainActor () -> Void) -> BriefMessage {
        let text =
            if let shelf {
                String(localized: "Moved to “\(shelf)”")
            } else {
                String(localized: "Moved to the Library")
            }
        return BriefMessage(text, systemImage: "arrow.uturn.right", undo: undo)
    }

    /// Says what left the Desk, and offers to put it back.
    @MainActor
    public static func removed(
        _ removal: RecentsRemovalFfi, from recents: RecentsModel, settling: Animation?
    ) -> BriefMessage {
        let text =
            if let group = removal.deletedGroup {
                String(localized: "Group “\(group)” deleted")
            } else {
                String(localized: "\(Int(removal.closedCards)) leaves taken off the Desk")
            }
        return BriefMessage(text, systemImage: removal.deletedGroup == nil ? "xmark.square" : "trash") {
            withAnimation(settling) { recents.reopen(removal) }
        }
    }

    /// Says which group cards went to, and offers to send them back.
    @MainActor
    public static func moved(
        _ relocation: RecentsRelocationFfi, in recents: RecentsModel, settling: Animation?
    ) -> BriefMessage? {
        guard let group = recents.groups.first(where: { $0.id == relocation.groupId }) else { return nil }
        let text = String(localized: "\(Int(relocation.movedCards)) leaves moved to “\(group.title)”")
        return BriefMessage(text, systemImage: "arrow.right.square") {
            withAnimation(settling) { recents.sendBack(relocation) }
        }
    }
}
