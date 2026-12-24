// ── Bear Markdown → Pinkha domain types ──────────────────────────────────────
//
// The Markdown of a Bear note or of a Craft TextBundle is read as a file of the
// vault is; what these apps do their own way is settled around that reading.

use chrono::{DateTime, TimeZone, Utc};

use crate::domain::leaf::{Block, BlockContent, InlineStyle, InlineText, is_web_address};
use crate::infrastructure::vault::leaf_format::read_fragment;

/// Number of seconds between the Core Data epoch (2001-01-01) and
/// the Unix epoch (1970-01-01).
const CORE_DATA_EPOCH_OFFSET: f64 = 978_307_200.0;

/// Converts a Bear Core Data timestamp to an ISO 8601 date string ("YYYY-MM-DD").
pub fn bear_date_to_iso(timestamp: f64) -> String {
    let unix_secs = timestamp + CORE_DATA_EPOCH_OFFSET;
    let dt: DateTime<Utc> = Utc
        .timestamp_opt(unix_secs as i64, 0)
        .single()
        .unwrap_or_else(Utc::now);
    dt.format("%Y-%m-%d").to_string()
}

/// The blocks of a note's body, without its first line when that is its title:
/// the leaf has it already.
pub fn parse_note_blocks(text: &str) -> Vec<Block> {
    let body = match text.split_once('\n') {
        Some((first, rest)) if first.starts_with("# ") => rest,
        None if text.starts_with("# ") => "",
        _ => text,
    };
    read_fragment(&without_underlined_headings(body.trim_start()))
        .into_iter()
        .flat_map(|mut block| {
            settle(&mut block);
            one_block_a_line(block)
        })
        .collect()
}

/// These apps have no `Title` over `---`: a rule under a text is a rule.
fn without_underlined_headings(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut is_code = false;
    for line in text.lines() {
        let bare = line.trim();
        is_code ^= bare.starts_with("```") || bare.starts_with("~~~");
        let is_rule = bare
            .chars()
            .next()
            .is_some_and(|c| matches!(c, '-' | '=') && bare.chars().all(|other| other == c));
        if is_rule && !is_code {
            out.push("");
        }
        out.push(line);
    }
    out.join("\n")
}

/// What only a vault gives a meaning to is ordinary text here: a `#tag`, a
/// `[[name]]`, a `%%comment%%` that Bear always showed, a picture whose file did not come with the note.
fn settle(block: &mut Block) {
    let source = match &block.content {
        BlockContent::Raw { markdown } if markdown.trim_start_matches('!').starts_with("[[") => {
            Some(markdown.clone())
        }
        BlockContent::Image { file, caption, .. } if !is_web_address(file) => {
            Some(picture_source(&text_of(caption), file))
        }
        BlockContent::Comment { text } => Some(format!("%%\n{text}\n%%")),
        _ => None,
    };
    if let Some(source) = source {
        block.content = BlockContent::Text(vec![plain(source)]);
    }
    for run in block.content.rich_texts_mut().into_iter().flatten() {
        let missing = run.styles.iter().find_map(|style| match style {
            InlineStyle::Image(file) if !is_web_address(file) => Some(file.clone()),
            _ => None,
        });
        if let Some(file) = missing {
            *run = plain(picture_source(&run.content, &file));
        }
        if run.styles.contains(&InlineStyle::Comment) {
            *run = plain(format!("%%{}%%", run.content));
        }
        run.styles.retain(|style| *style != InlineStyle::Raw);
    }
    block.children.iter_mut().for_each(settle);
}

fn picture_source(description: &str, file: &str) -> String {
    format!("![{description}]({file})")
}

fn text_of(runs: &[InlineText]) -> String {
    runs.iter().map(|run| run.content.as_str()).collect()
}

fn plain(content: String) -> InlineText {
    InlineText {
        content,
        styles: Vec::new(),
    }
}

/// A line is a paragraph in these apps, not a break inside one.
fn one_block_a_line(block: Block) -> Vec<Block> {
    let BlockContent::Text(runs) = &block.content else {
        return vec![block];
    };
    let mut lines: Vec<Vec<InlineText>> = vec![Vec::new()];
    for run in runs {
        for (k, part) in run.content.split('\n').enumerate() {
            if k > 0 {
                lines.push(Vec::new());
            }
            if let (Some(line), false) = (lines.last_mut(), part.is_empty()) {
                line.push(InlineText {
                    content: part.to_string(),
                    styles: run.styles.clone(),
                });
            }
        }
    }
    if lines.len() == 1 {
        return vec![block];
    }
    lines
        .into_iter()
        .filter(|line| !line.is_empty())
        .map(|line| Block::new(BlockContent::Text(line)))
        .collect()
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_skips_title_heading() {
        let text = "# My Note\nSome text";
        let blocks = parse_note_blocks(text);
        assert_eq!(blocks.len(), 1);
        assert!(matches!(&blocks[0].content, BlockContent::Text(_)));
    }

    #[test]
    fn test_parse_headings() {
        let text = "## Section\n### Sub";
        let blocks = parse_note_blocks(text);
        assert_eq!(blocks.len(), 2);
        assert!(matches!(
            &blocks[0].content,
            BlockContent::Heading { level: 2, .. }
        ));
        assert!(matches!(
            &blocks[1].content,
            BlockContent::Heading { level: 3, .. }
        ));
    }

    #[test]
    fn test_parse_todo() {
        let text = "- [ ] Undone\n- [x] Done";
        let blocks = parse_note_blocks(text);
        assert_eq!(blocks.len(), 2);
        assert!(matches!(
            &blocks[0].content,
            BlockContent::Todo { done: false, .. }
        ));
        assert!(matches!(
            &blocks[1].content,
            BlockContent::Todo { done: true, .. }
        ));
    }

    #[test]
    fn test_parse_code_block() {
        let text = "```rust\nfn main() {}\n```";
        let blocks = parse_note_blocks(text);
        assert_eq!(blocks.len(), 1);
        if let BlockContent::Code { language, text } = &blocks[0].content {
            assert_eq!(language, "rust");
            assert_eq!(text, "fn main() {}");
        } else {
            panic!("expected Code block");
        }
    }

    #[test]
    fn test_parse_divider() {
        let text = "---";
        let blocks = parse_note_blocks(text);
        assert_eq!(blocks.len(), 1);
        assert!(matches!(&blocks[0].content, BlockContent::Divider));
    }

    #[test]
    fn test_parse_bullet_list() {
        let text = "- item one\n* item two";
        let blocks = parse_note_blocks(text);
        assert_eq!(blocks.len(), 2);
        assert!(matches!(
            &blocks[0].content,
            BlockContent::BulletedListItem(_)
        ));
        assert!(matches!(
            &blocks[1].content,
            BlockContent::BulletedListItem(_)
        ));
    }

    #[test]
    fn test_parse_numbered_list() {
        let text = "1. first\n2. second";
        let blocks = parse_note_blocks(text);
        assert_eq!(blocks.len(), 2);
        assert!(matches!(
            &blocks[0].content,
            BlockContent::NumberedListItem(_)
        ));
    }

    #[test]
    fn test_bear_date_to_iso() {
        let s = bear_date_to_iso(0.0);
        assert_eq!(s, "2001-01-01");
    }

    #[test]
    fn test_parse_heading1() {
        let blocks = parse_note_blocks("# Title");
        assert_eq!(blocks.len(), 0);
    }

    #[test]
    fn test_parse_heading2() {
        let blocks = parse_note_blocks("## H2");
        assert_eq!(blocks.len(), 1);
        assert!(matches!(
            &blocks[0].content,
            BlockContent::Heading { level: 2, .. }
        ));
    }

    #[test]
    fn a_table_is_one_block() {
        let blocks = parse_note_blocks("before\n| a | **b** |\n|---|:-:|\n| 1 | 2 |\n\nafter");
        assert_eq!(blocks.len(), 3);
        let BlockContent::Table(table) = &blocks[1].content else {
            panic!("a table");
        };
        assert_eq!(table.plain_text(), "a b\n1 2");
        assert_eq!(table.rows()[0][1][0].styles, [InlineStyle::Bold]);
    }

    #[test]
    fn every_heading_level_and_inline_code_are_read() {
        let blocks = parse_note_blocks("#### Four `x`\n###### Six\n####### Seven");
        assert_eq!(
            blocks[0].content,
            BlockContent::Heading {
                text: vec![
                    InlineText {
                        content: "Four ".into(),
                        styles: vec![],
                    },
                    InlineText {
                        content: "x".into(),
                        styles: vec![InlineStyle::Code],
                    },
                ],
                level: 4,
            }
        );
        assert!(matches!(
            blocks[1].content,
            BlockContent::Heading { level: 6, .. }
        ));
        assert!(matches!(blocks[2].content, BlockContent::Text(_)));
    }

    #[test]
    fn test_parse_todo_unchecked() {
        let blocks = parse_note_blocks("- [ ] tâche");
        assert_eq!(blocks.len(), 1);
        assert!(matches!(
            &blocks[0].content,
            BlockContent::Todo { done: false, .. }
        ));
    }

    #[test]
    fn test_parse_todo_checked() {
        let blocks = parse_note_blocks("- [x] tâche");
        assert_eq!(blocks.len(), 1);
        assert!(matches!(
            &blocks[0].content,
            BlockContent::Todo { done: true, .. }
        ));
    }

    #[test]
    fn test_parse_bullet() {
        let blocks = parse_note_blocks("- item");
        assert_eq!(blocks.len(), 1);
        assert!(matches!(
            &blocks[0].content,
            BlockContent::BulletedListItem(_)
        ));
    }

    #[test]
    fn test_parse_plain_text() {
        let blocks = parse_note_blocks("just a plain paragraph");
        assert_eq!(blocks.len(), 1);
        assert!(matches!(&blocks[0].content, BlockContent::Text(_)));
    }

    #[test]
    fn test_skips_title_line() {
        let blocks = parse_note_blocks("# Title\nparagraphe");
        assert_eq!(blocks.len(), 1);
        assert!(matches!(&blocks[0].content, BlockContent::Text(_)));
    }

    #[test]
    fn test_parse_empty_note() {
        let blocks = parse_note_blocks("");
        assert!(blocks.is_empty());
    }

    #[test]
    fn test_parse_only_title() {
        let blocks = parse_note_blocks("# Title");
        assert!(blocks.is_empty());
    }

    #[test]
    fn test_parse_inline_bold() {
        let blocks = parse_note_blocks("**gras**");
        assert_eq!(blocks.len(), 1);
        if let BlockContent::Text(spans) = &blocks[0].content {
            assert!(!spans.is_empty(), "expected at least one span");
            let has_bold = spans
                .iter()
                .any(|s| s.styles.contains(&crate::domain::leaf::InlineStyle::Bold));
            assert!(has_bold, "expected Bold style in spans");
        } else {
            panic!("expected Text block");
        }
    }

    #[test]
    fn test_code_block_multiline() {
        let note = "```rust\nfn foo() {}\nfn bar() {}\n```";
        let blocks = parse_note_blocks(note);
        assert_eq!(blocks.len(), 1);
        if let BlockContent::Code { language, text } = &blocks[0].content {
            assert_eq!(language, "rust");
            assert_eq!(text, "fn foo() {}\nfn bar() {}");
        } else {
            panic!("expected Code block");
        }
    }

    #[test]
    fn test_indented_bullet_becomes_child() {
        let text = "- parent\n    - child";
        let blocks = parse_note_blocks(text);
        assert_eq!(
            blocks.len(),
            1,
            "indented item should not create a top-level block"
        );
        assert!(matches!(
            &blocks[0].content,
            BlockContent::BulletedListItem(_)
        ));
        assert_eq!(blocks[0].children.len(), 1);
        assert!(matches!(
            &blocks[0].children[0].content,
            BlockContent::BulletedListItem(_)
        ));
    }

    #[test]
    fn test_indented_star_becomes_child() {
        let text = "- parent\n    * star child";
        let blocks = parse_note_blocks(text);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].children.len(), 1);
    }

    #[test]
    fn test_multiple_children() {
        let text = "- parent\n    - child one\n    - child two";
        let blocks = parse_note_blocks(text);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].children.len(), 2);
    }

    #[test]
    fn test_indented_with_no_preceding_block_becomes_leaf() {
        let text = "    - orphan child";
        let blocks = parse_note_blocks(text);
        assert_eq!(blocks.len(), 1);
        assert!(matches!(
            &blocks[0].content,
            BlockContent::BulletedListItem(_)
        ));
    }

    #[test]
    fn test_sibling_blocks_after_children() {
        let text = "- a\n    - a1\n- b";
        let blocks = parse_note_blocks(text);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].children.len(), 1);
        assert_eq!(blocks[1].children.len(), 0);
    }

    #[test]
    fn a_line_is_a_block_and_a_rule_is_a_rule() {
        let blocks = parse_note_blocks("one **bold\ntwo** three\n---\nfour");
        let texts: Vec<String> = blocks
            .iter()
            .filter_map(|b| match &b.content {
                BlockContent::Text(runs) => Some(text_of(runs)),
                _ => None,
            })
            .collect();
        assert_eq!(texts, ["one bold", "two three", "four"]);
        assert!(matches!(blocks[2].content, BlockContent::Divider));
    }

    #[test]
    fn what_a_note_nests_stays_nested() {
        let blocks = parse_note_blocks(
            "- a\n\t- b\n\t\t- c\n\n> quote\n> - item\n\ntext[^1]\n\n[^1]: note\n\n~~~\n---\n~~~",
        );
        assert_eq!(blocks.len(), 5);
        assert_eq!(blocks[0].children[0].children.len(), 1);
        assert_eq!(blocks[1].children.len(), 1);
        assert!(matches!(&blocks[3].content, BlockContent::Footnote { label, .. } if label == "1"));
        assert!(matches!(&blocks[4].content, BlockContent::Code { text, .. } if text == "---"));
    }

    #[test]
    fn tags_names_and_missing_pictures_stay_text() {
        let blocks =
            parse_note_blocks("#work [[Other]] %%x%%\n\n[[Other]]\n\n![a plan](assets/plan.png)");
        let texts: Vec<_> = blocks
            .iter()
            .map(|b| match &b.content {
                BlockContent::Text(runs) => {
                    assert!(runs.iter().all(|run| run.styles.is_empty()));
                    text_of(runs)
                }
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            texts,
            [
                "#work [[Other]] %%x%%",
                "[[Other]]",
                "![a plan](assets/plan.png)"
            ]
        );
        let web = parse_note_blocks("![a plan](https://e.org/plan.png)");
        assert!(matches!(web[0].content, BlockContent::Image { .. }));
    }

    #[test]
    fn a_note_keeps_its_formulas_and_its_prices() {
        let blocks = parse_note_blocks("It is $x^2$, for $5 and $10\n$$\na + b\n$$");
        let BlockContent::Text(runs) = &blocks[0].content else {
            panic!("{blocks:?}");
        };
        assert_eq!(runs[1].content, "x^2");
        assert_eq!(runs[1].styles, vec![InlineStyle::Math]);
        assert_eq!(runs[2].content, ", for $5 and $10");
        assert_eq!(
            blocks[1].content,
            BlockContent::Math {
                tex: "a + b".into()
            }
        );
    }
}
