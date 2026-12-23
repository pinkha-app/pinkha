//! The CommonMark and GitHub Flavored Markdown specs through the vault codec:
//! the audit behind `VAULT-FORMAT.md` § 24, kept as a ratchet.
//!
//! `cargo test --test integration_markdown_spec -- --ignored --nocapture`
//! prints the table, and each example that is not read as the spec says.

mod markdown_support;
mod vault_support;

use std::collections::{BTreeMap, HashSet};

use markdown_support::{
    Example, commonmark, expected, file_of, github, holds_raw, read, read_shape, write,
};
use pinkha::infrastructure::vault::leaf_format::equivalence::leaf_difference;

/// How many examples of each section are read exactly as the spec says. A
/// change that makes one of these smaller is a regression; one that makes it
/// larger raises it here and in `VAULT-FORMAT.md` § 24.
const READ_AS_SPECIFIED: [(&str, &str, usize); 32] = [
    ("CommonMark", "ATX headings", 17),
    ("CommonMark", "Autolinks", 12),
    ("CommonMark", "Backslash escapes", 12),
    ("CommonMark", "Blank lines", 1),
    ("CommonMark", "Block quotes", 24),
    ("CommonMark", "Code spans", 21),
    ("CommonMark", "Emphasis and strong emphasis", 129),
    ("CommonMark", "Entity and numeric character references", 16),
    ("CommonMark", "Fenced code blocks", 29),
    ("CommonMark", "HTML blocks", 2),
    ("CommonMark", "Hard line breaks", 13),
    ("CommonMark", "Images", 21),
    ("CommonMark", "Indented code blocks", 12),
    ("CommonMark", "Inlines", 1),
    ("CommonMark", "Link reference definitions", 26),
    ("CommonMark", "Links", 82),
    ("CommonMark", "List items", 48),
    ("CommonMark", "Lists", 22),
    ("CommonMark", "Paragraphs", 8),
    ("CommonMark", "Precedence", 1),
    ("CommonMark", "Raw HTML", 1),
    ("CommonMark", "Setext headings", 26),
    ("CommonMark", "Soft line breaks", 2),
    ("CommonMark", "Tabs", 7),
    ("CommonMark", "Textual content", 3),
    ("CommonMark", "Thematic breaks", 19),
    ("GFM", "Autolinks", 11),
    ("GFM", "Disallowed Raw HTML", 0),
    ("GFM", "Footnotes", 2),
    ("GFM", "Strikethrough", 2),
    ("GFM", "Tables", 22),
    ("GFM", "Task list items", 2),
];

fn every_example() -> Vec<Example> {
    let mut all = commonmark();
    all.extend(github());
    all
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// As the spec says.
    Same,
    /// Kept as source text, whole or in part.
    Raw,
    /// Understood as something else than the spec says.
    Different,
}

fn reading(example: &Example) -> Reading {
    let blocks = read(&file_of(&example.markdown)).leaf.blocks;
    if holds_raw(&blocks) {
        Reading::Raw
    } else if read_shape(&blocks) == expected(&example.html) {
        Reading::Same
    } else {
        Reading::Different
    }
}

#[test]
fn every_example_is_written_back_byte_for_byte() {
    for example in every_example() {
        let file = file_of(&example.markdown);
        assert_eq!(
            write(&read(&file), true),
            file,
            "example {}",
            example.example
        );
    }
}

#[test]
fn every_example_survives_a_rewrite_from_nothing() {
    let failures: Vec<String> = every_example()
        .iter()
        .filter_map(|example| {
            let parsed = read(&file_of(&example.markdown));
            let again = read(&write(&parsed, false));
            leaf_difference(&parsed.leaf, &again.leaf, &HashSet::new())
                .map(|d| format!("{} {}: {d}", example.section, example.example))
        })
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn no_section_is_read_less_well_than_recorded() {
    let mut read = BTreeMap::new();
    for (spec, examples) in [("CommonMark", commonmark()), ("GFM", github())] {
        for example in examples {
            let same = reading(&example) == Reading::Same;
            *read.entry((spec, example.section)).or_insert(0) += usize::from(same);
        }
    }
    let recorded: BTreeMap<_, _> = READ_AS_SPECIFIED
        .iter()
        .map(|(spec, section, count)| ((*spec, section.to_string()), *count))
        .collect();
    let changed: Vec<String> = read
        .iter()
        .filter(|(section, count)| recorded.get(*section) != Some(*count))
        .map(|((spec, section), count)| format!("(\"{spec}\", \"{section}\", {count}),"))
        .collect();
    assert!(changed.is_empty(), "now read:\n{}", changed.join("\n"));
}

#[test]
#[ignore = "prints the audit table"]
fn audit() {
    for (name, examples) in [("CommonMark 0.31.2", commonmark()), ("GFM", github())] {
        let mut table: BTreeMap<String, [usize; 3]> = BTreeMap::new();
        for example in &examples {
            let outcome = reading(example);
            table.entry(example.section.clone()).or_default()[outcome as usize] += 1;
            if outcome != Reading::Same {
                let blocks = read(&file_of(&example.markdown)).leaf.blocks;
                println!(
                    "--- {} {} {outcome:?}\n{}\nexpected {}\nread     {}",
                    example.section,
                    example.example,
                    example.markdown,
                    expected(&example.html).replace('\n', ""),
                    read_shape(&blocks).replace('\n', ""),
                );
            }
        }
        println!("== {name}\n| Section | same | raw | different |");
        for (section, [same, raw, different]) in table {
            println!("| {section} | {same} | {raw} | {different} |");
        }
    }
}
