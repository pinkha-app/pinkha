import SwiftUI
import PinkhaCore

/// The themes as swatches, first section of the Customize Theme sheet: each
/// one painted in its own paper and ink, its « Aa » in its own font, so a
/// theme is chosen by looking at it.
///
/// The colours come from `ReaderThemeOption`, itself derived from
/// `AppSettings.Theme` — the type that paints the leaf — so a swatch cannot
/// advertise a colour the page does not use. Original has no colour of its
/// own: it takes the system's (`systemBackground` / `label`), which follow
/// light and dark like the leaf does.
struct ReaderThemeSwatches: View {
    let options: [ReaderThemeOption]
    /// The theme the preview shows — the leaf's own, or the one it inherits.
    let selected: AppSettings.Theme
    /// True when the leaf renders its themes' dark palettes.
    let isDarkVariant: Bool
    let onSelect: (AppSettings.Theme) -> Void

    private let columns = Array(repeating: GridItem(.flexible(), spacing: 10), count: 3)

    var body: some View {
        LazyVGrid(columns: columns, spacing: 12) {
            ForEach(options) { option in
                swatch(option)
            }
        }
        .padding(12)
    }

    private func swatch(_ option: ReaderThemeOption) -> some View {
        let isSelected = option.theme == selected
        let paper = paper(of: option)
        let ink = ink(of: option)
        return Button {
            Haptic.tap()
            onSelect(option.theme)
        } label: {
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(paper)
                .frame(height: 64)
                .overlay(
                    VStack(spacing: 0) {
                        Text("Aa").font(option.previewFont(size: 22))
                        Text(option.label)
                            .font(option.previewFont(size: 11))
                            .lineLimit(1)
                            .minimumScaleFactor(0.8)
                    }
                    .foregroundStyle(ink)
                )
                // A hairline in the text colour of the CARD, not of the
                // swatch: Original's paper is the card's own colour in both
                // appearances, and Tranquille's near-black sits on the dark
                // card — without it those swatches have no edge.
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(Color.primary.opacity(0.18), lineWidth: 1)
                )
                // The ring is `.primary` too — black in light, white in dark —
                // so it reads on every paper, which a ring in the swatch's
                // ink would not (Papier's ink on the grouped card).
                .overlay(
                    RoundedRectangle(cornerRadius: 15, style: .continuous)
                        .strokeBorder(isSelected ? Color.primary : .clear, lineWidth: 2.5)
                        .padding(-3)
                )
                .padding(3)
                .contentShape(Rectangle())
        }
        .buttonStyle(SoftPressButtonStyle())
        // One element named after the theme, not « Aa, Calme ».
        .accessibilityLabel(Text(option.label))
        .accessibilityAddTraits(isSelected ? .isSelected : [])
        .accessibilityIdentifier("reader-theme-swatch-\(option.theme.rawValue)")
    }

    private func paper(of option: ReaderThemeOption) -> Color {
        guard option.key != nil else { return Color(uiColor: .systemBackground) }
        return isDarkVariant ? option.darkBackground : option.lightBackground
    }

    private func ink(of option: ReaderThemeOption) -> Color {
        guard option.key != nil else { return Color(uiColor: .label) }
        return isDarkVariant ? option.darkForeground : option.lightForeground
    }
}
