//! The colours of a highlight: the usual one, and the six that Obsidian writes
//! as an emoji at the start of the text (`==🟢Done==`,
//! <https://help.obsidian.md/syntax>). A highlight has no other, or a vault
//! could not hold it.

use super::text_colour;

/// The name of the usual colour.
pub const DEFAULT: &str = "";

pub const HIGHLIGHT_COLOURS: [(&str, char); 6] = [
    ("red", '🔴'),
    ("orange", '🟠'),
    ("yellow", '🟡'),
    ("green", '🟢'),
    ("blue", '🔵'),
    ("purple", '🟣'),
];

/// The colour a name stands for: its own, or the nearest a highlight has.
pub fn canonical(name: &str) -> &'static str {
    match text_colour::canonical(name) {
        Some("pink") => "red",
        Some("brown") => "orange",
        Some("cyan") => "blue",
        Some(name) => HIGHLIGHT_COLOURS
            .iter()
            .find(|(known, _)| *known == name)
            .map_or(DEFAULT, |(known, _)| *known),
        None => DEFAULT,
    }
}

pub fn emoji_of(name: &str) -> Option<char> {
    HIGHLIGHT_COLOURS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, emoji)| *emoji)
}

pub fn from_emoji(c: char) -> Option<&'static str> {
    HIGHLIGHT_COLOURS
        .iter()
        .find(|(_, emoji)| *emoji == c)
        .map(|(name, _)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_leads_to_a_colour_a_highlight_has() {
        assert_eq!(canonical("rouge"), "red");
        assert_eq!(canonical("pink"), "red");
        assert_eq!(canonical("gray"), DEFAULT);
        assert_eq!(canonical("teal"), DEFAULT);
        for (name, emoji) in HIGHLIGHT_COLOURS {
            assert_eq!(canonical(name), name);
            assert_eq!(from_emoji(emoji), Some(name));
            assert_eq!(emoji_of(name), Some(emoji));
        }
    }
}
