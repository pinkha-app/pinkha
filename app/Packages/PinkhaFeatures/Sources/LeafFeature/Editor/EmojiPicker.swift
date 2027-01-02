import SwiftUI
import PinkhaCore
import PinkhaDesignSystem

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
    /// `onRemove` offers to take the current icon off; nil when there is none.
    public init(selection: String?, recents: [String], onRemove: (() -> Void)? = nil,
                onSelect: @escaping (String) -> Void) {
        self.selection = selection; self.recents = recents
        self.onRemove = onRemove; self.onSelect = onSelect
    }
    let selection: String?
    let recents: [String]
    let onRemove: (() -> Void)?
    let onSelect: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(AppSettings.self) private var settings
    @State private var kind: Kind = .emoji
    @State private var query = ""
    @State private var input = ""
    @State private var inputOpen = false
    /// The last tone chosen per base emoji; the grid shows each emoji in it.
    @State private var tones = SkinTonePreferences().all

    enum Kind: Hashable { case emoji, symbols }

    /// One square of a grid: what it shows and picks on a tap, and the emoji
    /// whose tones a long press offers (nil for an emoji without tones and
    /// for symbols).
    struct GridCell: Identifiable {
        let icon: String
        let family: IconCatalog.Item?
        var id: String { icon }
    }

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
                        section(title: "Recents", handle: "icon-recent",
                                cells: recents.map { GridCell(icon: $0, family: IconCatalog.toneFamily(of: $0)) })
                    }
                    let sections = IconCatalog.filter(IconCatalog.own + (kind == .emoji ? IconCatalog.emoji : IconCatalog.symbols),
                                                      query: query)
                    if sections.isEmpty {
                        ContentUnavailableView.search(text: query)
                    }
                    ForEach(sections) { section in
                        self.section(title: LocalizedStringKey(section.key), handle: "icon-cell",
                                     cells: section.items.map { item in
                                         GridCell(icon: item.variant(tones[item.value]),
                                                  family: item.supportsSkinTones ? item : nil)
                                     })
                    }
                }
                .padding(20)
            }
            .pinkhaPaper()
            .safeAreaInset(edge: .bottom) {
                if let onRemove {
                    RemoveButton(title: "Remove icon") { Haptic.tap(); onRemove(); dismiss() }
                }
            }
            .scrollDismissesKeyboard(.interactively)
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always),
                        prompt: kind == .emoji ? "Search emoji" : "Search symbols")
            .autocorrectionDisabled()
            .navigationTitle("Icon")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button { dismiss() } label: { Image(systemName: "xmark") }.macGlassButton()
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
        .presentationDetents([.large])
        .pinkhaSoftScrollEdges()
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

    /// Remembers `tone` for this emoji, as the keyboard does, then picks
    /// the toned form.
    private func pick(_ family: IconCatalog.Item, tone: SkinTone?) {
        SkinTonePreferences().remember(tone, for: family.value)
        tones[family.value] = tone
        pick(family.variant(tone))
    }

    /// The selected icon is highlighted in whichever form the grid shows it.
    private func isSelected(_ cell: GridCell) -> Bool {
        guard let selection else { return false }
        if selection == cell.icon { return true }
        guard let family = cell.family else { return false }
        return selection == family.value || family.toneVariants.contains(selection)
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

    /// `handle` prefixes each cell's accessibility identifier, so recents
    /// and the catalogue never share one.
    private func section(title: LocalizedStringKey, handle: String, cells: [GridCell]) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(title)
                .font(.pinkha(.title3).weight(.semibold))

            LazyVGrid(columns: [GridItem(.adaptive(minimum: IconGridCell.side), spacing: 12)], spacing: 12) {
                ForEach(cells) { cell in
                    IconGridCell(cell: cell,
                                 isSelected: isSelected(cell),
                                 accent: settings.accentColor,
                                 handle: handle,
                                 onPick: { pick($0) },
                                 onPickTone: { pick($0, tone: $1) })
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

/// A grid square. A tap picks what it shows. On an emoji that takes skin
/// tones, a long press — or the VoiceOver action "Skin tone" — opens the
/// tone palette above it, as Apple's emoji keyboard does.
private struct IconGridCell: View {
    /// Five to a row on an iPhone: an icon is told apart by looking at it.
    static let side: CGFloat = 62
    let cell: EmojiPickerSheet.GridCell
    let isSelected: Bool
    let accent: Color
    let handle: String
    let onPick: (String) -> Void
    let onPickTone: (IconCatalog.Item, SkinTone?) -> Void
    @State private var tonesOpen = false
    /// The finger that opened the palette lifts on the Button, which would
    /// fire its tap: this swallows that one tap.
    @State private var swallowNextTap = false

    var body: some View {
        Button {
            if swallowNextTap { swallowNextTap = false; return }
            onPick(cell.icon)
        } label: {
            PickerCell(icon: cell.icon, emojiSize: 42)
                .frame(width: Self.side, height: Self.side)
                .background(isSelected ? accent.opacity(0.18) : Color.secondary.opacity(0.10))
                .clipShape(RoundedRectangle(cornerRadius: 12))
        }
        .buttonStyle(.pinkhaPress(in: .rect(cornerRadius: 12, style: .continuous)))
        .simultaneousGesture(LongPressGesture(minimumDuration: 0.35).onEnded { _ in openTones() },
                             isEnabled: cell.family != nil)
        // The arrow on the cell's bottom edge puts the palette above the
        // finger, as on the keyboard (respected since iOS 18.1).
        .popover(isPresented: $tonesOpen, arrowEdge: .bottom) {
            if let family = cell.family {
                SkinTonePalette(family: family, current: cell.icon, accent: accent) { tone in
                    tonesOpen = false
                    onPickTone(family, tone)
                }
                .presentationCompactAdaptation(.popover)
            }
        }
        .onChange(of: tonesOpen) { _, open in
            if !open { swallowNextTap = false }
        }
        .accessibilityLabel(OwnIcon(stored: cell.icon).map { Text($0.label) }
                            ?? (cell.icon.hasPrefix(IconCatalog.symbolPrefix)
                            ? Text(String(cell.icon.dropFirst(IconCatalog.symbolPrefix.count)))
                            : Text(cell.icon)))
        .accessibilityIdentifier("\(handle)-\(cell.family?.value ?? cell.icon)")
        .accessibilityActions {
            if cell.family != nil {
                Button("Skin tone") { openTones() }
            }
        }
    }

    private func openTones() {
        guard cell.family != nil else { return }
        swallowNextTap = true
        Haptic.soft()
        tonesOpen = true
    }
}

/// The default yellow, a hairline, then the five tones — each the size of
/// a grid square, on the system popover background so it follows dark mode.
private struct SkinTonePalette: View {
    let family: IconCatalog.Item
    /// The form the grid shows, highlighted here.
    let current: String
    let accent: Color
    let onChoose: (SkinTone?) -> Void

    var body: some View {
        HStack(spacing: 6) {
            swatch(nil)
            Divider().frame(height: 28)
            ForEach(SkinTone.allCases) { swatch($0) }
        }
        .padding(8)
        .fixedSize()
    }

    private func swatch(_ tone: SkinTone?) -> some View {
        let form = family.variant(tone)
        return Button { onChoose(tone) } label: {
            Text(form)
                .font(.system(size: 30))
                .frame(width: 44, height: 44)
                .background(form == current ? accent.opacity(0.18) : Color.clear)
                .clipShape(RoundedRectangle(cornerRadius: 8))
        }
        .buttonStyle(.pinkhaPress(in: .rect(cornerRadius: 8, style: .continuous)))
        .accessibilityLabel(tone?.accessibilityName ?? "Default skin tone")
        .accessibilityAddTraits(form == current ? .isSelected : [])
        .accessibilityIdentifier(SkinTone.accessibilityIdentifier(tone))
    }
}

/// One cell of the grid: an emoji, or an SF Symbol drawn in the primary
/// colour so it follows light and dark mode.
private struct PickerCell: View {
    let icon: String
    var emojiSize: CGFloat = 30

    var body: some View {
        if OwnIcon(stored: icon) != nil {
            IconView(icon: icon, size: emojiSize)
        } else if icon.hasPrefix(IconCatalog.symbolPrefix) {
            Image(systemName: String(icon.dropFirst(IconCatalog.symbolPrefix.count)))
                .font(.system(size: emojiSize * 0.75))
                .symbolRenderingMode(.hierarchical)
                .foregroundStyle(.primary)
        } else {
            Text(icon).font(.system(size: emojiSize))
        }
    }
}
