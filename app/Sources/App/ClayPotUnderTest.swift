#if DEBUG
import PinkhaClayPot
import SwiftUI

/// Opens the clay pot at launch, in a sheet as Settings is, for the UI tests.
struct ClayPotUnderTest: ViewModifier {
    @State private var isShown = false

    func body(content: Content) -> some View {
        content
            .task { isShown = ProcessInfo.processInfo.arguments.contains("--ui-test-clay-pot") }
            .sheet(isPresented: $isShown) {
                NavigationStack { ClayPotScreen() }
            }
    }
}
#endif
