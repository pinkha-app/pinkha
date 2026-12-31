import PinkhaCore
import SwiftUI
import Testing

@Suite("The hand of the floating buttons")
struct HandednessTests {
    @Test("right stays on the right of the screen in either direction of reading")
    func edges() {
        #expect(Handedness.right.edge(in: .leftToRight) == .trailing)
        #expect(Handedness.left.edge(in: .leftToRight) == .leading)
        #expect(Handedness.right.edge(in: .rightToLeft) == .leading)
        #expect(Handedness.left.edge(in: .rightToLeft) == .trailing)
    }
}
