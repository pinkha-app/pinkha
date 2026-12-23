//! The ten text colours of Pinkha, by name. How each one looks is up to the
//! renderer (UIKit, the vault's CSS variables, a published page); which names
//! exist, and which other names read as them, is decided here once.

/// Canonical English names, in palette order, with the other names that read
/// as each one (French names, older names).
pub const TEXT_COLOURS: [(&str, &[&str]); 10] = [
    ("red", &["rouge"]),
    ("pink", &["rose"]),
    ("orange", &[]),
    ("yellow", &["jaune"]),
    ("green", &["vert"]),
    ("cyan", &["menthe", "mint"]),
    ("blue", &["bleu"]),
    ("purple", &["violet"]),
    ("brown", &["marron"]),
    ("gray", &["gris"]),
];

/// The canonical name of a colour, case and surrounding spaces ignored;
/// `None` when the name is not one of the ten.
pub fn canonical(name: &str) -> Option<&'static str> {
    let lower = name.trim().to_lowercase();
    TEXT_COLOURS
        .iter()
        .find(|(canonical, aliases)| *canonical == lower || aliases.contains(&lower.as_str()))
        .map(|(canonical, _)| *canonical)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_and_case_meet_on_the_canonical_name() {
        assert_eq!(canonical("rouge"), Some("red"));
        assert_eq!(canonical(" Menthe "), Some("cyan"));
        assert_eq!(canonical("GRAY"), Some("gray"));
        assert_eq!(canonical("teal"), None);
        for (name, _) in TEXT_COLOURS {
            assert_eq!(canonical(name), Some(name));
        }
    }
}
