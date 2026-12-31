//! Edits of several blocks of a leaf at once: change type, colour, indent,
//! outdent, duplicate, delete, move.
//!
//! Each edit is one load and one save, so a selection is never half edited.
//! The outcome carries the block tree before and after: the editor shows the
//! new one and undoes the whole edit by giving the old one to
//! [`restore_blocks`].

use super::share::{blocks_to_text, title_in};
use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::domain::leaf::{Block, BlockContent, InlineStyle, InlineText, is_web_address};
use crate::domain::math;
use std::collections::HashSet;
use uuid::Uuid;

/// The block types a selection can be turned into. Every one of them holds
/// text: a divider is left out because it would drop the text it replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    Text,
    Heading1,
    Heading2,
    Heading3,
    Heading4,
    Heading5,
    Heading6,
    Quote,
    Callout,
    Todo,
    Bulleted,
    Numbered,
    /// Keeps the text and drops its inline styles: code has none.
    Code,
}

/// What to do with the selected blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockSelectionAction {
    /// Keeps the text and its inline styles. Blocks without text of their
    /// own (image, divider, verse, raw Markdown…) are skipped untouched.
    ChangeKind(BlockKind),
    /// `None` returns to the theme's colour.
    SetTextColor(Option<String>),
    SetBackgroundColor(Option<String>),
    Indent,
    Outdent,
    /// Copies land after the run they copy, in the same order.
    Duplicate,
    /// Removes the selected blocks only: a child left out of the selection
    /// takes its parent's place.
    Delete,
}

/// What an edit of the selection did.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockSelectionOutcome {
    pub changed: u32,
    /// Selected blocks the action could not apply to, left as they were.
    pub skipped: u32,
    /// Every block a duplication created, descendants included.
    pub created: Vec<Uuid>,
    pub blocks: Vec<Block>,
    pub previous: Vec<Block>,
}

#[derive(Default)]
struct Tally {
    changed: u32,
    skipped: u32,
    created: Vec<Uuid>,
}

/// Applies `action` to the selected blocks.
pub fn edit_blocks(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_ids: &[Uuid],
    action: BlockSelectionAction,
) -> Result<BlockSelectionOutcome, PinkhaError> {
    let selection: HashSet<Uuid> = block_ids.iter().copied().collect();
    rewrite_blocks(uow, leaf_id, |blocks, tally| {
        tally.skipped += count_missing(blocks, &selection);
        match &action {
            BlockSelectionAction::ChangeKind(kind) => {
                change_each(blocks, &selection, tally, &|block| {
                    change_kind(block, *kind)
                });
            }
            BlockSelectionAction::SetTextColor(color) => {
                change_each(blocks, &selection, tally, &|block| {
                    if !shows_text_color(&block.content) {
                        return Change::Impossible;
                    }
                    replace(&mut block.color, color.clone())
                });
            }
            BlockSelectionAction::SetBackgroundColor(color) => {
                change_each(blocks, &selection, tally, &|block| {
                    replace(&mut block.background_color, color.clone())
                });
            }
            BlockSelectionAction::Indent => indent_selected(blocks, &selection, tally),
            BlockSelectionAction::Outdent => {
                tally.skipped += blocks.iter().filter(|b| selection.contains(&b.id)).count() as u32;
                outdent_selected(blocks, &selection, tally);
            }
            BlockSelectionAction::Duplicate => duplicate_selected(blocks, &selection, tally),
            BlockSelectionAction::Delete => {
                let before = count_blocks(blocks);
                *blocks = prune(std::mem::take(blocks), &|id| !selection.contains(&id));
                tally.changed += before - count_blocks(blocks);
            }
        }
    })
}

/// Moves blocks, each with its children, before the row `before` of the leaf
/// read top to bottom (`None` = after the last row).
///
/// A drop between two rows can mean several levels: after the last child of
/// a list, still in that list or out of it. The first moved block keeps the
/// level it had when that place allows it, and the nearest one otherwise.
pub fn move_blocks(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_ids: &[Uuid],
    before: Option<Uuid>,
) -> Result<BlockSelectionOutcome, PinkhaError> {
    let selection: HashSet<Uuid> = block_ids.iter().copied().collect();
    rewrite_blocks(uow, leaf_id, |blocks, tally| {
        tally.skipped += count_missing(blocks, &selection);
        let mut rows = Vec::new();
        flatten(std::mem::take(blocks), 0, &mut rows);
        *blocks = nest(move_rows(rows, &selection, before, tally));
    })
}

/// Puts back the block tree an outcome's `previous` holds: the undo, and
/// then the redo, of one edit.
pub fn restore_blocks(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    blocks: Vec<Block>,
) -> Result<BlockSelectionOutcome, PinkhaError> {
    rewrite_blocks(uow, leaf_id, |current, _| *current = blocks)
}

/// Puts pasted blocks below `at`, at its level — or in its place when it is
/// an empty line of text, the usual place to paste.
pub fn paste_blocks(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    at: Uuid,
    pasted: Vec<Block>,
) -> Result<BlockSelectionOutcome, PinkhaError> {
    let mut found = false;
    let outcome = rewrite_blocks(uow, leaf_id, |blocks, tally| {
        tally.changed = count_blocks(&pasted);
        tally.created = ids_of(&pasted);
        found = place_at(blocks, at, pasted).is_none();
    })?;
    if found {
        Ok(outcome)
    } else {
        Err(PinkhaError::NotFound(at))
    }
}

/// Blocks taken from a leaf, for this app and for the others.
#[derive(Debug, Clone, PartialEq)]
pub struct CopiedBlocks {
    /// As they are, nesting included.
    pub blocks: Vec<Block>,
    /// The same in Markdown, without what only the author reads.
    pub text: String,
    /// The file a lone picture, PDF or video is: another app wants it, not its name.
    pub file: Option<String>,
}

/// Copies the selected blocks. Like [`BlockSelectionAction::Duplicate`], a
/// selected block whose parent is not selected comes up to its place.
pub fn copy_blocks(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_ids: &[Uuid],
) -> Result<CopiedBlocks, PinkhaError> {
    let selection: HashSet<Uuid> = block_ids.iter().copied().collect();
    let leaf = uow.leaves().load(leaf_id)?;
    let blocks = prune(leaf.blocks, &|id| selection.contains(&id));
    let text = blocks_to_text(blocks.clone(), &|id| title_in(uow, id));
    let file = match blocks.as_slice() {
        [only] if only.children.is_empty() => local_file(&only.content),
        _ => None,
    };
    Ok(CopiedBlocks { blocks, text, file })
}

fn local_file(content: &BlockContent) -> Option<String> {
    match content {
        BlockContent::Image { file, .. }
        | BlockContent::Pdf { file, .. }
        | BlockContent::Video { file, .. } => (!is_web_address(file)).then(|| file.clone()),
        _ => None,
    }
}

/// Puts copied blocks below `at`, as [`paste_blocks`] does. They are new
/// blocks: the ones they were copied from may still be there.
pub fn paste_copied_blocks(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    at: Uuid,
    copied: Vec<Block>,
) -> Result<BlockSelectionOutcome, PinkhaError> {
    let fresh = copied
        .into_iter()
        .map(|block| with_fresh_ids(block, &mut Tally::default()))
        .collect();
    paste_blocks(uow, leaf_id, at, fresh)
}

/// Gives `pasted` back when `at` is nowhere in the tree.
fn place_at(siblings: &mut Vec<Block>, at: Uuid, mut pasted: Vec<Block>) -> Option<Vec<Block>> {
    if let Some(index) = siblings.iter().position(|block| block.id == at) {
        let target = &siblings[index];
        let is_empty_line = target.children.is_empty()
            && matches!(&target.content, BlockContent::Text(runs) if runs.iter().all(|r| r.content.is_empty()));
        let range = if is_empty_line {
            index..index + 1
        } else {
            index + 1..index + 1
        };
        siblings.splice(range, pasted);
        return None;
    }
    for block in siblings {
        pasted = place_at(&mut block.children, at, pasted)?;
    }
    Some(pasted)
}

fn ids_of(blocks: &[Block]) -> Vec<Uuid> {
    blocks
        .iter()
        .flat_map(|block| std::iter::once(block.id).chain(ids_of(&block.children)))
        .collect()
}

/// One load, one edit in memory, at most one save.
fn rewrite_blocks(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    edit: impl FnOnce(&mut Vec<Block>, &mut Tally),
) -> Result<BlockSelectionOutcome, PinkhaError> {
    let repo = uow.leaves();
    let mut leaf = repo.load(leaf_id)?;
    let previous = leaf.blocks.clone();
    let mut tally = Tally::default();
    edit(&mut leaf.blocks, &mut tally);
    if leaf.blocks != previous {
        repo.save(&leaf)?;
    }
    Ok(BlockSelectionOutcome {
        changed: tally.changed,
        skipped: tally.skipped,
        created: tally.created,
        blocks: leaf.blocks,
        previous,
    })
}

// ── Type and colours ──────────────────────────────────────────────────────────

enum Change {
    Done,
    AlreadySo,
    Impossible,
}

fn change_each(
    blocks: &mut [Block],
    selection: &HashSet<Uuid>,
    tally: &mut Tally,
    change: &dyn Fn(&mut Block) -> Change,
) {
    for block in blocks {
        if selection.contains(&block.id) {
            match change(block) {
                Change::Done => tally.changed += 1,
                Change::AlreadySo => {}
                Change::Impossible => tally.skipped += 1,
            }
        }
        change_each(&mut block.children, selection, tally, change);
    }
}

fn replace(slot: &mut Option<String>, value: Option<String>) -> Change {
    if *slot == value {
        return Change::AlreadySo;
    }
    *slot = value;
    Change::Done
}

fn change_kind(block: &mut Block, kind: BlockKind) -> Change {
    if kind_of(&block.content) == Some(kind) {
        return Change::AlreadySo;
    }
    match own_text(&block.content) {
        Some(text) => {
            block.content = content_of(kind, text);
            Change::Done
        }
        None => Change::Impossible,
    }
}

const DEFAULT_CALLOUT_ICON: &str = "💡";

fn content_of(kind: BlockKind, text: Vec<InlineText>) -> BlockContent {
    match kind {
        BlockKind::Text => BlockContent::Text(text),
        BlockKind::Heading1 => BlockContent::Heading { text, level: 1 },
        BlockKind::Heading2 => BlockContent::Heading { text, level: 2 },
        BlockKind::Heading3 => BlockContent::Heading { text, level: 3 },
        BlockKind::Heading4 => BlockContent::Heading { text, level: 4 },
        BlockKind::Heading5 => BlockContent::Heading { text, level: 5 },
        BlockKind::Heading6 => BlockContent::Heading { text, level: 6 },
        BlockKind::Quote => BlockContent::Quote { icon: None, text },
        BlockKind::Callout => BlockContent::Quote {
            icon: Some(DEFAULT_CALLOUT_ICON.to_string()),
            text,
        },
        BlockKind::Todo => BlockContent::Todo { text, done: false },
        BlockKind::Bulleted => BlockContent::BulletedListItem(text),
        BlockKind::Numbered => BlockContent::NumberedListItem(text),
        BlockKind::Code => BlockContent::Code {
            language: String::new(),
            text: text.iter().map(|run| run.content.as_str()).collect(),
        },
    }
}

/// The type a block already has, among those a selection can take. A block
/// already of the target type keeps its done state or its own icon.
fn kind_of(content: &BlockContent) -> Option<BlockKind> {
    match content {
        BlockContent::Text(_) => Some(BlockKind::Text),
        BlockContent::Heading { level: 1, .. } => Some(BlockKind::Heading1),
        BlockContent::Heading { level: 2, .. } => Some(BlockKind::Heading2),
        BlockContent::Heading { level: 3, .. } => Some(BlockKind::Heading3),
        BlockContent::Heading { level: 4, .. } => Some(BlockKind::Heading4),
        BlockContent::Heading { level: 5, .. } => Some(BlockKind::Heading5),
        BlockContent::Heading { level: 6, .. } => Some(BlockKind::Heading6),
        BlockContent::Quote { icon, .. } => match icon.as_deref() {
            None | Some("") => Some(BlockKind::Quote),
            Some(_) => Some(BlockKind::Callout),
        },
        BlockContent::Todo { .. } => Some(BlockKind::Todo),
        BlockContent::BulletedListItem(_) => Some(BlockKind::Bulleted),
        BlockContent::NumberedListItem(_) => Some(BlockKind::Numbered),
        BlockContent::Code { .. } => Some(BlockKind::Code),
        _ => None,
    }
}

/// The whole text of a block another type can hold, or `None` when a change
/// of type would lose something: a picture, a passage, a link, a source.
fn own_text(content: &BlockContent) -> Option<Vec<InlineText>> {
    match content {
        BlockContent::Text(text)
        | BlockContent::Heading { text, .. }
        | BlockContent::Quote { text, .. }
        | BlockContent::Callout { title: text, .. }
        | BlockContent::Todo { text, .. }
        | BlockContent::BulletedListItem(text)
        | BlockContent::NumberedListItem(text) => Some(text.clone()),
        BlockContent::Code { text, .. } if text.is_empty() => Some(vec![]),
        BlockContent::Code { text, .. } => Some(vec![InlineText {
            content: text.clone(),
            styles: vec![],
        }]),
        // A formula stays one, in the text.
        BlockContent::Math { tex } => Some(match math::inline_formula(tex) {
            Some(formula) => vec![InlineText {
                content: formula,
                styles: vec![InlineStyle::Math],
            }],
            None if tex.is_empty() => vec![],
            None => vec![InlineText {
                content: tex.clone(),
                styles: vec![],
            }],
        }),
        BlockContent::Comment { text } if text.is_empty() => Some(vec![]),
        // Whatever it becomes, it says nothing to others.
        BlockContent::Comment { text } => Some(vec![InlineText {
            content: text.clone(),
            styles: vec![InlineStyle::Comment],
        }]),
        BlockContent::Divider
        | BlockContent::Breadcrumb
        | BlockContent::Book { .. }
        | BlockContent::Leaf { .. }
        | BlockContent::Embed { .. }
        | BlockContent::Pdf { .. }
        | BlockContent::Video { .. }
        | BlockContent::Image { .. }
        | BlockContent::Table(_)
        // Its label would be lost, and its marks would point nowhere.
        | BlockContent::Footnote { .. }
        | BlockContent::Verse { .. }
        | BlockContent::Raw { .. } => None,
    }
}

/// Whether the editor draws the block's text in `Block::color`. The caption
/// of an image and the cells of a table are such a text.
fn shows_text_color(content: &BlockContent) -> bool {
    match content {
        BlockContent::Code { .. } | BlockContent::Comment { .. } => false,
        BlockContent::Image { .. } | BlockContent::Table(_) | BlockContent::Footnote { .. } => true,
        other => own_text(other).is_some(),
    }
}

// ── Levels ────────────────────────────────────────────────────────────────────

/// Puts each run of selected siblings under the block before it. A run that
/// opens its level has nothing to go under, and stays whole.
fn indent_selected(siblings: &mut Vec<Block>, selection: &HashSet<Uuid>, tally: &mut Tally) {
    let mut placed: Vec<Block> = Vec::with_capacity(siblings.len());
    let mut run_is_stuck = true;
    for mut block in siblings.drain(..) {
        if !selection.contains(&block.id) {
            indent_selected(&mut block.children, selection, tally);
            placed.push(block);
            run_is_stuck = false;
            continue;
        }
        match placed.last_mut() {
            Some(new_parent) if !run_is_stuck => {
                new_parent.children.push(block);
                tally.changed += 1;
            }
            _ => {
                placed.push(block);
                tally.skipped += 1;
            }
        }
    }
    *siblings = placed;
}

/// Lifts selected children to their parent's level, right after it, in order.
fn outdent_selected(siblings: &mut Vec<Block>, selection: &HashSet<Uuid>, tally: &mut Tally) {
    let mut placed: Vec<Block> = Vec::with_capacity(siblings.len());
    for mut block in siblings.drain(..) {
        if selection.contains(&block.id) {
            placed.push(block);
            continue;
        }
        let (lifted, mut kept): (Vec<Block>, Vec<Block>) = std::mem::take(&mut block.children)
            .into_iter()
            .partition(|child| selection.contains(&child.id));
        outdent_selected(&mut kept, selection, tally);
        block.children = kept;
        placed.push(block);
        tally.changed += lifted.len() as u32;
        placed.extend(lifted);
    }
    *siblings = placed;
}

// ── Duplicate and delete ──────────────────────────────────────────────────────

fn duplicate_selected(siblings: &mut Vec<Block>, selection: &HashSet<Uuid>, tally: &mut Tally) {
    let mut placed: Vec<Block> = Vec::with_capacity(siblings.len() * 2);
    let mut copies_of_run: Vec<Block> = Vec::new();
    for mut block in siblings.drain(..) {
        if selection.contains(&block.id) {
            let copies = prune(vec![block.clone()], &|id| selection.contains(&id));
            copies_of_run.extend(copies.into_iter().map(|mut copy| {
                // A copy goes on with the list it is copied from.
                copy.list_start = None;
                with_fresh_ids(copy, tally)
            }));
        } else {
            placed.append(&mut copies_of_run);
            duplicate_selected(&mut block.children, selection, tally);
        }
        placed.push(block);
    }
    placed.append(&mut copies_of_run);
    *siblings = placed;
}

fn with_fresh_ids(mut block: Block, tally: &mut Tally) -> Block {
    block.id = Uuid::new_v4();
    tally.created.push(block.id);
    tally.changed += 1;
    block.children = block
        .children
        .into_iter()
        .map(|child| with_fresh_ids(child, tally))
        .collect();
    block
}

/// Keeps the blocks `keep` accepts; the kept children of a dropped block
/// take its place.
fn prune(blocks: Vec<Block>, keep: &dyn Fn(Uuid) -> bool) -> Vec<Block> {
    blocks
        .into_iter()
        .flat_map(|mut block| {
            let children = prune(std::mem::take(&mut block.children), keep);
            if keep(block.id) {
                block.children = children;
                vec![block]
            } else {
                children
            }
        })
        .collect()
}

// ── Move ──────────────────────────────────────────────────────────────────────

/// One line of the leaf as the editor lists it; its children are the rows
/// that follow it with a greater depth.
struct Row {
    depth: usize,
    block: Block,
}

fn flatten(blocks: Vec<Block>, depth: usize, rows: &mut Vec<Row>) {
    for mut block in blocks {
        let children = std::mem::take(&mut block.children);
        rows.push(Row { depth, block });
        flatten(children, depth + 1, rows);
    }
}

fn nest(rows: Vec<Row>) -> Vec<Block> {
    fn level(rows: &mut std::iter::Peekable<std::vec::IntoIter<Row>>, depth: usize) -> Vec<Block> {
        let mut blocks = Vec::new();
        while let Some(row) = rows.next_if(|row| row.depth >= depth) {
            let mut block = row.block;
            block.children = level(rows, depth + 1);
            blocks.push(block);
        }
        blocks
    }
    level(&mut rows.into_iter().peekable(), 0)
}

fn move_rows(
    rows: Vec<Row>,
    selection: &HashSet<Uuid>,
    before: Option<Uuid>,
    tally: &mut Tally,
) -> Vec<Row> {
    let order_before: Vec<(Uuid, usize)> = rows.iter().map(|r| (r.block.id, r.depth)).collect();
    let former_parent = parent_of_first_selected(&rows, selection);

    // A drop on a moved row means « where it already is »: aim at the first
    // row after it that stays.
    let mut target = before;
    let mut reached_target = false;
    let mut moved: Vec<Vec<Row>> = Vec::new();
    let mut staying: Vec<Row> = Vec::with_capacity(rows.len());
    let mut moving_depth: Option<usize> = None;
    for row in rows {
        let is_target = Some(row.block.id) == before;
        reached_target = reached_target || is_target;
        if moving_depth.is_some_and(|depth| row.depth <= depth) {
            moving_depth = None;
        }
        if moving_depth.is_none() && selection.contains(&row.block.id) {
            moving_depth = Some(row.depth);
            moved.push(Vec::new());
        }
        match (moving_depth, moved.last_mut()) {
            (Some(_), Some(subtree)) => {
                if is_target {
                    target = None;
                }
                subtree.push(row);
            }
            _ => {
                if reached_target && target.is_none() {
                    target = Some(row.block.id);
                }
                staying.push(row);
            }
        }
    }
    let Some(own_depth) = moved.first().and_then(|s| s.first()).map(|row| row.depth) else {
        return staying;
    };

    let index = target
        .and_then(|id| staying.iter().position(|row| row.block.id == id))
        .unwrap_or(staying.len());
    let shallowest = staying.get(index).map_or(0, |row| row.depth);
    let deepest = match index.checked_sub(1).map(|previous| &staying[previous]) {
        None => 0,
        // Dropped right under the block it was a child of: still its child.
        Some(previous) if Some(previous.block.id) == former_parent => previous.depth + 1,
        Some(previous) => previous.depth.max(shallowest),
    };
    let depth = own_depth.clamp(shallowest, deepest);

    let subtrees = moved.len() as u32;
    let landed = moved.into_iter().flat_map(|subtree| {
        let root_depth = subtree.first().map_or(0, |row| row.depth);
        subtree.into_iter().map(move |mut row| {
            row.depth = row.depth - root_depth + depth;
            row
        })
    });
    staying.splice(index..index, landed);
    let order_after = staying.iter().map(|r| (r.block.id, r.depth));
    if !order_after.eq(order_before) {
        tally.changed += subtrees;
    }
    staying
}

fn parent_of_first_selected(rows: &[Row], selection: &HashSet<Uuid>) -> Option<Uuid> {
    let first = rows
        .iter()
        .position(|row| selection.contains(&row.block.id))?;
    let parent_depth = rows[first].depth.checked_sub(1)?;
    rows[..first]
        .iter()
        .rev()
        .find(|row| row.depth == parent_depth)
        .map(|row| row.block.id)
}

// ── Counting ──────────────────────────────────────────────────────────────────

fn count_blocks(blocks: &[Block]) -> u32 {
    blocks.iter().map(|b| 1 + count_blocks(&b.children)).sum()
}

fn count_selected(blocks: &[Block], selection: &HashSet<Uuid>) -> u32 {
    blocks
        .iter()
        .map(|b| u32::from(selection.contains(&b.id)) + count_selected(&b.children, selection))
        .sum()
}

/// Selected ids the leaf no longer holds: the selection may be older than it.
fn count_missing(blocks: &[Block], selection: &HashSet<Uuid>) -> u32 {
    (selection.len() as u32).saturating_sub(count_selected(blocks, selection))
}

#[cfg(test)]
mod tests;
