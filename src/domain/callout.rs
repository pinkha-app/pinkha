//! Callouts: a box with a type, a title and the blocks it holds
//! (<https://help.obsidian.md/callouts>). The types and their other names are
//! those of Obsidian; any other name is kept and shown as a note.

use serde::{Deserialize, Serialize};

/// Whether the blocks of a callout can be hidden, and how it opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CalloutFold {
    /// Always shown.
    #[default]
    Fixed,
    Open,
    Closed,
}

/// The types, with the names that read as each one.
pub const CALLOUT_TYPES: [(&str, &[&str]); 13] = [
    ("note", &[]),
    ("abstract", &["summary", "tldr"]),
    ("info", &[]),
    ("todo", &[]),
    ("tip", &["hint", "important"]),
    ("success", &["check", "done"]),
    ("question", &["help", "faq"]),
    ("warning", &["caution", "attention"]),
    ("failure", &["fail", "missing"]),
    ("danger", &["error"]),
    ("bug", &[]),
    ("example", &[]),
    ("quote", &["cite"]),
];

/// The type a callout is shown as. What follows a `|` is for the themes of
/// Obsidian, and an unknown name is a note.
pub fn shown_as(kind: &str) -> &'static str {
    let name = kind
        .split('|')
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    CALLOUT_TYPES
        .iter()
        .find(|(known, others)| *known == name || others.contains(&name.as_str()))
        .map_or("note", |(known, _)| *known)
}

/// How a type looks: the name of its colour (`domain::text_colour`), and an
/// emoji for where the app's own symbols cannot go.
pub fn look(kind: &str) -> (&'static str, &'static str) {
    match shown_as(kind) {
        "abstract" => ("cyan", "📋"),
        "info" => ("blue", "ℹ️"),
        "todo" => ("blue", "☑️"),
        "tip" => ("cyan", "💡"),
        "success" => ("green", "✅"),
        "question" => ("orange", "❓"),
        "warning" => ("orange", "⚠️"),
        "failure" => ("red", "❌"),
        "danger" => ("red", "⚡"),
        "bug" => ("red", "🐞"),
        "example" => ("purple", "📑"),
        "quote" => ("gray", "💬"),
        _ => ("blue", "📝"),
    }
}

/// What stands for the title of a callout that has none: its own name.
pub fn default_title(kind: &str) -> String {
    let name = kind.split('|').next().unwrap_or_default().trim();
    let mut letters = name.chars();
    letters
        .next()
        .map(|first| {
            first
                .to_uppercase()
                .chain(letters.flat_map(char::to_lowercase))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_leads_to_the_type_it_is_shown_as() {
        assert_eq!(shown_as("TLDR"), "abstract");
        assert_eq!(shown_as("warning|left"), "warning");
        assert_eq!(shown_as("my-own"), "note");
        assert_eq!(default_title("faq"), "Faq");
        assert_eq!(default_title("my-own"), "My-own");
    }
}
