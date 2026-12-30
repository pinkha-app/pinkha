//! The page's one `<style>` element: the theme's colours in both schemes,
//! and the reader settings as CSS.
//!
//! The leaf's own appearance choice (`theme_appearance`: force light, force
//! dark) is deliberately not applied: on the web the reader's system setting
//! decides, because a reader who needs dark mode must always get it.

use crate::domain::leaf::ReaderSettings;

use super::Medium;
use super::palette::{self, MONO_STACK, PAPER, SANS_STACK, Theme};

/// A number for CSS: at most three decimals, no trailing zeros, so the same
/// setting always writes the same bytes.
fn number(value: f64) -> String {
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

/// The reader's chosen family first, the theme's stack behind it.
fn font_stack(theme: Theme, family: Option<&str>) -> String {
    let theme_stack = theme.font_stack();
    let chosen = match family.map(str::trim) {
        Some("Athelas") => "Athelas, \"Iowan Old Style\", Georgia, serif",
        Some("Avenir Next") => "\"Avenir Next\", Avenir, \"Segoe UI\", system-ui, sans-serif",
        Some("Charter") => {
            "Charter, \"Bitstream Charter\", \"Sitka Text\", Cambria, Georgia, serif"
        }
        Some("Georgia") => "Georgia, \"Times New Roman\", serif",
        Some("Iowan Old Style") => "\"Iowan Old Style\", \"Palatino Linotype\", Georgia, serif",
        Some("Palatino") => "Palatino, \"Palatino Linotype\", \"Book Antiqua\", Georgia, serif",
        Some("System") => SANS_STACK,
        Some("Newsreader") => Theme::Tranquille.font_stack(),
        Some("Playfair Display") => Theme::Calme.font_stack(),
        _ => return theme_stack.to_string(),
    };
    chosen.to_string()
}

pub fn stylesheet(theme: Theme, settings: Option<&ReaderSettings>, medium: Medium) -> String {
    let defaults = ReaderSettings::default();
    let s = settings.unwrap_or(&defaults);
    let custom = s.custom_layout_enabled;
    let font_scale = if s.font_scale.is_finite() {
        f64::from(s.font_scale).clamp(0.7, 1.6)
    } else {
        1.0
    };
    // `lineHeightMultiple` multiplies the font's own line height (~1.2 em).
    let line_height = if custom && s.line_spacing.is_finite() {
        (1.2 * s.line_spacing).clamp(1.2, 2.9)
    } else {
        1.6
    };
    let gap = if custom && s.paragraph_spacing.is_finite() {
        s.paragraph_spacing.clamp(0.0, 1.5)
    } else {
        0.6
    };
    let clamp_or_zero = |v: f64, lo: f64, hi: f64| {
        if custom && v.is_finite() {
            v.clamp(lo, hi)
        } else {
            0.0
        }
    };
    let letter = clamp_or_zero(s.letter_spacing, -0.05, 0.2);
    let word = clamp_or_zero(s.word_spacing, -0.1, 0.3);
    // The app pads 16 pt + margin × 120 pt on each side.
    let margin = clamp_or_zero(s.margin_scale, 0.0, 0.6) * 120.0;
    let weight = if s.bold || theme.bold() { 700 } else { 400 };
    let strong_weight = if weight == 700 { 900 } else { 700 };
    let align = if s.justify { "justify" } else { "start" };

    let [light, dark] = match medium {
        Medium::Web => theme.schemes(),
        Medium::Paper => [PAPER; 2],
    };
    let mut css = String::new();
    css.push_str(&format!(
        ":root{{color-scheme:{};{}{}}}",
        if light.dark { "dark" } else { "light" },
        light.css_variables(),
        palette::obsidian_variables()
    ));
    if medium == Medium::Web {
        css.push_str(&format!(
            "@media (prefers-color-scheme: dark){{:root{{color-scheme:dark;{}}}}}",
            dark.css_variables()
        ));
    }
    css.push_str(&format!(
        "*,*::before,*::after{{box-sizing:border-box}}\
html{{background:var(--page);color:var(--text);-webkit-text-size-adjust:100%;text-size-adjust:100%}}\
body{{margin:0;font-family:{font};font-size:{size}rem;line-height:{lh};font-weight:{weight};\
letter-spacing:{letter}em;word-spacing:{word}em;overflow-wrap:break-word;--gap:{gap}em}}\
main{{max-width:44rem;margin:0 auto;padding:2.5rem calc(1rem + {margin}px) 3rem}}\
strong,b{{font-weight:{strong_weight}}}\
p,li,.callout-text,blockquote{{text-align:{align};hyphens:{hyphens}}}\
.cover{{display:block;width:100%;max-height:45vh;object-fit:cover;border-radius:.75rem;margin:0 0 1.5rem}}\
.icon{{font-size:3.2rem;line-height:1;margin:0 0 .75rem}}\
.icon-image{{width:4rem;height:4rem;object-fit:cover;border-radius:.6rem}}\
h1,h2,h3,h4,h5,h6{{line-height:1.25;font-weight:{strong_weight};margin:calc(var(--gap) + .6em) 0 var(--gap)}}\
h1.title{{font-size:2.3em;margin-top:0}}h2{{font-size:2em}}h3{{font-size:1.75em}}h4{{font-size:1.52em}}\
h5{{font-size:1.32em}}h6{{font-size:1.15em}}h6.level-6{{font-size:1em}}\
p,ul,ol,blockquote,pre,figure,hr,.callout,.verse,.placeholder,.subpage,.embed,.raw{{margin:0 0 var(--gap)}}\
ul,ol{{padding-inline-start:1.6em}}li{{margin:0 0 calc(var(--gap) / 2)}}li::marker{{color:var(--muted)}}\
li>ul,li>ol{{margin:calc(var(--gap) / 2) 0 0}}\
.children{{padding-inline-start:1.6em}}\
a{{color:var(--link);text-decoration:underline;text-decoration-thickness:.08em;text-underline-offset:.16em}}\
a:focus-visible{{outline:3px solid var(--link);outline-offset:2px;border-radius:2px}}\
blockquote{{margin-inline:0;padding-inline-start:1em;border-inline-start:.22em solid var(--muted)}}\
.panel{{margin:0 0 var(--gap);background:var(--surface);padding:.85em 1em .1em;border-radius:.65em;border-inline-start:.35rem solid var(--text)}}\
.panel-title{{font-weight:{strong_weight};font-size:1.08em;margin:0 0 .75em}}summary.panel-title{{cursor:pointer}}\
.callout{{display:flex;gap:.65em;align-items:flex-start;background:var(--surface);padding:.85em 1em;border-radius:.65em}}\
.callout-icon{{flex:none;line-height:inherit}}.callout-text{{flex:1;min-width:0}}\
pre{{background:var(--surface);padding:.9em 1em;border-radius:.6em;overflow-x:auto;white-space:pre-wrap;\
font-family:{mono};font-size:.86em;line-height:1.5;text-align:left}}\
code,kbd,samp{{font-family:{mono};font-size:.92em}}\
:not(pre)>code{{background:var(--surface);padding:.08em .32em;border-radius:.3em;white-space:break-spaces}}\
hr{{border:0;border-top:2px solid var(--muted);opacity:.5;margin:calc(var(--gap) + .6em) 0}}\
.todo{{list-style:none;padding-inline-start:0}}.todo li{{display:flex;gap:.55em;align-items:flex-start}}\
.todo .todo{{padding-inline-start:1.6em}}\
.box{{flex:none;display:inline-flex;align-items:center;justify-content:center;width:1.05em;height:1.05em;\
margin-top:.28em;border:2px solid currentColor;border-radius:.28em;font-size:.95em;line-height:1}}\
.done>.todo-body>.todo-text{{text-decoration:line-through;color:var(--muted)}}\
.todo-body{{flex:1;min-width:0}}\
figure{{margin-inline:0}}figure.image img{{display:block;max-width:100%;height:auto;max-height:80vh;object-fit:contain;margin-inline:auto;border-radius:.5em}}\
.w-small img{{width:33.333%}}.w-medium img{{width:66.667%}}.w-full img{{width:100%}}\
figcaption{{color:var(--muted);font-size:.9em;margin-top:.45em}}\
.verse{{background:var(--surface);border-inline-start:.25em solid var(--c-brown);padding:.85em 1em;border-radius:.6em}}\
.verse-label{{font-weight:{strong_weight};margin:0 0 .4em;color:var(--text);font-size:1em}}\
.verse-attribution{{font-weight:{weight};color:var(--muted)}}\
.verse-text{{margin:0 0 .5em}}.verse-n{{font-size:.72em;vertical-align:super;line-height:0;color:var(--muted);margin-inline-end:.15em}}\
.term{{color:var(--term)}}.name{{color:var(--name)}}.xref{{color:var(--xref)}}\
.gloss{{display:inline}}.gloss>summary{{display:inline;cursor:pointer;color:var(--muted);list-style:none}}\
.gloss>summary::-webkit-details-marker{{display:none}}.gloss[open]>summary{{margin-inline-end:.3em}}\
.gloss-text{{color:var(--muted);font-size:.92em}}\
.verse-source{{margin:0;font-size:.92em}}\
.placeholder{{color:var(--muted);border:2px dashed var(--muted);border-radius:.6em;padding:.6em 1em}}\
.raw{{white-space:pre-wrap}}\
.footnotes{{margin-top:calc(var(--gap) * 2)}}sup{{font-size:.85em;line-height:0}}sup a{{padding:0 .15em}}\
.footnotes li:target{{background:var(--bg-yellow)}}\
.table{{overflow-x:auto;margin:0 0 var(--gap)}}.table:focus-visible{{outline:3px solid var(--link);outline-offset:2px}}\
table{{border-collapse:collapse;min-width:100%}}\
th,td{{border:1px solid var(--muted);padding:.5em .75em;text-align:start;vertical-align:top;min-width:6em}}\
th{{background:var(--surface);font-weight:{strong_weight}}}\
.left{{text-align:left}}.center{{text-align:center}}.right{{text-align:right}}\
math{{font-family:\"STIX Two Math\",\"Cambria Math\",\"Latin Modern Math\",math;font-size:1.12em}}\
.formula{{overflow-x:auto;margin:0 0 var(--gap);padding:.4em 0;text-align:center}}.formula math{{font-size:1.4em}}\
.diagram .frame{{overflow-x:auto}}.diagram img{{display:block;height:auto;margin-inline:auto}}\
.diagram summary{{display:block;cursor:pointer;padding:.5em 0;font-weight:600}}.diagram summary::before{{content:\"▸ \"}}.diagram [open]>summary::before{{content:\"▾ \"}}\
.diagram .frame:focus-visible,.formula:focus-visible{{outline:3px solid var(--link);outline-offset:2px}}mtd{{padding:.5ex .5em}}\
mark{{background:var(--m-yellow);border-radius:.2em;padding:.05em .15em}}mark,mark *{{color:var(--m-text)}}\
footer{{max-width:44rem;margin:0 auto;padding:0 calc(1rem + {margin}px) 3rem;color:var(--muted);font-size:.85em}}",
        font = font_stack(theme, s.font_family.as_deref()),
        size = number(1.125 * font_scale),
        lh = number(line_height),
        letter = number(letter),
        word = number(word),
        gap = number(gap),
        margin = number(margin),
        mono = MONO_STACK,
        hyphens = if s.justify { "auto" } else { "manual" },
    ));
    for (name, _) in crate::domain::text_colour::TEXT_COLOURS {
        css.push_str(&format!(
            ".c-{name}{{color:var(--c-{name})}}.bg-{name}{{background:var(--bg-{name});padding:.35em .6em;border-radius:.4em}}"
        ));
    }
    for (name, _) in crate::domain::text_colour::TEXT_COLOURS {
        css.push_str(&format!(".panel-{name}{{border-color:var(--c-{name})}}"));
    }
    for (name, _) in crate::domain::highlight::HIGHLIGHT_COLOURS {
        css.push_str(&format!("mark.m-{name}{{background:var(--m-{name})}}"));
    }
    if medium == Medium::Paper {
        css.push_str(ON_PAPER);
    }
    css
}

/// Pages are cut between blocks or lines, and nothing scrolls. A picture
/// leaves room for its caption.
const ON_PAPER: &str = "html{-webkit-print-color-adjust:exact;print-color-adjust:exact}\
main{max-width:none;padding:0}p,li,blockquote{orphans:2;widows:2}\
h1,h2,h3,h4,h5,h6,.panel-title,.verse-label{break-after:avoid}\
figure,tr,pre,hr,.callout,.formula,.subpage,.embed,.placeholder{break-inside:avoid}\
thead{display:table-header-group}\
.table,.formula,.diagram .frame{overflow:visible}th,td{min-width:0;overflow-wrap:anywhere}\
figure.image img{max-height:36rem}.cover{max-height:16rem}\
.diagram img{max-width:100%!important;max-height:38rem;width:auto}.diagram details,.verse-source{display:none}\
.subpage{border:1px solid var(--muted);border-radius:.6em;padding:.6em 1em}";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_the_same_way_every_time() {
        assert_eq!(number(1.0), "1");
        assert_eq!(number(1.125), "1.125");
        assert_eq!(number(0.6000000001), "0.6");
        assert_eq!(number(-0.0), "0");
    }

    #[test]
    fn spacing_follows_the_custom_layout_switch_and_justify_does_not() {
        let mut s = ReaderSettings {
            line_spacing: 2.0,
            paragraph_spacing: 1.2,
            letter_spacing: 0.1,
            justify: true,
            ..ReaderSettings::default()
        };
        let off = stylesheet(Theme::Original, Some(&s), Medium::Web);
        assert!(off.contains("line-height:1.6;"));
        assert!(off.contains("--gap:0.6em"));
        assert!(off.contains("letter-spacing:0em"));
        assert!(off.contains("text-align:justify"));
        s.custom_layout_enabled = true;
        let on = stylesheet(Theme::Original, Some(&s), Medium::Web);
        assert!(on.contains("line-height:2.4;"));
        assert!(on.contains("--gap:1.2em"));
        assert!(on.contains("letter-spacing:0.1em"));
    }

    #[test]
    fn font_scale_is_clamped_and_bold_raises_the_weight() {
        let s = ReaderSettings {
            font_scale: 9.0,
            bold: true,
            ..ReaderSettings::default()
        };
        let css = stylesheet(Theme::Original, Some(&s), Medium::Web);
        assert!(css.contains("font-size:1.8rem"));
        assert!(css.contains("font-weight:700"));
        let s = ReaderSettings {
            font_scale: f32::NAN,
            ..ReaderSettings::default()
        };
        assert!(stylesheet(Theme::Original, Some(&s), Medium::Web).contains("font-size:1.125rem"));
    }

    #[test]
    fn the_reader_family_goes_first_and_unknown_families_are_ignored() {
        assert!(font_stack(Theme::Calme, Some("Georgia")).starts_with("Georgia"));
        assert_eq!(
            font_stack(Theme::Papier, Some("\"}</style>")),
            Theme::Papier.font_stack()
        );
        assert_eq!(font_stack(Theme::Original, None), SANS_STACK);
    }

    /// A callout once shared `.box` with the to-do's square, and took its size.
    #[test]
    fn no_class_is_styled_twice() {
        let css = stylesheet(Theme::Original, None, Medium::Web);
        for class in [".box{", ".panel{", ".callout{"] {
            let rule = |css: &str| css.matches(&format!("}}{class}")).count();
            assert_eq!(rule(&css), 1, "{class}");
        }
    }

    #[test]
    fn both_schemes_are_present_and_nothing_is_fetched() {
        for theme in Theme::ALL {
            let css = stylesheet(theme, None, Medium::Web);
            assert!(css.contains("@media (prefers-color-scheme: dark)"));
            assert!(!css.contains("url("));
            assert!(!css.contains("@import"));
            assert!(!css.contains("@font-face"));
            assert!(!css.contains("</"));
        }
    }

    #[test]
    fn paper_is_light_whatever_the_theme() {
        for theme in Theme::ALL {
            let css = stylesheet(theme, None, Medium::Paper);
            assert!(!css.contains("prefers-color-scheme"));
            assert!(css.contains(&PAPER.css_variables()));
            assert!(css.contains("break-inside:avoid"));
        }
    }
}
