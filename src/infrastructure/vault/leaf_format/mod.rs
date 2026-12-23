//! One leaf ⇄ one Markdown file (`VAULT-FORMAT.md` §§ 4–8, 15–16).
//!
//! A pure conversion: no file is opened here. What a leaf alone cannot know
//! — the names its links point to, which of its blocks other files
//! reference, the time zone, the file name the store chose — comes in a
//! context, given explicitly.
//!
//! The two invariants (§ 1):
//!
//! - `parse(write(f)) ≅ f`: writing then reading gives an equivalent leaf,
//!   `≅` being [`equivalence::leaf_difference`] (normalisations N1–N14);
//! - `write(parse(s)) == s`: a file Pinkha did not change is written back
//!   byte for byte. Reading keeps each top-level block's exact source text
//!   (and each frontmatter entry's); writing reuses the source of every part
//!   that did not change, and encodes only the rest.
//!
//! Markdown is read by a hand-written, line-based block scanner rather than
//! `pulldown-cmark`: the deciding criterion is a lossless source span for
//! every byte, including blank lines and the syntax a CommonMark parser
//! normalises away (lazy lines, Obsidian's callouts, wikilinks, `^id`,
//! Pinkha markers). Anything the scanner does not recognise exactly becomes a
//! raw block holding its source, so a misreading can only ever cost
//! interpretation, never bytes.

mod addresses;
mod block_parse;
mod block_write;
mod colors;
mod emphasis;
mod entities;
pub mod equivalence;
mod frontmatter;
mod ids;
mod inline_parse;
mod inline_write;
mod markers;
mod tables;

use std::collections::HashMap;

use uuid::Uuid;

use crate::domain::leaf::{Block, BlockContent, Leaf};
use crate::domain::table::{Table, TableEdit};
use crate::domain::verse::VersePassage;

use block_write::Mark;
use inline_parse::{Definition, Definitions};

use super::book_format::InlineMarkdown;
use super::book_format::row::FrontmatterValue;
use super::dates::WallClockZone;
pub use super::error::VaultFormatError;

pub use colors::canonical as canonical_colour;
pub use frontmatter::is_asset_name;
pub use ids::{
    block_id_for_path, block_id_for_reference, new_block_reference, pinkha_namespace,
    provisional_leaf_id,
};

/// What Markdown counts as blank around a line: spaces and tabs, never a
/// no-break space (which is text).
pub(crate) const BLANKS: [char; 2] = [' ', '\t'];

/// The folder of attachments at the root of the vault (§ 2.4).
pub const ASSETS_DIR: &str = "_assets";

/// The URL the domain uses for a link to a leaf.
pub const LEAF_LINK_PREFIX: &str = "pinkha://leaf/";

/// A leaf a wikilink resolves to, as the reader sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedLeaf {
    pub id: Uuid,
    /// Its title, used as the link's text when the link has no alias.
    pub title: String,
    /// True when it is a sub-page of the leaf being read or written (§ 2.2):
    /// only then is a lone `[[X]]` line a `Leaf` block.
    pub is_subpage: bool,
}

/// How a leaf is written in a link (§ 5.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkTarget {
    /// The shortest path that names it in the vault, without `.md`:
    /// `Pain`, or `Recettes/Pain` when the name is not unique.
    pub path: String,
    pub title: String,
    pub is_subpage: bool,
}

/// What the vault knows about the other files, in both directions. The
/// vault store answers from its index; tests use [`LinkTable`].
pub trait VaultLinks {
    /// The leaf a wikilink target (or a `.md` path without `.md`) names.
    fn leaf_by_target(&self, target: &str) -> Option<LinkedLeaf>;
    /// The book a `.base` file name names (`Lectures.base`).
    fn book_by_target(&self, target: &str) -> Option<Uuid>;
    /// The cached text of a verse passage (`.pinkha/passages/`, § 2.6).
    fn passage(&self, reference: &str) -> Option<VersePassage>;
    /// How to write a link to a leaf; `None` when it is not in the vault.
    fn leaf_target(&self, id: Uuid) -> Option<LinkTarget>;
    /// The `.base` file name of a book; `None` when it is not in the vault.
    fn book_target(&self, id: Uuid) -> Option<String>;
}

/// An in-memory [`VaultLinks`]: enough for tests, and for callers that
/// already hold the whole table.
#[derive(Debug, Clone, Default)]
pub struct LinkTable {
    pub leaves: HashMap<Uuid, LinkTarget>,
    pub books: HashMap<Uuid, String>,
    pub passages: HashMap<String, VersePassage>,
}

impl VaultLinks for LinkTable {
    /// Obsidian's rule, simplified: a target names the leaf whose path ends
    /// with the same name, case ignored (`Recettes/Pain` and `pain` both
    /// name `Pain`).
    fn leaf_by_target(&self, target: &str) -> Option<LinkedLeaf> {
        let name = |path: &str| {
            path.trim()
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_lowercase()
        };
        let wanted = name(target);
        self.leaves
            .iter()
            .find(|(_, t)| name(&t.path) == wanted)
            .map(|(id, t)| LinkedLeaf {
                id: *id,
                title: t.title.clone(),
                is_subpage: t.is_subpage,
            })
    }

    fn book_by_target(&self, target: &str) -> Option<Uuid> {
        self.books
            .iter()
            .find(|(_, name)| name.as_str() == target.trim())
            .map(|(id, _)| *id)
    }

    fn passage(&self, reference: &str) -> Option<VersePassage> {
        self.passages.get(reference).cloned()
    }

    fn leaf_target(&self, id: Uuid) -> Option<LinkTarget> {
        self.leaves.get(&id).cloned()
    }

    fn book_target(&self, id: Uuid) -> Option<String> {
        self.books.get(&id).cloned()
    }
}

/// What reading a file needs besides its text.
pub struct ParseContext<'a> {
    /// The file name without `.md` — the title, unless `title` says otherwise (O7).
    pub file_stem: &'a str,
    /// The path relative to the vault, for a provisional id (§ 5.2).
    pub relative_path: &'a str,
    /// The zone a wall clock without a stored instant is read in (§ 16).
    pub zone: &'a dyn WallClockZone,
    pub links: &'a dyn VaultLinks,
    /// From the folder (§§ 2.1–2.2): the codec does not see folders.
    pub shelf_id: Option<Uuid>,
    pub parent_leaf_id: Option<Uuid>,
}

/// What writing a leaf needs besides the leaf.
pub struct WriteContext<'a> {
    /// The file name the store chose (with its ` 2` suffix, if any).
    pub file_stem: &'a str,
    /// The zone a new date is written in (§ 16).
    pub zone: &'a dyn WallClockZone,
    pub links: &'a dyn VaultLinks,
    /// The blocks that carry a `^id`, and that id (§ 8.1).
    pub block_refs: &'a HashMap<Uuid, String>,
    /// The file as last read: unchanged parts are written from it, byte for byte.
    pub previous: Option<&'a LeafSource>,
    /// Set for a leaf in the compost (§ 2.5).
    pub deleted_at: Option<&'a str>,
    /// For a row of a book (a bound leaf, § 9.3): its column values, from
    /// [`row_frontmatter`](crate::infrastructure::vault::book_format::row_frontmatter).
    pub row: Option<RowFrontmatter<'a>>,
}

/// A row's column values for the leaf writer. `keys` are all the keys the
/// book owns ([`row_keys`](crate::infrastructure::vault::book_format::row_keys)):
/// one of them missing from `entries` is an emptied cell, and is removed.
#[derive(Debug, Clone, Copy)]
pub struct RowFrontmatter<'a> {
    pub keys: &'a [String],
    pub entries: &'a [(String, FrontmatterValue)],
}

/// A file read.
#[derive(Debug, Clone)]
pub struct ParsedLeaf {
    pub leaf: Leaf,
    /// Keep it, and give it back as [`WriteContext::previous`].
    pub source: LeafSource,
    /// The `^id` of each block that has one (§ 8.1, rule 2: kept forever).
    pub block_refs: HashMap<Uuid, String>,
    /// False when the file has no valid `id` and [`Leaf::id`] is provisional.
    pub has_stored_id: bool,
    /// True when Obsidian changed something that both sides must agree on
    /// again (a wall clock, a renamed file under a `title`): the next write
    /// should happen soon, even with no other change.
    pub edited_outside: bool,
    /// `pinkha_deleted`, for a leaf in the compost.
    pub deleted_at: Option<String>,
    /// The whole frontmatter as read: for a row, give it to
    /// [`read_row`](crate::infrastructure::vault::book_format::read_row).
    pub frontmatter: yaml_rust2::yaml::Hash,
}

/// The exact text a leaf was read from, cut into the parts the writer can reuse.
#[derive(Debug, Clone)]
pub struct LeafSource {
    text: String,
    frontmatter: Option<frontmatter::FrontmatterSource>,
    /// Between the frontmatter and the first block (the whole body when there is none).
    body_lead: String,
    blocks: Vec<BlockSource>,
    /// After the last block.
    trailer: String,
    snapshot: Leaf,
    file_stem: String,
    refs: HashMap<Uuid, String>,
    deleted_at: Option<String>,
    /// Obsidian changed something both sides must agree on again: the next
    /// write cannot give the file back as it was.
    edited_outside: bool,
    /// Set by a store about to write a file that has no `id` yet: the
    /// write must add it (§ 5.2), even when nothing else changed.
    claim_id: bool,
}

impl LeafSource {
    /// The file's text, exactly as read.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The next write must not give the file back unchanged: it has no
    /// stored `id`, and Pinkha is about to reference it (§ 5.2, « référencer,
    /// c'est écrire l'id »). Reading never calls this (§ 1.3).
    pub fn claim_id(&mut self) {
        self.claim_id = true;
    }
}

#[derive(Debug, Clone)]
struct BlockSource {
    id: Uuid,
    /// Text between the previous block and this one (unused for the first).
    gap: String,
    source: String,
    separation: Separation,
    /// The link targets this block was read with, to tell whether they still
    /// resolve to the same leaves and books.
    links: Vec<SeenLink>,
}

/// A link target as written in the file, and what it resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SeenLink {
    Leaf {
        target: String,
        id: Uuid,
    },
    SubPage {
        target: String,
        id: Uuid,
    },
    Book {
        target: String,
        id: Uuid,
    },
    /// `[text][label]`: where the definition of the label led.
    Reference {
        label: String,
        definition: Definition,
    },
}

/// What separates two sibling blocks: a blank line, except between list
/// items of the same kind and footnotes (§ 6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Separation {
    Bullet,
    Numbered,
    Todo,
    /// Footnotes stand line after line at the end of a note.
    Footnote,
    Other,
}

impl Separation {
    pub(crate) fn of(content: &BlockContent) -> Self {
        match content {
            BlockContent::BulletedListItem(_) => Self::Bullet,
            BlockContent::NumberedListItem(_) => Self::Numbered,
            BlockContent::Todo { .. } => Self::Todo,
            BlockContent::Footnote { .. } => Self::Footnote,
            _ => Self::Other,
        }
    }

    pub(crate) fn between(previous: Self, next: Self) -> &'static str {
        if previous == next && previous != Self::Other {
            "\n"
        } else {
            "\n\n"
        }
    }
}

/// Writes a leaf as a Markdown file.
pub fn write_leaf(leaf: &Leaf, ctx: &WriteContext<'_>) -> String {
    if let Some(previous) = ctx.previous
        && nothing_changed(leaf, previous, ctx)
    {
        return previous.text.clone();
    }
    let mut out = frontmatter::write(leaf, ctx);
    let previous = ctx.previous;
    let source_order: HashMap<Uuid, usize> = previous
        .map(|p| {
            p.blocks
                .iter()
                .enumerate()
                .map(|(i, b)| (b.id, i))
                .collect()
        })
        .unwrap_or_default();
    let env = block_write::Env {
        links: ctx.links,
        refs: ctx.block_refs,
    };
    // The mark each source block has in the file. An item copied from the
    // source where another number or another delimiter is due would show a
    // stale one, or cut its list in two.
    let definitions = Definitions::in_blocks(&leaf.blocks);
    let source_marks = previous.map(source_marks).unwrap_or_default();
    // The previous block written: its separation, and its index in the
    // source when it was read from there with the same separation.
    let mut last: Option<(Separation, Option<usize>)> = None;
    let mut last_mark: Option<Mark> = None;
    let numbers = block_write::mark_numbers(&leaf.blocks);
    for (block, number) in leaf.blocks.iter().zip(numbers) {
        let separation = Separation::of(&block.content);
        let continued = last_mark.filter(|_| last.is_some_and(|(s, _)| s == separation));
        // Where the block was in the file, when it keeps its kind of separation:
        // the blank lines around it can then stay as they were, even when the
        // block itself is encoded again.
        let placed = previous.and_then(|p| {
            let index = *source_order.get(&block.id)?;
            (p.blocks[index].separation == separation).then_some((index, &p.blocks[index]))
        });
        let placed_mark = placed.and_then(|(index, _)| source_marks.get(index).copied());
        // A list keeps the marks it was written with (`*`, `1)`).
        let mark = Mark::after(continued, placed_mark, block, number);
        let kept = placed.filter(|(_, source)| {
            placed_mark == Some(mark)
                && previous.is_some_and(|p| block_unchanged(block, source, p, &definitions, ctx))
        });
        let gap = match (last, placed) {
            (None, Some((0, _))) if previous.is_some_and(|p| p.frontmatter.is_some()) => {
                previous.map_or("\n", |p| p.body_lead.as_str()).to_string()
            }
            (None, _) => "\n".to_string(),
            (Some((_, Some(prev_index))), Some((index, source))) if index == prev_index + 1 => {
                source.gap.clone()
            }
            (Some((prev_sep, _)), _) => Separation::between(prev_sep, separation).to_string(),
        };
        out.push_str(&gap);
        match kept {
            Some((_, source)) => out.push_str(&source.source),
            None => out.push_str(&block_write::encode_top_level(block, mark, &env)),
        }
        last = Some((separation, placed.map(|(i, _)| i)));
        last_mark = Some(mark);
    }
    match (last, previous) {
        (Some((_, Some(index))), Some(p)) if index + 1 == p.blocks.len() => {
            out.push_str(&p.trailer)
        }
        (Some(_), _) => out.push('\n'),
        (None, Some(p)) if p.blocks.is_empty() => out.push_str(&p.body_lead),
        (None, _) => {}
    }
    out
}

/// Reads a Markdown file as a leaf.
pub fn parse_leaf(text: &str, ctx: &ParseContext<'_>) -> Result<ParsedLeaf, VaultFormatError> {
    let read = frontmatter::read(text, ctx)?;
    let mut leaf = read.leaf;
    let body = &text[read.body_start..];
    let parsed = block_parse::parse_body(body, leaf.id, ctx.links);
    leaf.blocks = parsed.blocks.iter().map(|b| b.block.clone()).collect();
    let block_sources = parsed
        .blocks
        .into_iter()
        .map(|b| BlockSource {
            id: b.block.id,
            gap: b.gap,
            source: b.source,
            separation: Separation::of(&b.block.content),
            links: b.links,
        })
        .collect();
    let source = LeafSource {
        text: text.to_string(),
        frontmatter: read.source,
        body_lead: parsed.lead,
        blocks: block_sources,
        trailer: parsed.trailer,
        snapshot: leaf.clone(),
        file_stem: ctx.file_stem.to_string(),
        refs: parsed.refs.clone(),
        deleted_at: read.deleted_at.clone(),
        edited_outside: read.edited_outside,
        claim_id: false,
    };
    Ok(ParsedLeaf {
        leaf,
        source,
        block_refs: parsed.refs,
        has_stored_id: read.has_stored_id,
        edited_outside: read.edited_outside,
        deleted_at: read.deleted_at,
        frontmatter: read.mapping,
    })
}

impl ParsedLeaf {
    /// Gives blocks the ids a store remembers for them, `derived → kept`.
    ///
    /// A block without `^id` gets an id derived from its position (§ 8.2),
    /// which a structural edit moves. The store maps the ids the next read
    /// will derive back to the ids the app holds, so that a block keeps its
    /// id across a save and a reload. Blocks that carry a `^id` keep theirs.
    pub fn remap_block_ids(&mut self, map: &HashMap<Uuid, Uuid>) {
        if map.is_empty() {
            return;
        }
        let referenced: Vec<Uuid> = self.block_refs.keys().copied().collect();
        let lookup = |id: Uuid| {
            if referenced.contains(&id) {
                id
            } else {
                map.get(&id).copied().unwrap_or(id)
            }
        };
        remap_tree(&mut self.leaf.blocks, &lookup);
        remap_tree(&mut self.source.snapshot.blocks, &lookup);
        for block in &mut self.source.blocks {
            block.id = lookup(block.id);
        }
    }
}

fn remap_tree(blocks: &mut [Block], lookup: &dyn Fn(Uuid) -> Uuid) {
    for block in blocks {
        block.id = lookup(block.id);
        remap_tree(&mut block.children, lookup);
    }
}

/// The whole file can be given back as read: nothing in the leaf, and
/// nothing in what the context says about it, has moved.
fn nothing_changed(leaf: &Leaf, previous: &LeafSource, ctx: &WriteContext<'_>) -> bool {
    let definitions = Definitions::in_blocks(&leaf.blocks);
    !previous.edited_outside
        && !previous.claim_id
        && *leaf == previous.snapshot
        && ctx.file_stem == previous.file_stem
        && *ctx.block_refs == previous.refs
        && ctx.deleted_at == previous.deleted_at.as_deref()
        && ctx
            .row
            .is_none_or(|row| frontmatter::row_unchanged(row, previous))
        && previous
            .blocks
            .iter()
            .all(|b| links_still_resolve(&b.links, ctx.links, &definitions))
}

/// The mark of every source block: its bullet and delimiter as typed, and the
/// number its place gives it, not the digits in the file — `1. 1. 1.` is a
/// valid list, kept as typed while its items keep their places.
fn source_marks(previous: &LeafSource) -> Vec<Mark> {
    previous
        .blocks
        .iter()
        .zip(block_write::mark_numbers(&previous.snapshot.blocks))
        .map(|(block, number)| {
            let text = block.source.trim_start_matches(BLANKS);
            let first = text.chars().next().unwrap_or('-');
            let delimiter = text.trim_start_matches(|c: char| c.is_ascii_digit());
            let default = Mark::default();
            Mark {
                number,
                bullet: match block.separation {
                    Separation::Bullet | Separation::Todo => first,
                    _ => default.bullet,
                },
                delimiter: match block.separation {
                    Separation::Numbered => delimiter.chars().next().unwrap_or('.'),
                    _ => default.delimiter,
                },
            }
        })
        .collect()
}

fn block_unchanged(
    block: &Block,
    source: &BlockSource,
    previous: &LeafSource,
    definitions: &Definitions,
    ctx: &WriteContext<'_>,
) -> bool {
    let Some(old) = previous.snapshot.blocks.iter().find(|b| b.id == block.id) else {
        return false;
    };
    old == block
        && refs_unchanged(block, &previous.refs, ctx.block_refs)
        && links_still_resolve(&source.links, ctx.links, definitions)
}

fn refs_unchanged(
    block: &Block,
    before: &HashMap<Uuid, String>,
    now: &HashMap<Uuid, String>,
) -> bool {
    before.get(&block.id) == now.get(&block.id)
        && block
            .children
            .iter()
            .all(|child| refs_unchanged(child, before, now))
}

fn links_still_resolve(
    links: &[SeenLink],
    vault: &dyn VaultLinks,
    definitions: &Definitions,
) -> bool {
    links.iter().all(|link| match link {
        SeenLink::Leaf { target, id } => vault.leaf_by_target(target).map(|l| l.id) == Some(*id),
        SeenLink::SubPage { target, id } => vault
            .leaf_by_target(target)
            .is_some_and(|l| l.id == *id && l.is_subpage),
        SeenLink::Book { target, id } => vault.book_by_target(target) == Some(*id),
        SeenLink::Reference { label, definition } => definitions.get(label) == Some(definition),
    })
}

/// Markdown with no file around it (a pasted text, a block's source) as
/// blocks with fresh ids. Links to leaves are not resolved: they stay raw.
pub fn read_fragment(markdown: &str) -> Vec<Block> {
    let parsed = block_parse::parse_body(markdown, Uuid::nil(), &LinkTable::default());
    let mut blocks: Vec<Block> = parsed.blocks.into_iter().map(|b| b.block).collect();
    remap_tree(&mut blocks, &|_| Uuid::new_v4());
    blocks
}

/// The table whose header is `lines[at]`, and the index after it.
fn table_in(lines: &[&str], at: usize) -> Option<(Table, usize)> {
    let (source, next) = tables::table_at(lines, at, |_| false)?;
    let inline =
        |cell: &str| inline_parse::parse_inline(cell, &LinkTable::default(), &mut Vec::new());
    Some((source.read(inline), next))
}

/// The table a line typed as `| a | b |` starts: its header, and a blank row
/// to write in. `None` for a line without a bar at each end.
pub fn table_from_header(line: &str) -> Option<Table> {
    let line = line.trim();
    if line.len() < 3 || !line.starts_with('|') || !line.ends_with('|') {
        return None;
    }
    let rule = "|-".repeat(tables::cell_count(line));
    let (table, _) = table_in(&[line, &rule], 0)?;
    let mut table = (!table.has_blank_header()).then_some(table)?;
    table.edit(TableEdit::InsertRow(1)).then_some(table)
}

/// What a pasted text holds beyond paragraphs, as blocks: Markdown, or the
/// rows of a spreadsheet. `None` for plain text, which belongs in the line
/// being written.
pub fn read_pasted(text: &str) -> Option<Vec<Block>> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if let Some(table) = tables::from_spreadsheet(&text) {
        return Some(vec![Block::new(BlockContent::Table(table))]);
    }
    let blocks = read_fragment(text.trim_matches('\n'));
    // Lines that are only indented are no more code here than a tab is a
    // table: code is pasted between fences, or from an editor as plain text.
    let is_fenced = text.contains("```") || text.contains("~~~");
    let is_prose = |block: &Block| {
        block.children.is_empty()
            && match block.content {
                BlockContent::Text(_) | BlockContent::Raw { .. } | BlockContent::Embed { .. } => {
                    true
                }
                BlockContent::Code { .. } => !is_fenced,
                _ => false,
            }
    };
    (!blocks.iter().all(is_prose)).then_some(blocks)
}

/// The reverse of [`read_fragment`], with no newline at the end.
pub fn write_fragment(blocks: &[Block]) -> String {
    let env = block_write::Env {
        links: &LinkTable::default(),
        refs: &HashMap::new(),
    };
    block_write::encode_siblings(blocks, &env).join("\n")
}

/// The leaf codec's rich text ⇄ inline Markdown, for the book codec's title
/// and description (`BaseContext`). A line break is `<br>`, as in a title.
pub struct LeafInline<'a> {
    pub links: &'a dyn VaultLinks,
}

impl InlineMarkdown for LeafInline<'_> {
    fn markdown_of(&self, runs: &[crate::domain::leaf::InlineText]) -> String {
        inline_write::write_inline(runs, self.links).replace('\n', "<br>")
    }

    fn runs_of(&self, markdown: &str) -> Vec<crate::domain::leaf::InlineText> {
        inline_parse::parse_inline(markdown, self.links, &mut Vec::new())
    }
}

/// The leaf id inside a `pinkha://leaf/<uuid>` URL (the older
/// `pinkha://doc/<uuid>` form is read too).
pub(crate) fn leaf_link_id(url: &str) -> Option<Uuid> {
    let rest = url
        .strip_prefix(LEAF_LINK_PREFIX)
        .or_else(|| url.strip_prefix("pinkha://doc/"))?;
    Uuid::parse_str(rest).ok()
}

#[cfg(test)]
mod tests;
