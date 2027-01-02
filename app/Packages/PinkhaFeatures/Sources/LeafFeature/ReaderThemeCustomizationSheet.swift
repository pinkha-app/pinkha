import SwiftUI
import PinkhaCore

// ── Customize theme sub-sheet (PRO-62) ───────────────────────────────────────
//
// "Personnaliser le thème" — opened from the main `ReaderSettingsSheet`
// via the bottom Personnaliser button. Layout mirrors Apple Books'
// `ThemeOptionsViewModel` surface (cf.
// `utilities/docs/BOOKS-READER-SETTINGS-RE.md`) :
//   • Header : X (discard) — title — ✓ (commit)
//   • Live preview, PINNED above the controls (only the controls scroll),
//     at most ~30 % of the sheet, set by the leaf's renderer
//     (`ReaderThemePreview`) with every setting being edited
//   • "Thèmes" section : one swatch per theme, in its paper and ink
//   • "Texte" section : text size (a slider on the same value and grid as
//     the « Themes & Settings » sheet's A− / A+), Police picker row + Gras
//     toggle
//   • "Accessibilité et options de présentation" section : master
//     toggle gates 4 sliders (line / character / word spacing + margins)
//   • Justifier le texte toggle
//   • Reset Theme link (restores the snapshot taken on open)
//   • « Apply to All Leaves » : what the sheet shows becomes the default,
//     and every leaf's own customization is dropped (after a confirmation)
//
// The size and the theme sit here, under the pinned preview, because
// changing them anywhere else meant changing them blind.
//
// Two callers, named by `RenderingScope`: a leaf's « Aa » sheet (LeafView,
// bindings persisted on the leaf through the Rust reader settings API) and
// Settings → Rendering (`DefaultRenderingSheet`, bindings on the app-wide
// default in AppSettings).

public struct ReaderThemeCustomizationSheet: View {

    // ── Live bindings ─────────────────────────────────────────────────────

    @Binding var fontFamily: String
    @Binding var bold: Bool
    @Binding var lineSpacing: Double     // 0.8 … 2.4 (default 1.4)
    @Binding var paragraphSpacing: Double // 0.0 … 1.5 em (default 0.6)
    @Binding var letterSpacing: Double   // -0.05 … +0.20 (default 0.0)
    @Binding var wordSpacing: Double     // -0.10 … +0.30 (default 0.0)
    @Binding var marginScale: Double     // 0.0 … 0.6 (default 0.0)
    @Binding var justify: Bool
    @Binding var customLayoutEnabled: Bool
    @Binding var fontScale: Double        // 0.7 … 1.6 (default 1.0)

    /// A leaf or the app-wide default: the title, the line saying what a
    /// change reaches, and the preview's paragraphs (the leaf's own prose as
    /// Apple Books shows the book's, or the sample when there is no leaf).
    let scope: RenderingScope
    /// The blocks the preview renders; the sample when `nil`.
    let previewContent: ReaderPreviewContent?
    /// True when the current settings differ from the theme's
    /// factory defaults — drives the Reset button's enabled state
    /// (Apple Books pattern : Reset is greyed out when there's
    /// nothing to revert).
    let canReset: Bool
    /// Background colour of the preview surface — same as the actual
    /// leaf background so the user sees the exact rendering they'll
    /// get on commit. Mirrors Apple Books' WKWebView preview which
    /// inherits the book's CSS body bg.
    let previewBackground: Color
    /// Foreground (text) colour matching the leaf rendering.
    let previewForeground: Color
    /// Font family from the active theme (Charter / Palatino / etc.),
    /// used when the user hasn't picked a custom font ("System" in
    /// the picker). Keeps the preview faithful to the leaf's actual
    /// rendering until the user explicitly overrides via the Font row.
    let themeFontFamily: String?
    /// Human-readable label shown on the right of the "Police" row.
    /// Uses the theme's display name (e.g. "Publico Text", "Canela
    /// Text", "San Francisco") when the user hasn't picked a custom
    /// font, else the custom font's name.
    let themeFontDisplayName: String
    /// The theme the preview renders — the leaf's own, or the one it
    /// inherits — and so the swatch that wears the ring.
    let readerTheme: AppSettings.Theme
    /// True when the leaf renders its themes' dark palettes: the swatches
    /// show the palette a choice would actually give.
    let themeIsDarkVariant: Bool
    let themeOptions: [ReaderThemeOption]
    /// `nil` hides the Themes section.
    let onSelectTheme: ((AppSettings.Theme) -> Void)?

    /// How many leaves « Apply to All Leaves » would reach, for its
    /// confirmation.
    let applyToAllLeafCount: Int
    /// Makes the shown settings the default and drops every leaf's own;
    /// returns how many leaves had some. `nil` hides the button.
    let onApplyToAll: (() -> UInt32?)?

    let availableFonts: [String]
    let onCommit: () -> Void
    let onDiscard: () -> Void
    let onReset: () -> Void

    public init(
        scope: RenderingScope,
        previewContent: ReaderPreviewContent? = nil,
        fontFamily: Binding<String>,
        bold: Binding<Bool>,
        lineSpacing: Binding<Double>,
        paragraphSpacing: Binding<Double>,
        letterSpacing: Binding<Double>,
        wordSpacing: Binding<Double>,
        marginScale: Binding<Double>,
        justify: Binding<Bool>,
        customLayoutEnabled: Binding<Bool>,
        canReset: Bool,
        previewBackground: Color,
        previewForeground: Color,
        themeFontFamily: String? = nil,
        themeFontDisplayName: String = "System",
        fontScale: Binding<Double> = .constant(1),
        readerTheme: AppSettings.Theme = .original,
        themeIsDarkVariant: Bool = false,
        themeOptions: [ReaderThemeOption] = [],
        onSelectTheme: ((AppSettings.Theme) -> Void)? = nil,
        applyToAllLeafCount: Int = 0,
        onApplyToAll: (() -> UInt32?)? = nil,
        availableFonts: [String] = ReaderThemeCustomizationSheet.bundledFonts,
        onCommit: @escaping () -> Void,
        onDiscard: @escaping () -> Void,
        onReset: @escaping () -> Void
    ) {
        self._fontFamily = fontFamily
        self._bold = bold
        self._lineSpacing = lineSpacing
        self._paragraphSpacing = paragraphSpacing
        self._letterSpacing = letterSpacing
        self._wordSpacing = wordSpacing
        self._marginScale = marginScale
        self._justify = justify
        self._customLayoutEnabled = customLayoutEnabled
        self.scope = scope
        self.previewContent = previewContent
        self.canReset = canReset
        self.previewBackground = previewBackground
        self.previewForeground = previewForeground
        self.themeFontFamily = themeFontFamily
        self.themeFontDisplayName = themeFontDisplayName
        self._fontScale = fontScale
        self.readerTheme = readerTheme
        self.themeIsDarkVariant = themeIsDarkVariant
        self.themeOptions = themeOptions
        self.onSelectTheme = onSelectTheme
        self.applyToAllLeafCount = applyToAllLeafCount
        self.onApplyToAll = onApplyToAll
        self.availableFonts = availableFonts
        self.onCommit = onCommit
        self.onDiscard = onDiscard
        self.onReset = onReset
    }

    /// Le sélecteur se déplie DANS la carte, comme Books : pas d'écran
    /// poussé ni de sheet. Le chevron pivote de « › » à « ⌄ ».
    @State private var fontPickerExpanded = false
    @State private var confirmingApplyToAll = false
    /// What the last « Apply to All Leaves » reset, shown under the button.
    @State private var lastAppliedCount: UInt32?

    public var body: some View {
        // The preview sits OUTSIDE the scroll view, so it is pinned. Inside,
        // it scrolled away with the settings and vanished at the very moment
        // the slider that changes it was being moved. A preview one has to
        // scroll back up to see is not a preview.
        GeometryReader { proxy in
            VStack(spacing: 0) {
                VStack(spacing: 0) {
                    header
                    preview
                        .frame(height: ReaderThemePreview.height(inSheetOfHeight: proxy.size.height))
                }
                .background(previewBackground.ignoresSafeArea(edges: .top))
                .environment(\.leafPaper, previewBackground)
                Divider()
                controls
            }
        }
        .background(Color(.systemGroupedBackground))
    }

    /// The settings, which scroll under the pinned preview.
    private var controls: some View {
        ScrollView {
            VStack(spacing: 24) {
                if let reach = scope.reach {
                    Text(reach)
                        .font(.pinkha(.footnote))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 4)
                        .padding(.bottom, -8)
                        .accessibilityIdentifier("reader-scope-reach")
                }
                if onSelectTheme != nil { themesSection }
                textSection
                accessibilitySection
                justifyRow
                resetButton
                if onApplyToAll != nil { applyToAllSection }
            }
            .padding(.horizontal, 16)
            .padding(.top, 18)
            .padding(.bottom, 28)
        }
        .accessibilityIdentifier("reader-theme-controls")
        // Fond GROUPÉ, pas `.systemBackground`. Mesuré sur Books :
        // #F3F2F7 en clair et #1C1C1D en sombre — soit exactement
        // `systemGroupedBackground` dans sa résolution « elevated »,
        // celle qu'iOS applique aux présentations modales. Les cartes
        // sont alors blanches PAR-DESSUS ce gris. Nous avions les deux
        // à l'envers (page blanche, cartes grises), donc les cartes ne
        // se détachaient pas du fond.
        .background(Color(.systemGroupedBackground))
    }

    // ── Header ────────────────────────────────────────────────────────────

    private var header: some View {
        // Apple Books button styling :
        //   X (discard) → SUBTLE circle (foreground tinted at ~12 %)
        //                  with the foreground colour as the icon.
        //   ✓ (commit)  → cercle plein CONTRASTÉ qui suit l'APPARENCE,
        //                  pas le thème : noir à glyphe blanc en clair,
        //                  blanc à glyphe noir en sombre (mesuré sur
        //                  Books : #0D0A03 / #FFFFFB — cf. §12.4 de
        //                  BOOKS-READER-SETTINGS-RE.md). Ce commentaire
        //                  affirmait avant que le cercle prenait la
        //                  couleur d'avant-plan du thème ; c'est faux —
        //                  celle de Calme vaut #32281E, un brun.
        ZStack {
            Text(scope.title)
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(previewForeground)
            HStack {
                Button {
                    Haptic.tap()
                    onDiscard()
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 15, weight: .semibold))
                        .frame(width: 32, height: 32)
                        // Le cercle est plus CLAIR que le fond du thème
                        // (#EFE3CC → #F8EDD8 en clair, #403B31 → #5A5346 en
                        // sombre) : c'est un matériau translucide, pas
                        // l'avant-plan à 12 % — celui-ci assombrissait, donc
                        // allait dans le mauvais sens. Un matériau s'adapte
                        // en plus à chaque thème, ce qu'une couleur figée ne
                        // ferait pas.
                        .foregroundStyle(readerIsDark ? Color.white : Color.black)
                        .background(Circle().fill(.ultraThinMaterial))
                }
                .buttonStyle(.pinkhaPress(in: .circle))
                .accessibilityLabel("Close")
                Spacer()
                Button {
                    Haptic.tap()
                    onCommit()
                } label: {
                    // Noir plein sur apparence claire, blanc plein sur
                    // sombre — mesuré sur Books : #0D0A03 et #FFFFFB. Ce
                    // n'est PAS l'avant-plan du thème, qui vaut #32281E
                    // (un brun) pour Calme. Le bouton suit l'apparence.
                    Image(systemName: "checkmark")
                        .font(.system(size: 15, weight: .semibold))
                        .frame(width: 32, height: 32)
                        .foregroundStyle(readerIsDark ? Color.black : Color.white)
                        .background(Circle().fill(readerIsDark ? Color.white : Color.black))
                }
                .buttonStyle(.pinkhaPress(in: .circle))
                .accessibilityLabel("Confirm")
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 22)
        .padding(.bottom, 8)
    }

    // ── Live preview ──────────────────────────────────────────────────────

    /// The settings being edited, as the leaf's block rows receive them.
    var editedTypography: ReaderTypographyOverrides {
        ReaderTypographyOverrides(
            bold: bold, lineSpacingMultiple: lineSpacing,
            paragraphSpacing: paragraphSpacing,
            letterSpacing: letterSpacing, wordSpacing: wordSpacing,
            marginScale: marginScale, justify: justify,
            customLayoutEnabled: customLayoutEnabled,
            // `nil` for « Original », exactly as the leaf stores it: the
            // block rows then resolve the theme's own font, through the same
            // path as on the page.
            fontFamily: fontFamily == "System" || fontFamily.isEmpty ? nil : fontFamily)
    }

    private var preview: some View {
        ReaderThemePreview(
            typography: editedTypography,
            fontScale: fontScale,
            theme: readerTheme,
            foreground: previewForeground,
            content: previewContent ?? .sample)
    }

    // ── "Texte" section ───────────────────────────────────────────────────

    private var textSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionLabel("Text")
            VStack(spacing: 0) {
                textSizeRow
                Divider().padding(.leading, 56)
                Button {
                    Haptic.tap()
                    withAnimation(.snappy(duration: 0.25)) { fontPickerExpanded.toggle() }
                } label: {
                    HStack {
                        Text("Aa")
                            .font(.system(size: 22, weight: .regular))
                            .frame(width: 32, alignment: .leading)
                        Text("Font")
                            .font(.pinkha(.body))
                        Spacer()
                        // Show the theme's display name when the user
                        // hasn't picked a custom font ("System" =
                        // inherit), else the custom font's name.
                        Text(fontFamily == "System" ? themeFontDisplayName : fontFamily)
                            .foregroundStyle(.secondary)
                            .font(.pinkha(.body))
                        Image(systemName: "chevron.right")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(.tertiary)
                            .rotationEffect(.degrees(fontPickerExpanded ? 90 : 0))
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 14)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.pinkhaRowPress)
                .accessibilityIdentifier("reader-font-picker")
                if fontPickerExpanded { inlineFontList }
                Divider().padding(.leading, 56)
                HStack {
                    Text("B")
                        .font(.system(size: 22, weight: .bold))
                        .frame(width: 32, alignment: .leading)
                    Text("Bold")
                        .font(.pinkha(.body))
                    Spacer()
                    Toggle("", isOn: $bold)
                        .labelsHidden()
                        .accessibilityLabel("Bold")
                        .accentSwitch()
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
            }
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(Color(.secondarySystemGroupedBackground))
            )
        }
    }

    // ── "Thèmes" section ──────────────────────────────────────────────────

    private var themesSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionLabel("Themes")
            ReaderThemeSwatches(
                options: themeOptions,
                selected: readerTheme,
                isDarkVariant: themeIsDarkVariant,
                onSelect: { onSelectTheme?($0) })
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(Color(.secondarySystemGroupedBackground))
            )
        }
    }

    // ── Text size ─────────────────────────────────────────────────────────

    /// A slider, not the A− / A+ of the « Themes & Settings » sheet: this
    /// sheet's pinned preview answers while the thumb moves, and the nine
    /// steps of the range are one drag instead of nine taps. Same value
    /// (`fontScale`), same bounds and grid (`RenderingDefaults`): the two
    /// controls always show the same size.
    /// One row, as tall as the other rows of the card: a taller one pushed
    /// the « Customize » switch below the fold of an iPhone.
    private var textSizeRow: some View {
        let percent = fontScale.formatted(.percent.precision(.fractionLength(0)))
        return HStack(spacing: 10) {
            Text("A")
                .font(.system(size: 13))
                .frame(width: 32)
                .accessibilityHidden(true)
            Slider(
                value: Binding(
                    get: { fontScale },
                    set: { fontScale = RenderingDefaults.snappedFontScale($0) }
                ),
                in: RenderingDefaults.fontScaleRange,
                step: RenderingDefaults.fontScaleStep
            )
            .tint(.primary)
            .accessibilityLabel("Text Size")
            .accessibilityValue(percent)
            .accessibilityIdentifier("reader-text-size")
            Text("A")
                .font(.system(size: 21))
                .accessibilityHidden(true)
            Text(percent)
                .font(.system(size: 15).monospacedDigit())
                .foregroundStyle(.secondary)
                .frame(minWidth: 48, alignment: .trailing)
                .accessibilityIdentifier("reader-text-size-value")
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
    }

    // ── "Accessibilité et options de présentation" section ───────────────

    /// Liste des polices, dépliée à l'intérieur de la carte.
    ///
    /// Books ne pousse pas d'écran et n'ouvre pas de sheet : la liste apparaît
    /// sous la ligne « Police », et **chaque nom est rendu dans sa propre
    /// police** — c'est ce qui permet de choisir en voyant plutôt qu'en
    /// lisant. La police active porte une coche.
    @ViewBuilder
    private var inlineFontList: some View {
        ForEach(availableFonts, id: \.self) { family in
            Divider().padding(.leading, 56)
            Button {
                Haptic.tap()
                fontFamily = family
                withAnimation(.snappy(duration: 0.25)) { fontPickerExpanded = false }
            } label: {
                HStack {
                    Text(family == "System" ? "Original" : family)
                        .font(rowFont(for: family, size: 17))
                    Spacer()
                    if fontFamily == family {
                        Image(systemName: "checkmark")
                            .font(.system(size: 15, weight: .semibold))
                    }
                }
                .padding(.leading, 56)
                .padding(.trailing, 16)
                .padding(.vertical, 12)
                .contentShape(Rectangle())
            }
            .buttonStyle(.pinkhaRowPress)
        }
    }

    /// Rend un nom dans sa propre famille, sinon en police système.
    ///
    /// `UIFont(name:)` attend un nom PostScript et échoue sur la plupart des
    /// noms de famille (« Avenir Next », « Canela Text »), d'où le repli par
    /// `fontNames(forFamilyName:)`. Un nom lisible dans la mauvaise fonte
    /// vaut mieux qu'une ligne vide.
    private func rowFont(for family: String, size: CGFloat) -> Font {
        guard family != "System" else { return themeRowFont(size: size) }
        if let f = UIFont(name: family, size: size) { return Font(f) }
        if let ps = UIFont.fontNames(forFamilyName: family).first,
           let f = UIFont(name: ps, size: size) {
            return Font(f)
        }
        return .system(size: size)
    }

    /// Police de la ligne « Original » : celle du thème actif, puisque
    /// « Original » signifie « hérite du thème ». Les familles fournies avec
    /// l'app portent des noms PostScript qui ne dérivent pas du nom affiché,
    /// d'où la table de candidats.
    private func themeRowFont(size: CGFloat) -> Font {
        let candidates: [String] = switch themeFontFamily {
        case "Publico":      ["PublicoText-Roman", "Publico Text", "PublicoText", "Publico"]
        case "Canela":       ["CanelaText-Regular", "Canela Text", "CanelaText", "Canela"]
        case "Proxima Nova": ["ProximaNova-Regular", "Proxima Nova", "AvenirNext-Regular"]
        case let .some(f):   [f]
        case .none:          []
        }
        for name in candidates {
            if let f = UIFont(name: name, size: size) { return Font(f) }
        }
        if let family = themeFontFamily,
           let ps = UIFont.fontNames(forFamilyName: family).first,
           let f = UIFont(name: ps, size: size) {
            return Font(f)
        }
        return .system(size: size)
    }

    /// Vrai quand la surface du lecteur est sombre.
    ///
    /// La sheet ne reçoit que des couleurs déjà résolues, jamais l'apparence :
    /// on la déduit donc de la luminance du fond, ce qui reste juste que la
    /// noirceur vienne du mode système ou de la variante sombre du thème, et
    /// garantit que le bouton ✓ ne devienne jamais invisible sur son fond.
    /// Pondérations Rec. 601, celles utilisées pour le contraste perçu.
    private var readerIsDark: Bool {
        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        UIColor(previewBackground).getRed(&r, green: &g, blue: &b, alpha: &a)
        return (0.299 * r + 0.587 * g + 0.114 * b) < 0.5
    }

    private var accessibilitySection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionLabel("Accessibility & Layout Options")
            VStack(spacing: 0) {
                HStack {
                    Text("Customize")
                        .font(.pinkha(.body))
                    Spacer()
                    Toggle("", isOn: $customLayoutEnabled)
                        .labelsHidden()
                        .accessibilityLabel("Customize")
                        .accentSwitch()
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 12)

                if customLayoutEnabled {
                    Divider().padding(.leading, 16)
                    spacingSlider(
                        labelKey: "LINE SPACING",
                        identifier: "reader-slider-line",
                        icon: "arrow.up.and.down.text.horizontal",
                        value: $lineSpacing,
                        range: 0.8...2.4,
                        formatter: multiplierFormatter
                    )
                    Divider().padding(.leading, 56)
                    spacingSlider(
                        labelKey: "PARAGRAPH SPACING",
                        identifier: "reader-slider-paragraph",
                        icon: "text.justify.leading",
                        value: $paragraphSpacing,
                        range: 0.0...1.5,
                        formatter: multiplierFormatter
                    )
                    Divider().padding(.leading, 56)
                    spacingSlider(
                        labelKey: "CHARACTER SPACING",
                        identifier: "reader-slider-character",
                        icon: "textformat.characters.arrow.left.and.right",
                        value: $letterSpacing,
                        range: -0.05...0.20,
                        formatter: percentFormatter
                    )
                    Divider().padding(.leading, 56)
                    spacingSlider(
                        labelKey: "WORD SPACING",
                        identifier: "reader-slider-word",
                        icon: "text.word.spacing",
                        value: $wordSpacing,
                        range: -0.10...0.30,
                        formatter: percentFormatter
                    )
                    Divider().padding(.leading, 56)
                    spacingSlider(
                        labelKey: "MARGINS",
                        identifier: "reader-slider-margins",
                        icon: "rectangle.portrait",
                        value: $marginScale,
                        range: 0.0...0.6,
                        formatter: percentFormatter
                    )
                }
            }
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(Color(.secondarySystemGroupedBackground))
            )
        }
    }

    private func spacingSlider(labelKey: LocalizedStringKey,
                               identifier: String,
                               icon: String,
                               value: Binding<Double>,
                               range: ClosedRange<Double>,
                               formatter: @escaping (Double) -> String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(labelKey)
                .font(.system(size: 12, weight: .regular))
                .foregroundStyle(.secondary)
                .padding(.top, 10)
            HStack(spacing: 12) {
                Image(systemName: icon)
                    .font(.system(size: 17))
                    .foregroundStyle(.primary.opacity(0.7))
                    .frame(width: 28)
                Slider(value: value, in: range)
                    .tint(.primary)
                    .accessibilityIdentifier(identifier)
                Text(formatter(value.wrappedValue))
                    .font(.system(size: 14, weight: .regular).monospacedDigit())
                    .foregroundStyle(.secondary)
                    .frame(width: 56, alignment: .trailing)
            }
            .padding(.bottom, 6)
        }
        .padding(.horizontal, 16)
    }

    private var justifyRow: some View {
        HStack {
            Text("Justify Text")
                .font(.pinkha(.body))
            Spacer()
            Toggle("", isOn: $justify)
                .labelsHidden()
                .accessibilityLabel("Justify Text")
                .accentSwitch()
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(Color(.secondarySystemGroupedBackground))
        )
    }

    private var resetButton: some View {
        Button {
            Haptic.tap()
            onReset()
        } label: {
            // Apple Books renders the Reset action in red when there
            // are overrides to revert, greyed out (.secondary) when
            // the leaf is already at the theme's factory defaults.
            Text("Reset Theme")
                .font(.pinkha(.body))
                .foregroundStyle(canReset ? Color.red : Color.secondary)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 14)
                .background(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .fill(Color(.secondarySystemGroupedBackground))
                )
        }
        .buttonStyle(.pinkhaRowPress)
        .disabled(!canReset)
    }

    // ── Apply to all leaves ───────────────────────────────────────────────

    /// Destructive, behind a confirmation: the leaves customized one by one
    /// lose their own settings, which is exactly what it is for.
    private var applyToAllSection: some View {
        VStack(alignment: .leading, spacing: 6) {
            Button(role: .destructive) {
                Haptic.tap()
                confirmingApplyToAll = true
            } label: {
                Text("Apply to All Leaves")
                    .font(.pinkha(.body))
                    .foregroundStyle(Color.red)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 14)
                    .background(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .fill(Color(.secondarySystemGroupedBackground))
                    )
            }
            .buttonStyle(.pinkhaRowPress)
            .accessibilityIdentifier("reader-apply-to-all")
            .confirmationDialog(
                Text("Apply these settings to all \(applyToAllLeafCount) leaves?"),
                isPresented: $confirmingApplyToAll,
                titleVisibility: .visible
            ) {
                Button("Apply to All", role: .destructive) {
                    lastAppliedCount = onApplyToAll?()
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Their individual customizations will be replaced.")
            }

            Group {
                if let lastAppliedCount {
                    Text("\(Int(lastAppliedCount)) leaves had their own settings. Every leaf follows these now.")
                } else {
                    Text("These settings become the default for new leaves, and replace what you customized leaf by leaf.")
                }
            }
            .font(.pinkha(.footnote))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 16)
            .accessibilityIdentifier("reader-apply-to-all-footer")
        }
    }

    private func sectionLabel(_ key: LocalizedStringKey) -> some View {
        Text(key)
            .font(.system(size: 22, weight: .bold))
            .foregroundStyle(.primary)
            .padding(.leading, 4)
    }

    /// Books affiche « 0 % » en français (espace avant le signe) et
    /// « 0% » en anglais. `String(format: "%.0f %%")` imposait l'espace
    /// dans les deux langues ; `.formatted(.percent)` applique la règle
    /// typographique de la locale active.
    private func percentFormatter(_ v: Double) -> String {
        v.formatted(.percent.precision(.fractionLength(0)))
    }

    /// L'interligne s'affiche « 1,55 » en français et « 1.55 » en anglais.
    /// `String(format: "%.2f")` imposait le point décimal partout.
    private func multiplierFormatter(_ v: Double) -> String {
        v.formatted(.number.precision(.fractionLength(2)))
    }

    // ── Constants ─────────────────────────────────────────────────────────

    /// Reading-friendly font families exposed in the picker —
    /// every entry is either iOS-bundled or shipped inside the app
    /// (Publico Text, Canela Text via `Resources/Fonts/Bundled/`).
    /// Ordre **alphabétique à plat**, « System » épinglé en tête.
    ///
    /// Books n'ordonne pas par catégorie : l'ordre relevé sur l'appareil est
    /// Original, Athelas, Avenir Next, Canela, Charter, Georgia, Iowan… —
    /// soit un simple tri alphabétique après l'entrée héritée du thème
    /// (§12.5). Cette liste était auparavant groupée en sérif / sans-sérif /
    /// monospace sous un commentaire qui la disait déjà « alphabetised ».
    @MainActor public static let bundledFonts: [String] = [
        "System",
        "Athelas",
        "Avenir",
        "Avenir Next",
        "Avenir Next Condensed",
        "Baskerville",
        "Bodoni 72",
        "Charter",
        "Cochin",
        "Courier New",
        "Didot",
        "Futura",
        "Georgia",
        "Gill Sans",
        "Helvetica Neue",
        "Hoefler Text",
        "Iowan Old Style",
        "Menlo",
        "Newsreader",                  // fournie avec l'app (SIL OFL)
        "Optima",
        "Palatino",
        "Playfair Display",            // fournie avec l'app (SIL OFL)
        "Times New Roman",
        "Trebuchet MS",
        "Verdana",
    ]
}
