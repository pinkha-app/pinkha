//! Tags: `#idea`, `#work/notes`, written in the text of a leaf.
//!
//! A tag is text and nothing else: what makes one is decided here, by the
//! rules of Obsidian (<https://help.obsidian.md/tags>), and the search, the
//! vault's index and the editor all ask this module.

use std::collections::BTreeMap;

use super::leaf::{Block, InlineStyle, InlineText};

/// A tag in a text: its place, in characters, `#` included, and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagSpan {
    pub start: usize,
    pub length: usize,
    pub name: String,
}

/// The tags of a text, in order.
pub fn tags_in(text: &str) -> Vec<TagSpan> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        match tag_at(&chars, at) {
            Some(name) => {
                let length = name.chars().count() + 1;
                found.push(TagSpan {
                    start: at,
                    length,
                    name,
                });
                at += length;
            }
            None => at += 1,
        }
    }
    found
}

/// The name of the tag whose `#` is at `at`: after a blank or at the start,
/// and not only digits (`#1984` is a number).
pub fn tag_at(chars: &[char], at: usize) -> Option<String> {
    let follows_blank = at
        .checked_sub(1)
        .is_none_or(|before| chars[before].is_whitespace());
    if chars.get(at) != Some(&'#') || !follows_blank {
        return None;
    }
    let name: String = chars[at + 1..]
        .iter()
        .take_while(|c| is_tag_char(**c))
        .collect();
    let is_a_word = name.chars().any(|c| !c.is_ascii_digit() && c != '/');
    is_a_word.then_some(name)
}

/// Letters, digits, `_`, `-`, `/`, and any sign that is not punctuation.
fn is_tag_char(c: char) -> bool {
    let is_punctuation = c.is_ascii_punctuation() && !matches!(c, '_' | '-' | '/')
        || matches!(c, '\u{2000}'..='\u{206f}' | '\u{2e00}'..='\u{2e7f}' | '«' | '»');
    !c.is_whitespace() && !c.is_control() && !is_punctuation
}

/// A name with neither its `#` nor a slash at its ends.
pub fn canonical(name: &str) -> &str {
    name.trim().trim_start_matches('#').trim_matches('/')
}

/// Whether `tag` is `wanted` or nested in it, whatever their case.
pub fn is_within(tag: &str, wanted: &str) -> bool {
    let (tag, wanted) = (key(tag), key(wanted));
    tag == wanted || tag.starts_with(&format!("{wanted}/"))
}

fn key(name: &str) -> String {
    canonical(name).to_lowercase()
}

/// The tags written in a leaf, each once, in the order they come. Code, links
/// and sources have none.
pub fn tags_of(blocks: &[Block]) -> Vec<String> {
    fn gather(blocks: &[Block], found: &mut Vec<String>) {
        for block in blocks {
            for runs in block.content.rich_texts() {
                let names = tags_in(&text_with_tags(runs))
                    .into_iter()
                    .map(|tag| tag.name);
                for name in names {
                    if !found.iter().any(|known| key(known) == key(&name)) {
                        found.push(name);
                    }
                }
            }
            gather(&block.children, found);
        }
    }
    let mut found = Vec::new();
    gather(blocks, &mut found);
    found
}

/// The runs as one text where only those that can hold a tag are readable.
fn text_with_tags(runs: &[InlineText]) -> String {
    runs.iter()
        .map(|run| {
            let is_other = run.styles.iter().any(|style| {
                matches!(
                    style,
                    InlineStyle::Code
                        | InlineStyle::Raw
                        | InlineStyle::Comment
                        | InlineStyle::Link(_)
                        | InlineStyle::Image(_)
                        | InlineStyle::Footnote(_)
                )
            });
            if is_other {
                "`".repeat(run.content.chars().count())
            } else {
                run.content.clone()
            }
        })
        .collect()
}

/// A tag of the library, and how many leaves have it or one nested in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagCount {
    pub name: String,
    pub leaves: usize,
}

/// Every tag of the leaves given by their tags, parents included, by name.
/// Each is spelt as it was first met.
pub fn count(tags_by_leaf: &[Vec<String>]) -> Vec<TagCount> {
    let mut counts: BTreeMap<String, TagCount> = BTreeMap::new();
    for tags in tags_by_leaf {
        let mut own: BTreeMap<String, String> = BTreeMap::new();
        for tag in tags {
            let name = canonical(tag);
            for (end, _) in name.match_indices('/').chain([(name.len(), "")]) {
                own.entry(key(&name[..end]))
                    .or_insert_with(|| name[..end].to_string());
            }
        }
        for (key, name) in own.into_iter().filter(|(key, _)| !key.is_empty()) {
            counts
                .entry(key)
                .or_insert(TagCount { name, leaves: 0 })
                .leaves += 1;
        }
    }
    counts.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::leaf::BlockContent;

    fn names(text: &str) -> Vec<String> {
        tags_in(text).into_iter().map(|tag| tag.name).collect()
    }

    #[test]
    fn a_tag_is_a_word_after_a_hash() {
        assert_eq!(
            names("#idea, #work/notes. #É-2_x"),
            ["idea", "work/notes", "É-2_x"]
        );
        assert_eq!(names("#y1984 #🌱 #שלום"), ["y1984", "🌱", "שלום"]);
        for text in ["# title", "#1984", "c#sharp", "(#x)", "#", "#/", "a#b"] {
            assert_eq!(names(text), Vec::<String>::new(), "{text}");
        }
        let tag = &tags_in("é #b")[0];
        assert_eq!((tag.start, tag.length), (2, 2));
    }

    #[test]
    fn code_and_links_hold_no_tag() {
        let run = |content: &str, styles: Vec<InlineStyle>| InlineText {
            content: content.into(),
            styles,
        };
        let block = Block::new(BlockContent::Text(vec![
            run("#a ", vec![]),
            run("#b", vec![InlineStyle::Code]),
            run(" #", vec![]),
            run("c", vec![InlineStyle::Bold]),
            run(" #A", vec![]),
        ]));
        assert_eq!(tags_of(&[block]), ["a", "c"]);
    }

    #[test]
    fn a_parent_counts_the_leaves_of_its_children_once() {
        let counts = count(&[
            vec!["work/a".into(), "work/b".into()],
            vec!["Work".into(), "x".into()],
        ]);
        let told: Vec<_> = counts.iter().map(|t| (t.name.as_str(), t.leaves)).collect();
        assert_eq!(told, [("work", 2), ("work/a", 1), ("work/b", 1), ("x", 1)]);
        assert!(is_within("Work/a", "#work"));
        assert!(!is_within("worker", "work"));
    }
}
