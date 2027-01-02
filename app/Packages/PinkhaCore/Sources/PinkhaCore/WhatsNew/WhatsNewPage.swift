import SwiftUI

/// What an update brings: a symbol, a few words, a sentence. Shown once over
/// the app after the update, with « Continue », and kept in Settings.
public struct WhatsNewPage: View {
    private let update: AppUpdate
    private let onContinue: (() -> Void)?

    @Environment(\.dynamicTypeSize) private var textSize
    @ScaledMetric(relativeTo: .title2) private var symbolWidth = 36

    private let readableWidth: CGFloat = 560

    public init(update: AppUpdate, onContinue: (() -> Void)? = nil) {
        self.update = update
        self.onContinue = onContinue
    }

    public var body: some View {
        VStack(spacing: 0) {
            if let onContinue {
                highlights.mask(fadingBottom)
                continueButton(onContinue)
            } else {
                highlights
            }
        }
        .tint(.primary)
    }

    private var highlights: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                if onContinue != nil { title }
                ForEach(update.highlights) { row($0) }
                archiveLink
            }
            .padding(.horizontal, 28)
            .padding(.vertical, 24)
            .frame(maxWidth: readableWidth, alignment: .leading)
            .frame(maxWidth: .infinity)
        }
    }

    /// The text goes out before the button instead of passing under it.
    private var fadingBottom: some View {
        VStack(spacing: 0) {
            Color.black
            LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom).frame(height: 28)
        }
        .ignoresSafeArea()
    }

    private var title: some View {
        Text("What’s new in Pinkha")
            .font(.pinkha(.largeTitle).bold())
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityAddTraits(.isHeader)
            .padding(.top, 20)
    }

    private func row(_ highlight: AppUpdate.Highlight) -> some View {
        // Beside a very large text, the symbol would leave too narrow a column.
        let layout = textSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
            : AnyLayout(HStackLayout(alignment: .top, spacing: 18))
        return layout {
            Image(systemName: highlight.symbol)
                .font(.pinkha(.title2))
                .frame(width: symbolWidth)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: highlight.title()).font(.pinkha(.headline))
                Text(verbatim: highlight.text()).font(.pinkha(.body)).foregroundStyle(.primary.opacity(0.8))
            }
            .fixedSize(horizontal: false, vertical: true)
        }
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private var archiveLink: some View {
        if let archive = AppUpdate.archive() {
            Link(destination: archive) {
                Label("All updates", systemImage: "arrow.up.forward")
                    .font(.pinkha(.body))
                    .frame(minHeight: 44)
                    .contentShape(.rect)
            }
            .accessibilityIdentifier("whats-new-archive")
        }
    }

    private func continueButton(_ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text("Continue")
                .font(.pinkha(.headline))
                .foregroundStyle(.background)
                .padding(.vertical, 14)
                .frame(maxWidth: readableWidth)
                .background(.primary, in: .capsule)
                .contentShape(.capsule)
        }
        .buttonStyle(.pinkhaRowPress)
        .keyboardShortcut(.defaultAction)
        .padding(.horizontal, 28)
        .padding(.bottom, 12)
        .accessibilityIdentifier("whats-new-continue")
    }
}
