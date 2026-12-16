import SwiftUI
import PinkhaCore

// ── Recent emoji persistence ──────────────────────────────────────────────────

public let recentEmojisKey = "leaf.icon.recentEmojis"

/// Loads the list of recently used emojis from UserDefaults.
public func loadRecentEmojis() -> [String] {
    UserDefaults.standard.stringArray(forKey: recentEmojisKey) ?? []
}

/// Prepends `icon` (an emoji or `sf:<symbol>`) to the recents list (capped
/// at 12), persists it, and returns the new list.
@discardableResult
public func saveRecentEmoji(_ emoji: String) -> [String] {
    let existing = UserDefaults.standard.stringArray(forKey: recentEmojisKey) ?? []
    let list = Array(([emoji] + existing.filter { $0 != emoji }).prefix(12))
    UserDefaults.standard.set(list, forKey: recentEmojisKey)
    return list
}

// ── Icon picker ───────────────────────────────────────────────────────────────

/// Picks an icon — every emoji the system draws, or an SF Symbol — for a
/// leaf, a book, a shelf or a callout. Returns the emoji itself, or
/// `sf:<symbol name>` (`IconCatalog`). The name is kept for its five callers.
public struct EmojiPickerSheet: View {
    public init(selection: String?, recents: [String], onSelect: @escaping (String) -> Void) {
        self.selection = selection; self.recents = recents; self.onSelect = onSelect
    }
    let selection: String?
    let recents: [String]
    let onSelect: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(AppSettings.self) private var settings
    @State private var kind: Kind = .emoji
    @State private var query = ""
    @State private var input = ""
    @State private var inputOpen = false

    enum Kind: Hashable { case emoji, symbols }

    public var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 24, pinnedViews: []) {
                    Picker("Kind", selection: $kind) {
                        Text("Emoji").tag(Kind.emoji)
                        Text("Symbols").tag(Kind.symbols)
                    }
                    .pickerStyle(.segmented)

                    if inputOpen && kind == .emoji { customInput }

                    if query.isEmpty && !recents.isEmpty {
                        section(title: "Recents", items: recents)
                    }
                    let sections = IconCatalog.filter(kind == .emoji ? IconCatalog.emoji : IconCatalog.symbols,
                                                      query: query)
                    if sections.isEmpty {
                        ContentUnavailableView.search(text: query)
                    }
                    ForEach(sections) { section in
                        self.section(title: LocalizedStringKey(section.key),
                                     items: section.items.map(\.value))
                    }
                }
                .padding(20)
            }
            .scrollDismissesKeyboard(.interactively)
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always),
                        prompt: kind == .emoji ? "Search emoji" : "Search symbols")
            .autocorrectionDisabled()
            .navigationTitle("Icon")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button { dismiss() } label: { Image(systemName: "xmark") }
                        .tint(.primary)
                        .accessibilityLabel("Cancel")
                }
                ToolbarItem(placement: .primaryAction) {
                    Button {
                        withAnimation(.easeInOut(duration: 0.18)) {
                            kind = .emoji
                            inputOpen.toggle()
                        }
                    } label: {
                        Image(systemName: "keyboard")
                    }
                    .tint(.primary)
                    .accessibilityLabel("Enter an emoji")
                }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private func validateInput() {
        guard let emoji = firstEmoji(input) else { return }
        pick(emoji)
    }

    private func pick(_ icon: String) {
        Haptic.tap()
        onSelect(icon)
        dismiss()
    }

    private var customInput: some View {
        HStack(spacing: 10) {
            TextField("Emoji", text: $input)
                .font(.system(size: 28))
                .textFieldStyle(.plain)
                .frame(height: 48)
                .padding(.horizontal, 14)
                .background(Color.secondary.opacity(0.10))
                .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                .submitLabel(.done)
                .onSubmit { validateInput() }

            Button {
                validateInput()
            } label: {
                Image(systemName: "checkmark.circle.fill")
                    .font(.system(size: 28))
            }
            .disabled(firstEmoji(input) == nil)
        }
    }

    private func section(title: LocalizedStringKey, items: [String]) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(title)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.secondary)

            LazyVGrid(columns: [GridItem(.adaptive(minimum: 44), spacing: 10)], spacing: 10) {
                ForEach(items, id: \.self) { icon in
                    Button { pick(icon) } label: {
                        PickerCell(icon: icon)
                            .frame(width: 44, height: 44)
                            .background(selection == icon
                                        ? settings.accentColor.opacity(0.18)
                                        : Color.secondary.opacity(0.10))
                            .clipShape(RoundedRectangle(cornerRadius: 8))
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(icon.hasPrefix(IconCatalog.symbolPrefix)
                                        ? Text(String(icon.dropFirst(IconCatalog.symbolPrefix.count)))
                                        : Text(icon))
                }
            }
        }
    }

    /// Returns the first emoji character in `text`, or `nil` if there is none.
    private func firstEmoji(_ text: String) -> String? {
        text.trimmingCharacters(in: .whitespacesAndNewlines)
            .first
            .map(String.init)
    }
}

/// One cell of the grid: an emoji, or an SF Symbol drawn in the primary
/// colour so it follows light and dark mode.
private struct PickerCell: View {
    let icon: String

    var body: some View {
        if icon.hasPrefix(IconCatalog.symbolPrefix) {
            Image(systemName: String(icon.dropFirst(IconCatalog.symbolPrefix.count)))
                .font(.system(size: 22))
                .symbolRenderingMode(.hierarchical)
                .foregroundStyle(.primary)
        } else {
            Text(icon).font(.system(size: 30))
        }
    }
}
