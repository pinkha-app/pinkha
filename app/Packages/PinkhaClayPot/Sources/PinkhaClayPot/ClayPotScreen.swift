#if canImport(UIKit)
import SwiftUI

/// The pot, whole screen, for a navigation link: it brings its title and not
/// its navigation stack.
public struct ClayPotScreen: View {
    public init() {}

    public var body: some View {
        ClayPotView()
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            // Brought closer, the pot runs under the bars and is not cut at them.
            .ignoresSafeArea()
            .overlay(alignment: .bottom) {
                Text("Turn it with a finger, pinch to come closer, double-tap to put it back.")
                    .font(.callout)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 20)
                    .padding(.vertical, 12)
                    .glassEffect(in: .rect(cornerRadius: 22))
                    .frame(maxWidth: 440)
                    .padding(.horizontal, 20)
                    .padding(.bottom, 12)
                    .allowsHitTesting(false)
                    // Larger, the sentence would hide the pot.
                    .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            }
            .background(Color(uiColor: .systemBackground).ignoresSafeArea())
            .navigationTitle("The clay pot")
            .navigationBarTitleDisplayMode(.inline)
    }
}
#endif
