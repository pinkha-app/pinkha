//! The ten colours of Pinkha and their names in the vault (`VAULT-FORMAT.md`
//! § 7.2, O1-B). Text colour is written as a span whose colour is an
//! Obsidian CSS variable, so it follows the light and dark themes.

/// Canonical name, other names read as it, the CSS colour written.
const PALETTE: [(&str, &[&str], &str); 10] = [
    ("red", &["rouge"], "var(--color-red)"),
    ("pink", &["rose"], "var(--color-pink)"),
    ("orange", &[], "var(--color-orange)"),
    ("yellow", &["jaune"], "var(--color-yellow)"),
    ("green", &["vert"], "var(--color-green)"),
    ("cyan", &["menthe", "mint"], "var(--color-cyan)"),
    ("blue", &["bleu"], "var(--color-blue)"),
    ("purple", &["violet"], "var(--color-purple)"),
    // Obsidian has no brown variable: Apple's light `systemBrown`, legible on both themes.
    ("brown", &["marron"], "#a2845e"),
    ("gray", &["gris"], "var(--text-muted)"),
];

/// The canonical English name of a colour (N4), or the name unchanged when
/// it is not one of the ten.
pub fn canonical(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    PALETTE
        .iter()
        .find(|(canonical, aliases, _)| *canonical == lower || aliases.contains(&lower.as_str()))
        .map_or_else(
            || name.to_string(),
            |(canonical, _, _)| canonical.to_string(),
        )
}

/// The CSS colour written for a canonical name, `None` off the palette.
pub fn css_for(canonical_name: &str) -> Option<&'static str> {
    PALETTE
        .iter()
        .find(|(name, _, _)| *name == canonical_name)
        .map(|(_, _, css)| *css)
}

/// The canonical name behind a CSS colour written by [`css_for`].
pub fn from_css(css: &str) -> Option<&'static str> {
    let css = css.trim();
    PALETTE
        .iter()
        .find(|(_, _, written)| written.eq_ignore_ascii_case(css))
        .map(|(name, _, _)| *name)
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
        for (name, _, _) in PALETTE {
            let css = css_for(name).expect("palette colour");
            assert_eq!(from_css(css), Some(name));
        }
        assert_eq!(css_for("teal"), None);
        assert_eq!(from_css("var(--color-teal)"), None);
    }
}
