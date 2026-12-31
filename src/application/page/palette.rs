//! Colours of a published page, in light and dark, for each reader theme.
//!
//! The rule the author asked for (low vision): every text the page writes
//! by itself — body, links, captions, code, callouts, verses — reaches
//! **7:1** (WCAG AAA) on every surface it can sit on, in both schemes; the
//! ten text colours the writer picks reach at least **4.5:1** (AA).
//! [`contrast_pairs`] lists every pair, and a test holds each to its bar.
//!
//! Surfaces are not hand-picked: a block background is the page mixed with
//! a vivid hue, darkened first in dark mode so that a tint never lifts the
//! background towards the text. Computing them keeps a theme added later
//! inside the same guarantee.

use crate::domain::highlight::HIGHLIGHT_COLOURS;
use crate::domain::text_colour::TEXT_COLOURS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    const fn hex(value: u32) -> Self {
        Self((value >> 16) as u8, (value >> 8) as u8, value as u8)
    }

    /// WCAG 2.x relative luminance.
    pub fn luminance(self) -> f64 {
        let channel = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(self.0) + 0.7152 * channel(self.1) + 0.0722 * channel(self.2)
    }

    /// `self` moved towards `other` by `amount` (0 = self, 1 = other).
    fn mix(self, other: Rgb, amount: f64) -> Rgb {
        let blend = |a: u8, b: u8| {
            let value = f64::from(a) * (1.0 - amount) + f64::from(b) * amount;
            value.round().clamp(0.0, 255.0) as u8
        };
        Rgb(
            blend(self.0, other.0),
            blend(self.1, other.1),
            blend(self.2, other.2),
        )
    }

    pub fn css(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

/// WCAG 2.x contrast ratio, from 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (a.luminance(), b.luminance());
    let (light, dark) = if la > lb { (la, lb) } else { (lb, la) };
    (light + 0.05) / (dark + 0.05)
}

/// The reader themes of the app (`AppSettings.Theme`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Original,
    Tranquille,
    Papier,
    Gras,
    Calme,
    Attention,
}

impl Theme {
    pub const ALL: [Theme; 6] = [
        Theme::Original,
        Theme::Tranquille,
        Theme::Papier,
        Theme::Gras,
        Theme::Calme,
        Theme::Attention,
    ];

    /// The leaf's `theme` field; anything unknown is the original theme.
    pub fn from_name(name: Option<&str>) -> Self {
        match name.map(|n| n.trim().to_ascii_lowercase()).as_deref() {
            Some("tranquille") => Theme::Tranquille,
            Some("papier") => Theme::Papier,
            Some("gras") => Theme::Gras,
            Some("calme") => Theme::Calme,
            Some("attention") => Theme::Attention,
            _ => Theme::Original,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Theme::Original => "original",
            Theme::Tranquille => "tranquille",
            Theme::Papier => "papier",
            Theme::Gras => "gras",
            Theme::Calme => "calme",
            Theme::Attention => "attention",
        }
    }

    /// The page and its text, in the light then the dark scheme. Values
    /// from `AppSettings.Theme` (background, foreground, dark variants),
    /// with one change: Tranquille's text goes from `#E0E0E0` (6.7:1 on
    /// its `#4A4A4D`) to `#F2F2F2` (7.9:1).
    pub fn schemes(self) -> [Scheme; 2] {
        let light = |page, text| Scheme {
            page: Rgb::hex(page),
            text: Rgb::hex(text),
            dark: false,
        };
        let dark = |page, text| Scheme {
            page: Rgb::hex(page),
            text: Rgb::hex(text),
            dark: true,
        };
        match self {
            Theme::Original => [light(0xFFFFFF, 0x1C1C1E), dark(0x1C1C1E, 0xF2F2F7)],
            // Intrinsically dark: the same in both schemes.
            Theme::Tranquille => [dark(0x4A4A4D, 0xF2F2F2), dark(0x4A4A4D, 0xF2F2F2)],
            Theme::Papier => [light(0xEEEDED, 0x1C1C1E), dark(0x1C1C1E, 0xD9D4C7)],
            Theme::Gras => [light(0xFFFFFF, 0x000000), dark(0x000000, 0xFFFFFF)],
            Theme::Calme => [light(0xF1E2C9, 0x32281E), dark(0x423B30, 0xF7EDDD)],
            Theme::Attention => [light(0xFFFCF4, 0x2E2412), dark(0x18160C, 0xF2EBD9)],
        }
    }

    /// The theme's typeface, as close as the system fonts get: no font is
    /// downloaded (the CSP and the absence of any font file).
    pub fn font_stack(self) -> &'static str {
        match self {
            Theme::Original | Theme::Gras => SANS_STACK,
            // Newsreader (a news serif) → New York through `ui-serif` on Apple.
            Theme::Tranquille => {
                "ui-serif, \"New York\", \"Iowan Old Style\", Georgia, \"Times New Roman\", serif"
            }
            Theme::Papier => {
                "Charter, \"Bitstream Charter\", \"Sitka Text\", Cambria, Georgia, serif"
            }
            // Playfair Display is a Didone: Didot and Bodoni are its system cousins.
            Theme::Calme => "Didot, \"Bodoni 72\", \"Bodoni MT\", Georgia, serif",
            Theme::Attention => "\"Avenir Next\", Avenir, \"Segoe UI\", system-ui, sans-serif",
        }
    }

    pub fn bold(self) -> bool {
        self == Theme::Gras
    }
}

pub const SANS_STACK: &str = "-apple-system, BlinkMacSystemFont, system-ui, \"Segoe UI\", Roboto, \"Helvetica Neue\", Arial, sans-serif";
pub const MONO_STACK: &str =
    "ui-monospace, SFMono-Regular, Menlo, Consolas, \"Liberation Mono\", monospace";

/// One scheme of one theme: the page and its body text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scheme {
    pub page: Rgb,
    pub text: Rgb,
    /// Whether the surface is dark, which picks the colour set. Not the same
    /// as the scheme: Tranquille is dark in both.
    pub dark: bool,
}

/// What is printed is dark on white, whatever the theme.
pub const PAPER: Scheme = Scheme {
    page: Rgb::hex(0xFFFFFF),
    text: Rgb::hex(0x1C1C1E),
    dark: false,
};

/// A text colour: its value on light and dark pages, and the vivid hue
/// (Apple's system colour) its background tint is mixed from.
struct TextColour {
    on_light: Rgb,
    on_dark: Rgb,
    hue_light: Rgb,
    hue_dark: Rgb,
}

/// In the order of [`TEXT_COLOURS`]. The app paints text with the system
/// colours themselves (`systemYellow` on white is 1.6:1); a page has no such
/// excuse, so each is darkened (light) or lightened (dark) to 4.5:1 on the
/// hardest page of its scheme — Calme's `#F1E2C9`, Tranquille's `#4A4A4D`.
const COLOURS: [TextColour; 10] = [
    colour(0xA0141C, 0xFFADA8, 0xFF3B30, 0xFF453A), // red
    colour(0xA3134F, 0xFFADCF, 0xFF2D55, 0xFF375F), // pink
    colour(0x8A3C00, 0xFFB774, 0xFF9500, 0xFF9F0A), // orange
    colour(0x6B5200, 0xF5D76E, 0xFFCC00, 0xFFD60A), // yellow
    colour(0x1A6129, 0x8FE09D, 0x34C759, 0x30D158), // green
    colour(0x005F69, 0x7EE0EA, 0x32ADE6, 0x64D2FF), // cyan
    colour(0x0B4FAD, 0xA6CBFF, 0x007AFF, 0x0A84FF), // blue
    colour(0x6A2BA8, 0xD7B5FF, 0xAF52DE, 0xBF5AF2), // purple
    colour(0x6E4E2E, 0xE0C4A0, 0xA2845E, 0xAC8E68), // brown
    colour(0x55555A, 0xC9C9CF, 0x8E8E93, 0x98989D), // gray
];

const fn colour(on_light: u32, on_dark: u32, hue_light: u32, hue_dark: u32) -> TextColour {
    TextColour {
        on_light: Rgb::hex(on_light),
        on_dark: Rgb::hex(on_dark),
        hue_light: Rgb::hex(hue_light),
        hue_dark: Rgb::hex(hue_dark),
    }
}

/// Colours the page uses for its own text, held to 7:1.
#[derive(Debug, Clone, Copy)]
pub struct Accents {
    pub link: Rgb,
    /// Captions, code language, list markers, the verse numbers.
    pub muted: Rgb,
    /// A word the ONT leaves untranslated.
    pub term: Rgb,
    /// A name, in a verse.
    pub name: Rgb,
    /// A reference to another passage.
    pub cross_reference: Rgb,
}

const LIGHT_ACCENTS: Accents = Accents {
    link: Rgb::hex(0x08367A),
    muted: Rgb::hex(0x38383C),
    term: Rgb::hex(0x55208A),
    name: Rgb::hex(0x662B00),
    cross_reference: Rgb::hex(0x08367A),
};

const DARK_ACCENTS: Accents = Accents {
    link: Rgb::hex(0xDCEBFF),
    muted: Rgb::hex(0xEDEDF0),
    term: Rgb::hex(0xF3E8FF),
    name: Rgb::hex(0xFFE9D6),
    cross_reference: Rgb::hex(0xDCEBFF),
};

/// How much hue a block background takes, and how much a dark page is
/// darkened before (so a tint never lifts it towards light text).
const LIGHT_TINT: f64 = 0.11;
const DARK_TINT: f64 = 0.20;
const DARK_SHADE: f64 = 0.45;

impl Scheme {
    pub fn accents(&self) -> Accents {
        if self.dark {
            DARK_ACCENTS
        } else {
            LIGHT_ACCENTS
        }
    }

    /// The text colour named `index` in [`TEXT_COLOURS`] on this scheme.
    fn text_colour(&self, index: usize) -> Rgb {
        let c = &COLOURS[index];
        if self.dark { c.on_dark } else { c.on_light }
    }

    /// The background band of colour `index`.
    fn tint(&self, index: usize) -> Rgb {
        let c = &COLOURS[index];
        if self.dark {
            self.page
                .mix(Rgb(0, 0, 0), DARK_SHADE)
                .mix(c.hue_dark, DARK_TINT)
        } else {
            self.page.mix(c.hue_light, LIGHT_TINT)
        }
    }

    /// Code, callouts and verses sit on the gray band.
    pub fn surface(&self) -> Rgb {
        self.tint(GRAY)
    }

    /// Every surface text can sit on: the page, then the ten bands.
    pub fn surfaces(&self) -> Vec<(String, Rgb)> {
        let mut all = vec![("page".to_string(), self.page)];
        for (i, (name, _)) in TEXT_COLOURS.iter().enumerate() {
            all.push((format!("bg-{name}"), self.tint(i)));
        }
        all
    }

    /// The custom properties of this scheme.
    pub fn css_variables(&self) -> String {
        let accents = self.accents();
        let mut css = format!(
            "--page:{};--text:{};--link:{};--muted:{};--term:{};--name:{};--xref:{};--surface:{};",
            self.page.css(),
            self.text.css(),
            accents.link.css(),
            accents.muted.css(),
            accents.term.css(),
            accents.name.css(),
            accents.cross_reference.css(),
            self.surface().css(),
        );
        for (i, (name, _)) in TEXT_COLOURS.iter().enumerate() {
            css.push_str(&format!(
                "--c-{name}:{};--bg-{name}:{};",
                self.text_colour(i).css(),
                self.tint(i).css()
            ));
        }
        css.push_str(&format!("--m-text:{};", self.mark_text().css()));
        for (name, _) in HIGHLIGHT_COLOURS {
            css.push_str(&format!("--m-{name}:{};", self.mark(name).css()));
        }
        css
    }

    fn is_dark(&self) -> bool {
        contrast(self.page, Rgb(255, 255, 255)) > contrast(self.page, Rgb(0, 0, 0))
    }

    /// The text on a highlight, whatever its own colour: the band says enough.
    pub fn mark_text(&self) -> Rgb {
        if self.is_dark() {
            Rgb(255, 255, 255)
        } else {
            Rgb(0, 0, 0)
        }
    }

    /// The band of a highlight. The app has the same (`HighlightColor.swift`).
    pub fn mark(&self, name: &str) -> Rgb {
        let (dark, light) = match name {
            "red" => (0x8A2020, 0xFFB8B2),
            "orange" => (0x7F4300, 0xFFC78A),
            "green" => (0x1F6130, 0xA9E5B4),
            "blue" => (0x1F4E8C, 0xAFD4FF),
            "purple" => (0x5E3A8C, 0xDCC2FF),
            _ => (0x6B5600, 0xFFE066),
        };
        Rgb::hex(if self.is_dark() { dark } else { light })
    }
}

const GRAY: usize = 9;

/// Obsidian's names for the colours, which raw `<span style>` source uses
/// (`VAULT-FORMAT.md` § 7.2): mapped onto the page's own values so they
/// follow the scheme too.
pub fn obsidian_variables() -> String {
    let mut css = String::new();
    for (name, _) in TEXT_COLOURS {
        if name == "gray" {
            css.push_str("--text-muted:var(--c-gray);");
        } else {
            css.push_str(&format!("--color-{name}:var(--c-{name});"));
        }
    }
    css
}

/// Classes the renderer writes for a colour (`c-red`, `bg-red`), and the
/// only ones the sanitiser lets through.
pub fn is_palette_class(class: &str) -> bool {
    let name = class
        .strip_prefix("c-")
        .or_else(|| class.strip_prefix("bg-"))
        .or_else(|| class.strip_prefix("m-"));
    name.is_some_and(|name| TEXT_COLOURS.iter().any(|(n, _)| *n == name))
}

/// What a pair of colours must reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    /// WCAG AAA, for the page's own text.
    Aaa,
    /// WCAG AA, for a text colour the writer chose.
    Aa,
}

impl Bar {
    pub fn ratio(self) -> f64 {
        match self {
            Bar::Aaa => 7.0,
            Bar::Aa => 4.5,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ContrastPair {
    pub theme: Theme,
    pub dark_scheme: bool,
    pub foreground: String,
    pub surface: String,
    pub ratio: f64,
    pub bar: Bar,
}

/// Every foreground on every surface, for every theme and scheme.
pub fn contrast_pairs() -> Vec<ContrastPair> {
    let mut pairs = Vec::new();
    for theme in Theme::ALL {
        for (scheme_index, scheme) in theme.schemes().iter().enumerate() {
            let accents = scheme.accents();
            let mut foregrounds = vec![
                ("body".to_string(), scheme.text, Bar::Aaa),
                ("link".to_string(), accents.link, Bar::Aaa),
                ("caption".to_string(), accents.muted, Bar::Aaa),
                ("verse term".to_string(), accents.term, Bar::Aaa),
                ("verse name".to_string(), accents.name, Bar::Aaa),
                (
                    "verse cross-reference".to_string(),
                    accents.cross_reference,
                    Bar::Aaa,
                ),
            ];
            for (i, (name, _)) in TEXT_COLOURS.iter().enumerate() {
                foregrounds.push((format!("text {name}"), scheme.text_colour(i), Bar::Aa));
            }
            for (surface_name, surface) in scheme.surfaces() {
                for (foreground, colour, bar) in &foregrounds {
                    pairs.push(ContrastPair {
                        theme,
                        dark_scheme: scheme_index == 1,
                        foreground: foreground.clone(),
                        surface: surface_name.clone(),
                        ratio: contrast(*colour, surface),
                        bar: *bar,
                    });
                }
            }
            for (name, _) in HIGHLIGHT_COLOURS {
                pairs.push(ContrastPair {
                    theme,
                    dark_scheme: scheme_index == 1,
                    foreground: "highlighted text".to_string(),
                    surface: format!("{name} highlight"),
                    ratio: contrast(scheme.mark_text(), scheme.mark(name)),
                    bar: Bar::Aaa,
                });
            }
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luminance_and_contrast_match_wcag_reference_values() {
        assert!((contrast(Rgb(0, 0, 0), Rgb(255, 255, 255)) - 21.0).abs() < 1e-9);
        assert!((contrast(Rgb(1, 2, 3), Rgb(1, 2, 3)) - 1.0).abs() < 1e-9);
        // #767676 on white is the classic 4.54:1.
        assert!((contrast(Rgb::hex(0x767676), Rgb::hex(0xFFFFFF)) - 4.54).abs() < 0.01);
    }

    #[test]
    fn every_pair_reaches_its_bar_in_both_schemes() {
        let failures: Vec<String> = contrast_pairs()
            .into_iter()
            .filter(|p| p.ratio < p.bar.ratio())
            .map(|p| {
                format!(
                    "{} {} {} on {}: {:.2} < {}",
                    p.theme.name(),
                    if p.dark_scheme { "dark" } else { "light" },
                    p.foreground,
                    p.surface,
                    p.ratio,
                    p.bar.ratio()
                )
            })
            .collect();
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn the_ten_colours_reach_aaa_on_the_original_page() {
        // PAGES.md § 8: on white and on #1C1C1E all ten reach 7:1; only the
        // tinted papers (Calme, Tranquille) hold them to 4.5:1.
        for scheme in Theme::Original.schemes() {
            for (i, (name, _)) in TEXT_COLOURS.iter().enumerate() {
                let ratio = contrast(scheme.text_colour(i), scheme.page);
                assert!(ratio >= 7.0, "{name}: {ratio:.2}");
            }
        }
    }

    #[test]
    fn a_tint_never_moves_a_dark_page_towards_its_text() {
        for theme in Theme::ALL {
            for scheme in theme.schemes() {
                if !scheme.dark {
                    continue;
                }
                for (_, surface) in scheme.surfaces() {
                    assert!(contrast(scheme.text, surface) >= 7.0, "{}", theme.name());
                }
            }
        }
    }

    #[test]
    fn palette_classes_are_exactly_the_twenty() {
        assert!(is_palette_class("c-red"));
        assert!(is_palette_class("bg-gray"));
        assert!(!is_palette_class("c-teal"));
        assert!(!is_palette_class("red"));
        assert!(!is_palette_class("bg-"));
    }

    #[test]
    fn unknown_theme_names_fall_back_to_the_original() {
        assert_eq!(Theme::from_name(Some("Calme")), Theme::Calme);
        assert_eq!(Theme::from_name(Some("neon")), Theme::Original);
        assert_eq!(Theme::from_name(None), Theme::Original);
        for theme in Theme::ALL {
            assert_eq!(Theme::from_name(Some(theme.name())), theme);
        }
    }
}
