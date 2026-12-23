import SwiftUI

/// Lets the keyboard take room only while there is a keyboard.
///
/// SwiftUI keeps its own idea of the keyboard's safe area, and it can
/// outlive the keyboard: the page then stays short, and the undo pill and
/// the edit button float mid-screen over an empty band (issue #530). UIKit
/// has it right — `keyboardWillHide` arrives, which is what brings those
/// buttons back — only SwiftUI's inset is stale. Apple knows the defect
/// under several triggers (FB20749624, FB24706384,
/// https://developer.apple.com/forums/thread/804413).
///
/// In the author's screenshot the stale inset is 488 pt: the keyboard with
/// its accessory (408) plus the accessory once more (80). UIKit does report
/// that frame, for an instant, whenever editing moves from one block to
/// another, since each block brings its own accessory.
///
/// So the region is ignored outright whenever no keyboard is up, and a stale
/// value has nothing left to push. It must sit outside everything that is
/// laid out against the bottom edge.
struct KeyboardRegionGate: ViewModifier {
    let keyboardVisible: Bool

    func body(content: Content) -> some View {
        content.ignoresSafeArea(keyboardVisible ? [] : .keyboard, edges: .bottom)
    }
}
