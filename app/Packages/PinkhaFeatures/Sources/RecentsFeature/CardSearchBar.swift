import PinkhaDesignSystem
import SwiftUI
import PinkhaCore

/// The field that takes the group bar's place, on the keyboard.
struct CardSearchBar: View {
    @Binding var query: String
    var isFocused: FocusState<Bool>.Binding
    let close: () -> Void

    private var spacing = PinkhaSpacing()

    init(query: Binding<String>, isFocused: FocusState<Bool>.Binding, close: @escaping () -> Void) {
        _query = query
        self.isFocused = isFocused
        self.close = close
    }

    var body: some View {
        HStack(spacing: spacing.s) {
            HStack(spacing: spacing.s) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary).accessibilityHidden(true)
                TextField("Search the leaves", text: $query)
                    .focused(isFocused)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.search)
                    .accessibilityIdentifier("tab-search-field")
                if !query.isEmpty {
                    Button { query = "" } label: {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(.secondary)
                            .frame(width: 32, height: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.pinkhaPress)
                    .accessibilityLabel(Text("Clear"))
                }
            }
            .font(.pinkha(.body))
            .padding(.horizontal, spacing.l)
            .frame(height: GroupSwitcherMetrics.buttonDiameter)
            .pinkhaGlassCapsule(in: Capsule())

            RoundGlassButton(
                "Cancel", systemImage: "xmark", diameter: GroupSwitcherMetrics.buttonDiameter, action: close)
            .font(.pinkha(.title3).weight(.semibold))
            .accessibilityIdentifier("tab-search-close")
        }
        .padding(.horizontal, spacing.l)
        .padding(.bottom, spacing.s)
        // Asked for before the field exists, the focus is sometimes lost.
        .onAppear { isFocused.wrappedValue = true }
    }
}
