//! The ten colours of Pinkha and their names in the vault (`VAULT-FORMAT.md`
//! § 7.2, O1-B). Text colour is written as a span whose colour is an
//! Obsidian CSS variable, so it follows the light and dark themes.

use crate::domain::text_colour;

/// The CSS colour written for each canonical name (`domain::text_colour`).
const PALETTE: [(&str, &str); 10] = [
    ("red", "var(--color-red)"),
    ("pink", "var(--color-pink)"),
    ("orange", "var(--color-orange)"),
    ("yellow", "var(--color-yellow)"),
    ("green", "var(--color-green)"),
    ("cyan", "var(--color-cyan)"),
    ("blue", "var(--color-blue)"),
    ("purple", "var(--color-purple)"),
    // Obsidian has no brown variable: Apple's light `systemBrown`, legible on both themes.
    ("brown", "#a2845e"),
    ("gray", "var(--text-muted)"),
];

/// The canonical English name of a colour (N4), or the name unchanged when
/// it is not one of the ten.
pub fn canonical(name: &str) -> String {
    text_colour::canonical(name).map_or_else(|| name.to_string(), str::to_string)
}

/// The CSS colour written for a canonical name, `None` off the palette.
pub fn css_for(canonical_name: &str) -> Option<&'static str> {
    PALETTE
        .iter()
        .find(|(name, _)| *name == canonical_name)
        .map(|(_, css)| *css)
}

/// The canonical name behind a CSS colour written by [`css_for`].
pub fn from_css(css: &str) -> Option<&'static str> {
    let css = css.trim();
    PALETTE
        .iter()
        .find(|(_, written)| written.eq_ignore_ascii_case(css))
        .map(|(name, _)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_and_english_names_meet_on_the_canonical_one() {
        assert_eq!(canonical("rouge"), "red");
        assert_eq!(canonical("Menthe"), "cyan");
        assert_eq!(canonical("mint"), "cyan");
        assert_eq!(canonical("orange"), "orange");
        assert_eq!(canonical("teal"), "teal");
    }

    #[test]
    fn css_round_trips_for_the_ten_colours() {
        for (name, _) in PALETTE {
            let css = css_for(name).expect("palette colour");
            assert_eq!(from_css(css), Some(name));
        }
        assert_eq!(css_for("teal"), None);
        assert_eq!(from_css("var(--color-teal)"), None);
    }

    #[test]
    fn every_domain_colour_has_a_css_colour() {
        for (name, _) in text_colour::TEXT_COLOURS {
            assert!(css_for(name).is_some(), "{name}");
        }
    }
}
