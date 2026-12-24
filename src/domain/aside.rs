//! What a leaf holds beside its text: comments, which only its author reads,
//! and notes written on the spot (`^[…]`).
//!
//! Whoever a leaf is published or sent to gets [`for_a_reader`] or
//! [`without_comments`] of it. Every way out goes through one of them, so that
//! no way out has to remember what a comment is.

use crate::domain::leaf::{
    Block, BlockContent, InlineStyle, InlineText, Leaf, footnote_labels, same_footnote,
};

const MARK: &str = "%%";

/// The text of a comment as `%%…%%` can hold it: no `%%` in it.
pub fn block_source(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '%' && chars.peek() == Some(&'%') {
            out.push(' ');
        }
    }
    out
}

/// [`block_source`] inside a text: on one line, and no `%` against the mark
/// that ends it.
pub fn inline_source(text: &str) -> String {
    let mut out = block_source(&text.replace(['\n', '\r'], " "));
    if out.ends_with('%') {
        out.push(' ');
    }
    out
}

/// `%%` at the start of a line opens a comment of several lines, unless the
/// line ends it.
pub fn opens_comment(line: &str) -> bool {
    line.trim_start_matches([' ', '\t'])
        .strip_prefix(MARK)
        .is_some_and(|rest| !rest.contains(MARK))
}

/// The line that ends the comment opened at `lines[at]`: the last one when
/// nothing does, as in Obsidian.
pub fn comment_end(lines: &[&str], at: usize) -> usize {
    (at + 1..lines.len())
        .find(|&k| lines[k].contains(MARK))
        .unwrap_or(lines.len().saturating_sub(1))
}

/// Markdown kept as source, without its comments: `%%…%%` and `<!-- … -->`.
/// One that nothing ends goes to the end.
fn source_without_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    loop {
        let next = [(MARK, MARK), ("<!--", "-->")]
            .into_iter()
            .filter_map(|(open, close)| rest.find(open).map(|at| (at, open, close)))
            .min();
        let Some((at, open, close)) = next else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..at]);
        let inside = &rest[at + open.len()..];
        rest = inside
            .find(close)
            .map_or("", |end| &inside[end + close.len()..]);
    }
}

/// A copy of the leaf that says nothing its author kept for themselves.
pub fn without_comments(leaf: &Leaf) -> Leaf {
    let mut leaf = leaf.clone();
    strip_runs(&mut leaf.title);
    leaf.blocks = strip_blocks(leaf.blocks);
    leaf
}

/// [`without_comments`], and its notes at its end like any footnote: what a
/// page or another app can show.
pub fn for_a_reader(leaf: &Leaf) -> Leaf {
    let mut leaf = without_comments(leaf);
    for run in &mut leaf.title {
        run.styles.retain(|style| *style != InlineStyle::Note);
    }
    let mut notes = Notes {
        used: footnote_labels(&leaf.blocks),
        blocks: Vec::new(),
    };
    notes.lift(&mut leaf.blocks);
    leaf.blocks.append(&mut notes.blocks);
    leaf
}

/// A title, or any text of one line, as others may read it.
pub fn plain_for_a_reader(runs: &[InlineText]) -> String {
    let mut runs = runs.to_vec();
    strip_runs(&mut runs);
    runs.iter().map(|run| run.content.as_str()).collect()
}

fn strip_runs(runs: &mut Vec<InlineText>) {
    for run in runs.iter_mut() {
        if run.styles.contains(&InlineStyle::Raw) {
            run.content = source_without_comments(&run.content);
        }
    }
    runs.retain(|run| !run.styles.contains(&InlineStyle::Comment) && !run.content.is_empty());
}

fn strip_blocks(blocks: Vec<Block>) -> Vec<Block> {
    blocks
        .into_iter()
        .flat_map(|mut block| {
            let children = strip_blocks(std::mem::take(&mut block.children));
            let is_only_a_comment = match &mut block.content {
                BlockContent::Comment { .. } => true,
                BlockContent::Raw { markdown } => {
                    *markdown = source_without_comments(markdown);
                    markdown.trim().is_empty()
                }
                BlockContent::Text(runs) => {
                    let said = runs.iter().any(|run| !run.content.trim().is_empty());
                    strip_runs(runs);
                    said && runs.iter().all(|run| run.content.trim().is_empty())
                }
                other => {
                    for runs in other.rich_texts_mut() {
                        strip_runs(runs);
                    }
                    false
                }
            };
            if is_only_a_comment {
                return children;
            }
            block.children = children;
            vec![block]
        })
        .collect()
}

struct Notes {
    used: Vec<String>,
    blocks: Vec<Block>,
}

impl Notes {
    fn lift(&mut self, blocks: &mut [Block]) {
        for block in blocks {
            for runs in block.content.rich_texts_mut() {
                self.lift_from(runs);
            }
            self.lift(&mut block.children);
        }
    }

    fn lift_from(&mut self, runs: &mut Vec<InlineText>) {
        let mut note: Vec<InlineText> = Vec::new();
        let mut kept = Vec::with_capacity(runs.len());
        for mut run in std::mem::take(runs) {
            if run.styles.contains(&InlineStyle::Note) {
                run.styles.retain(|style| *style != InlineStyle::Note);
                note.push(run);
            } else {
                kept.extend(self.mark_of(&mut note));
                kept.push(run);
            }
        }
        kept.extend(self.mark_of(&mut note));
        *runs = kept;
    }

    /// The mark of a note, which becomes a block.
    fn mark_of(&mut self, note: &mut Vec<InlineText>) -> Option<InlineText> {
        if note.is_empty() {
            return None;
        }
        let label = (1..)
            .map(|n: u32| n.to_string())
            .find(|label| !self.used.iter().any(|used| same_footnote(used, label)))?;
        self.used.push(label.clone());
        self.blocks.push(Block::new(BlockContent::Footnote {
            label: label.clone(),
            text: std::mem::take(note),
        }));
        Some(InlineText {
            content: label.clone(),
            styles: vec![InlineStyle::Footnote(label)],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(content: &str, styles: &[InlineStyle]) -> InlineText {
        InlineText {
            content: content.into(),
            styles: styles.to_vec(),
        }
    }

    #[test]
    fn a_comment_cannot_end_itself() {
        assert_eq!(block_source("a %%% b\n50%"), "a % % % b\n50%");
        assert_eq!(inline_source("a\n50%"), "a 50% ");
        assert_eq!(inline_source(&inline_source("%%")), inline_source("%%"));
    }

    #[test]
    fn source_loses_both_kinds_of_comments() {
        for (source, read) in [
            ("a %%b%% c <!-- d --> e", "a  c  e"),
            ("%% b <!-- %% c -->", " c -->"),
            ("a %%b", "a "),
            ("a <!-- b", "a "),
            ("50 % and 10 %", "50 % and 10 %"),
        ] {
            assert_eq!(source_without_comments(source), read);
        }
    }

    #[test]
    fn a_reader_gets_no_comment_and_every_note_as_a_footnote() {
        let mut comment = Block::new(BlockContent::Comment {
            text: "secret".into(),
        });
        comment.children = vec![Block::new(BlockContent::Text(vec![run("kept", &[])]))];
        let mut leaf = Leaf::new(vec![
            run("Title", &[]),
            run("secret", &[InlineStyle::Comment]),
        ]);
        leaf.blocks = vec![
            comment,
            Block::new(BlockContent::Text(vec![run(
                "secret",
                &[InlineStyle::Comment],
            )])),
            Block::new(BlockContent::Text(vec![
                run("Text", &[]),
                run("1", &[InlineStyle::Footnote("1".into())]),
                run("a ", &[InlineStyle::Note]),
                run("note", &[InlineStyle::Note, InlineStyle::Bold]),
                run(" on.", &[]),
            ])),
            Block::new(BlockContent::Text(vec![])),
            Block::new(BlockContent::Raw {
                markdown: "<div>%%secret%%</div>".into(),
            }),
        ];
        let read = for_a_reader(&leaf);
        assert!(
            !serde_json::to_string(&read)
                .expect("json")
                .contains("secret")
        );
        let contents: Vec<&BlockContent> = read.blocks.iter().map(|b| &b.content).collect();
        assert_eq!(contents.len(), 5, "{contents:?}");
        assert_eq!(
            *contents[2],
            BlockContent::Text(vec![]),
            "an empty line stays"
        );
        assert_eq!(
            *contents[4],
            BlockContent::Footnote {
                label: "2".into(),
                text: vec![run("a ", &[]), run("note", &[InlineStyle::Bold])],
            }
        );
    }
}
