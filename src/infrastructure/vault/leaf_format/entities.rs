//! HTML's named character references, which Markdown allows anywhere in text:
//! `&copy;` is ©. The table is the HTML standard's
//! (<https://html.spec.whatwg.org/entities.json>), a name and its code points
//! per line; the old forms without a `;` are not Markdown.

use std::collections::HashMap;
use std::sync::OnceLock;

static TABLE: &str = include_str!("entities.tsv");

/// The text `&name;` stands for.
pub(crate) fn named(name: &str) -> Option<&'static str> {
    static BY_NAME: OnceLock<HashMap<&str, String>> = OnceLock::new();
    BY_NAME
        .get_or_init(|| {
            TABLE
                .lines()
                .filter_map(|line| line.split_once('\t'))
                .map(|(name, points)| (name, text_of(points)))
                .collect()
        })
        .get(name)
        .map(String::as_str)
}

fn text_of(points: &str) -> String {
    points
        .split(' ')
        .filter_map(|hex| u32::from_str_radix(hex, 16).ok())
        .filter_map(char::from_u32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_those_of_html() {
        assert_eq!(named("copy"), Some("©"));
        assert_eq!(named("ouml"), Some("ö"));
        assert_eq!(named("ngE"), Some("≧\u{338}"), "two code points");
        assert_eq!(named("nbsp"), Some("\u{a0}"));
        assert_eq!(named("nope"), None);
        assert_eq!(TABLE.lines().count(), 2125);
    }
}
