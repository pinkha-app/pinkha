import SwiftUI
import PinkhaCore
import PinkhaDesignSystem

/// Presents the ONT Bible app to a reader who touched a verse's source
/// without having it: install it, or read the passage on the site.
struct OntBibleCard: View {
    /// The passage on the ONT site.
    let passage: URL

    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    var body: some View {
        ScrollView {
            VStack(spacing: 16) {
                Image("OntBibleAppIcon")
                    .resizable()
                    .frame(width: 96, height: 96)
                    .clipShape(.rect(cornerRadius: 22, style: .continuous))
                    .accessibilityHidden(true)
                Text(verbatim: "La Bible ONT")
                    .font(.pinkha(.title2).bold())
                    .accessibilityAddTraits(.isHeader)
                Text("Read the whole chapter in its app, with its comments and its lexicon.")
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
                VStack(spacing: 10) {
                    choice("View in the App Store", opens: OntBible.appStorePage)
                    choice("Read on ontbible.com", opens: passage)
                }
                .buttonStyle(.bordered)
                .tint(.primary)
                .controlSize(.large)
                .padding(.top, 8)
            }
            .font(.pinkha(.body))
            .padding(24)
        }
        .scrollBounceBehavior(.basedOnSize)
        .pinkhaPaper()
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
    }

    private func choice(_ title: LocalizedStringKey, opens url: URL) -> some View {
        Button {
            dismiss()
            openURL(url)
        } label: {
            Text(title).frame(maxWidth: .infinity)
        }
    }
}
