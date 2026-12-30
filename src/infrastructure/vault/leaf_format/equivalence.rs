//! `≅`: the equality of the round trip `parse(write(f)) ≅ f`
//! (`VAULT-FORMAT.md` § 1.1). Equal after the normalisations N1–N14, and
//! only those — each one joins two values Pinkha shows the same way.
//!
//! N7 (empty cells), N8 (order of leaves, shelves and rows) and N9
//! (`updated_at`) concern books and the vault as a whole; a leaf has no
//! field they apply to.

use std::borrow::Cow;
use std::collections::HashSet;

use uuid::Uuid;

use crate::domain::aside;
use crate::domain::leaf::{Block, BlockContent, InlineText, Leaf};
use crate::domain::math;
use crate::infrastructure::vault::dates::same_date as same_instant;

use super::inline_write::{in_a_cell, in_a_title, normalize};
use super::{colors, read_fragment};

/// `None` when `actual ≅ expected`; otherwise where they first differ.
/// `referenced` holds the ids of the blocks that carry a `^id` (N1).
pub fn leaf_difference(
    expected: &Leaf,
    actual: &Leaf,
    referenced: &HashSet<Uuid>,
) -> Option<String> {
    let check = |same: bool, what: &str| (!same).then(|| what.to_string());
    check(expected.id == actual.id, "id")
        .or_else(|| {
            let same = inline_equivalent(&in_a_title(&expected.title), &in_a_title(&actual.title));
            check(same, "title")
        })
        .or_else(|| check(same_optional(&expected.icon, &actual.icon), "icon"))
        .or_else(|| check(same_optional(&expected.cover, &actual.cover), "cover"))
        .or_else(|| check(expected.shelf_id == actual.shelf_id, "shelf_id"))
        .or_else(|| {
            check(
                expected.parent_leaf_id == actual.parent_leaf_id,
                "parent_leaf_id",
            )
        })
        .or_else(|| check(expected.locked == actual.locked, "locked"))
        .or_else(|| {
            check(
                same_date(&expected.created_at, &actual.created_at),
                "created_at",
            )
        })
        .or_else(|| {
            check(
                same_optional(&expected.accent_color, &actual.accent_color),
                "accent_color",
            )
        })
        .or_else(|| {
            check(
                same_optional(&expected.text_direction, &actual.text_direction),
                "text_direction",
            )
        })
        .or_else(|| check(same_optional(&expected.theme, &actual.theme), "theme"))
        .or_else(|| check(same_published(expected, actual), "published_at"))
        .or_else(|| {
            check(
                same_date(&expected.pinned_at, &actual.pinned_at),
                "pinned_at",
            )
        })
        .or_else(|| check(expected.manual_order == actual.manual_order, "manual_order"))
        .or_else(|| {
            check(
                expected.reader_settings == actual.reader_settings,
                "reader_settings",
            )
        })
        .or_else(|| {
            check(
                same_optional(&expected.notion_id, &actual.notion_id),
                "notion_id",
            )
        })
        .or_else(|| blocks_difference(&expected.blocks, &actual.blocks, referenced, "blocks"))
}

/// N5: absent ≡ empty.
fn same_optional(a: &Option<String>, b: &Option<String>) -> bool {
    a.as_deref().unwrap_or_default() == b.as_deref().unwrap_or_default()
}

/// N11: instants to the second.
fn same_date(a: &Option<String>, b: &Option<String>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same_instant(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// N6: an empty publication date follows the creation date.
fn same_published(a: &Leaf, b: &Leaf) -> bool {
    let effective = |leaf: &Leaf| {
        if leaf.published_at.is_empty() {
            leaf.created_at.clone().unwrap_or_default()
        } else {
            leaf.published_at.clone()
        }
    };
    same_instant(&effective(a), &effective(b))
}

/// N2–N4 on rich text.
pub fn inline_equivalent(a: &[InlineText], b: &[InlineText]) -> bool {
    normalize(a) == normalize(b)
}

/// N13 and N14. A raw block is what its source reads as. A library may hold as raw a
/// construct this version has learned since; its file reads as the construct.
fn understood(blocks: &[Block]) -> Vec<Cow<'_, Block>> {
    let mut follows_a_number = false;
    let restarts: Vec<bool> = blocks
        .iter()
        .map(|block| {
            let is_numbered = matches!(block.content, BlockContent::NumberedListItem(_));
            // N14: a list starts at 1 anyway, and only a list has a start.
            let says_nothing = block.list_start.is_some()
                && (!is_numbered || (!follows_a_number && block.list_start == Some(1)));
            follows_a_number = is_numbered;
            says_nothing
        })
        .collect();
    blocks
        .iter()
        .zip(restarts)
        .flat_map(|(block, says_nothing)| match &block.content {
            _ if says_nothing => {
                let mut plain = block.clone();
                plain.list_start = None;
                vec![Cow::Owned(plain)]
            }
            BlockContent::Raw { markdown } if block.children.is_empty() => {
                match read_fragment(markdown).as_mut_slice() {
                    [read] => {
                        let mut read = std::mem::replace(read, Block::new(BlockContent::Divider));
                        read.id = block.id;
                        read.color = block.color.clone();
                        read.background_color = block.background_color.clone();
                        read.text_direction = block.text_direction.clone();
                        vec![Cow::Owned(read)]
                    }
                    _ => vec![Cow::Borrowed(block)],
                }
            }
            _ => vec![Cow::Borrowed(block)],
        })
        .collect()
}

fn blocks_difference(
    expected: &[Block],
    actual: &[Block],
    referenced: &HashSet<Uuid>,
    path: &str,
) -> Option<String> {
    let (expected, actual) = (understood(expected), understood(actual));
    if expected.len() != actual.len() {
        return Some(format!(
            "{path}: {} blocks, {} expected",
            actual.len(),
            expected.len()
        ));
    }
    expected
        .iter()
        .zip(&actual)
        .enumerate()
        .find_map(|(i, (e, a))| block_difference(e, a, referenced, &format!("{path}[{i}]")))
}

fn block_difference(
    expected: &Block,
    actual: &Block,
    referenced: &HashSet<Uuid>,
    path: &str,
) -> Option<String> {
    let colour = |c: &Option<String>| {
        c.as_deref()
            .filter(|c| !c.is_empty())
            .map(colors::canonical)
    };
    if referenced.contains(&expected.id) && expected.id != actual.id {
        return Some(format!("{path}: id of a referenced block"));
    }
    if !content_equivalent(&expected.content, &actual.content) {
        // The kinds only: a difference is reported, and may be logged,
        // without the text of the leaf (PINKHA-CLOUD § 4).
        return Some(format!(
            "{path}: content ({} read back as {})",
            content_kind(&expected.content),
            content_kind(&actual.content)
        ));
    }
    if colour(&expected.color) != colour(&actual.color) {
        return Some(format!("{path}: color"));
    }
    if colour(&expected.background_color) != colour(&actual.background_color) {
        return Some(format!("{path}: background_color"));
    }
    if expected.task_state() != actual.task_state() {
        return Some(format!("{path}: task state"));
    }
    if expected.list_start != actual.list_start {
        return Some(format!("{path}: list_start"));
    }
    if !same_optional(&expected.text_direction, &actual.text_direction) {
        return Some(format!("{path}: text_direction"));
    }
    blocks_difference(
        &expected.children,
        &actual.children,
        referenced,
        &format!("{path}.children"),
    )
}

/// The name of a block's kind, which says nothing of what it holds.
pub fn content_kind(content: &BlockContent) -> &'static str {
    match content {
        BlockContent::Text(_) => "Text",
        BlockContent::Heading { .. } => "Heading",
        BlockContent::Quote { .. } => "Quote",
        BlockContent::Callout { .. } => "Callout",
        BlockContent::Divider => "Divider",
        BlockContent::Todo { .. } => "Todo",
        BlockContent::Breadcrumb => "Breadcrumb",
        BlockContent::Book { .. } => "Book",
        BlockContent::BulletedListItem(_) => "BulletedListItem",
        BlockContent::NumberedListItem(_) => "NumberedListItem",
        BlockContent::Code { .. } => "Code",
        BlockContent::Leaf { .. } => "Leaf",
        BlockContent::Embed { .. } => "Embed",
        BlockContent::Image { .. } => "Image",
        BlockContent::Pdf { .. } => "Pdf",
        BlockContent::Video { .. } => "Video",
        BlockContent::Verse { .. } => "Verse",
        BlockContent::Table(_) => "Table",
        BlockContent::Footnote { .. } => "Footnote",
        BlockContent::Math { .. } => "Math",
        BlockContent::Comment { .. } => "Comment",
        BlockContent::Raw { .. } => "Raw",
    }
}

fn content_equivalent(a: &BlockContent, b: &BlockContent) -> bool {
    use BlockContent as C;
    match (a, b) {
        (C::Text(x), C::Text(y))
        | (C::BulletedListItem(x), C::BulletedListItem(y))
        | (C::NumberedListItem(x), C::NumberedListItem(y)) => inline_equivalent(x, y),
        (
            C::Callout {
                kind: k,
                title: x,
                fold: f,
            },
            C::Callout {
                kind: l,
                title: y,
                fold: g,
            },
        ) => k.eq_ignore_ascii_case(l) && f == g && inline_equivalent(x, y),
        (C::Heading { text: x, level: l }, C::Heading { text: y, level: m }) => {
            l == m && inline_equivalent(x, y)
        }
        (C::Quote { icon: i, text: x }, C::Quote { icon: j, text: y }) => {
            same_optional(i, j) && inline_equivalent(x, y)
        }
        // Its box is compared with its block (`Block::task_state`).
        (C::Todo { text: x, .. }, C::Todo { text: y, .. }) => inline_equivalent(x, y),
        (
            C::Image {
                file: f,
                caption: x,
                width: w,
            },
            C::Image {
                file: g,
                caption: y,
                width: v,
            },
        ) => f == g && w == v && inline_equivalent(x, y),
        (C::Footnote { label: l, text: x }, C::Footnote { label: m, text: y }) => {
            l == m && inline_equivalent(x, y)
        }
        (C::Table(x), C::Table(y)) => {
            x.alignments() == y.alignments()
                && x.rows().len() == y.rows().len()
                && x.cells()
                    .zip(y.cells())
                    .all(|(a, b)| inline_equivalent(&in_a_cell(a), &in_a_cell(b)))
        }
        (C::Comment { text: x }, C::Comment { text: y }) => {
            aside::block_source(x) == aside::block_source(y)
        }
        (C::Math { tex: x }, C::Math { tex: y }) => math::block_source(x) == math::block_source(y),
        (C::Divider, C::Divider) | (C::Breadcrumb, C::Breadcrumb) => true,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::leaf::InlineStyle;

    fn run(text: &str, styles: Vec<InlineStyle>) -> InlineText {
        InlineText {
            content: text.to_string(),
            styles,
        }
    }

    #[test]
    fn rich_text_normalisations() {
        // N2: merged runs, style order and duplicates.
        assert!(inline_equivalent(
            &[
                run("a", vec![InlineStyle::Bold]),
                run("b", vec![InlineStyle::Bold])
            ],
            &[run("ab", vec![InlineStyle::Bold, InlineStyle::Bold])],
        ));
        assert!(inline_equivalent(
            &[
                run("x", vec![InlineStyle::Bold, InlineStyle::Italic]),
                run("", vec![])
            ],
            &[run("x", vec![InlineStyle::Italic, InlineStyle::Bold])],
        ));
        // N3: blanks at the edges lose bold.
        assert!(inline_equivalent(
            &[run(" a ", vec![InlineStyle::Bold])],
            &[
                run(" ", vec![]),
                run("a", vec![InlineStyle::Bold]),
                run(" ", vec![])
            ],
        ));
        // N4: colour names.
        assert!(inline_equivalent(
            &[run("x", vec![InlineStyle::Color("rouge".into())])],
            &[run("x", vec![InlineStyle::Color("red".into())])],
        ));
        assert!(!inline_equivalent(
            &[run("x", vec![InlineStyle::Underline])],
            &[run("x", vec![])],
        ));
    }

    #[test]
    fn leaf_normalisations() {
        let mut a = Leaf::new(vec![run("T", vec![])]);
        a.created_at = Some("2026-12-16T08:30:00.123456+00:00".into());
        let mut b = a.clone();
        b.created_at = Some("2026-12-16T09:30:00+01:00".into());
        b.published_at = "2026-12-16T09:30:00+01:00".into();
        b.icon = Some(String::new());
        assert_eq!(leaf_difference(&a, &b, &HashSet::new()), None);
        b.locked = true;
        assert_eq!(
            leaf_difference(&a, &b, &HashSet::new()).as_deref(),
            Some("locked")
        );
    }

    #[test]
    fn block_ids_count_only_when_referenced() {
        let mut a = Leaf::new(vec![]);
        let mut block = Block::new(BlockContent::Divider);
        block.color = Some("rouge".into());
        a.blocks.push(block);
        let mut b = a.clone();
        b.blocks[0].id = Uuid::new_v4();
        b.blocks[0].color = Some("red".into());
        assert_eq!(leaf_difference(&a, &b, &HashSet::new()), None);
        let referenced: HashSet<Uuid> = [a.blocks[0].id].into();
        assert!(leaf_difference(&a, &b, &referenced).is_some());
        b.blocks[0].id = a.blocks[0].id;
        b.blocks[0].background_color = Some("blue".into());
        assert!(leaf_difference(&a, &b, &referenced).is_some());
        b.blocks.clear();
        assert!(leaf_difference(&a, &b, &referenced).is_some());
    }
}
