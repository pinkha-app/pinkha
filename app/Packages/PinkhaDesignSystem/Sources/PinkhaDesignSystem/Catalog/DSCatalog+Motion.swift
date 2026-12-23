import SwiftUI

struct DSCatalogMotionSection: View {
    @State private var animateFast = false
    @State private var animateDefault = false
    @State private var animateEmphasized = false
    @State private var animateSmooth = false
    @State private var animateSettle = false
    @State private var animateUnfold = false
    @State private var animateCloseRanks = false
    @State private var animatePage = false
    @State private var animateGlide = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                Text("Tap a swatch to preview its animation.")
                    .font(.pinkhaCallout)
                    .foregroundStyle(Color.pinkhaLabelSecondary)

                motionRow("PinkhaMotion.fast", $animateFast, motion: PinkhaMotion.fast)
                motionRow("PinkhaMotion.default", $animateDefault, motion: PinkhaMotion.default)
                motionRow("PinkhaMotion.emphasized", $animateEmphasized, motion: PinkhaMotion.emphasized)
                motionRow("PinkhaMotion.smooth", $animateSmooth, motion: PinkhaMotion.smooth)
                motionRow("PinkhaMotion.settle", $animateSettle, motion: PinkhaMotion.settle)
                motionRow("PinkhaMotion.unfold", $animateUnfold, motion: PinkhaMotion.unfold)
                motionRow("PinkhaMotion.closeRanks", $animateCloseRanks, motion: PinkhaMotion.closeRanks)
                motionRow("PinkhaMotion.page", $animatePage, motion: PinkhaMotion.page)
                motionRow("PinkhaMotion.glide", $animateGlide, motion: PinkhaMotion.glide)
            }
            .padding()
        }
        .navigationTitle("Motion")
    }

    private func motionRow(_ name: String, _ trigger: Binding<Bool>, motion: Animation) -> some View {
        HStack(spacing: 16) {
            Circle()
                .fill(Color.accentColor)
                .frame(width: 32, height: 32)
                .offset(x: trigger.wrappedValue ? 160 : 0)
                .animation(motion, value: trigger.wrappedValue)
            Spacer()
            Button(name) {
                trigger.wrappedValue.toggle()
            }
            .buttonStyle(.plain)
            .font(.pinkhaCodeInline)
            .foregroundStyle(Color.accentColor)
        }
        .padding(.vertical, 8)
    }
}
