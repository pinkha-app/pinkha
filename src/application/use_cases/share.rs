//! Sending a leaf to someone else — a copy, not a link.
//!
//! A `.pinkha` file carries one leaf, every sub-page it opens, and their cover
//! images. Opened in another Pinkha, it becomes a **fresh copy**: new ids,
//! internal links rewritten to the new ids, nothing shared with the sender's
//! library afterwards. No server and no account are involved — the library
//! still never leaves the device except in a file the user chose to send.
//!
//! ```text
//!   sender                         recipient
//!   root ─┬─ sub-page A            root′ ─┬─ A′
//!         └─ sub-page B ── C              └─ B′ ── C′      (ids all new)
//!   pinkha://leaf/A  ───────────►  pinkha://leaf/A′        (link rewritten)
//!   pinkha://leaf/X  (not sent) ►  plain text               (nowhere to go)
//! ```
//!
//! The bundle is JSON: readable, diffable, and versioned by `format` and
//! `version` so a future Pinkha can refuse — or migrate — what it does not
//! understand. Cover images travel inside it, base 64, keyed by file name;
//! reading and writing those files is the FFI layer's job.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::domain::aside::{for_a_reader, plain_for_a_reader, without_comments};
use crate::domain::callout;
use crate::domain::leaf::{
    Block, BlockContent, InlineStyle, InlineText, Leaf, is_symbol_icon, is_web_address,
    list_numbers,
};
use crate::domain::place::{LeafLink, block_id_for_reference, leaf_links};
use crate::domain::table::{ColumnAlignment, Table};
use crate::domain::task;
use crate::domain::verse::{ONT_ATTRIBUTION, VersePassage, VerseReference};
use crate::domain::{pdf, video};

/// What a `.pinkha` file says it is.
pub const BUNDLE_FORMAT: &str = "app.pinkha.leaf";
/// The newest bundle version this build reads and writes.
pub const BUNDLE_VERSION: u32 = 12;

/// The oldest Pinkha that can read these leaves. A bundle is written at that
/// version, not at the newest: an app that is too old says "update the app"
/// instead of failing, and one that can read the leaf is never turned away.
fn version_needed(leaves: &[Leaf]) -> u32 {
    let has_style = |wanted: fn(&InlineStyle) -> bool| {
        leaves.iter().any(|leaf| {
            any_run(&leaf.title, &leaf.blocks, &|run| {
                run.styles.iter().any(wanted)
            })
        })
    };
    let holds = |wanted: fn(&BlockContent) -> bool| {
        leaves.iter().any(|leaf| any_content(&leaf.blocks, wanted))
    };
    let leads_to_a_place = leaves
        .iter()
        .flat_map(leaf_links)
        .any(|link| link.leaf.is_some() && link.place.is_some());
    if holds(|content| matches!(content, BlockContent::Video { .. })) {
        12
    } else if leads_to_a_place || holds(|content| matches!(content, BlockContent::Pdf { .. })) {
        11
    } else if has_style(|style| *style == InlineStyle::Note) {
        10
    } else if has_style(|style| *style == InlineStyle::Math)
        || holds(|content| matches!(content, BlockContent::Math { .. }))
    {
        9
    } else if holds(|content| matches!(content, BlockContent::Callout { .. })) {
        8
    } else if has_style(|style| matches!(style, InlineStyle::Highlight(_))) {
        7
    } else if has_style(|style| matches!(style, InlineStyle::Footnote(_)))
        || holds(|content| matches!(content, BlockContent::Footnote { .. }))
    {
        6
    } else if has_style(|style| matches!(style, InlineStyle::Image(_) | InlineStyle::Title(_))) {
        5
    } else if holds(|content| matches!(content, BlockContent::Table(_))) {
        4
    } else if has_style(|style| *style == InlineStyle::Code) {
        3
    } else if holds(|content| matches!(content, BlockContent::Image { .. })) {
        2
    } else {
        1
    }
}

fn any_content(blocks: &[Block], wanted: fn(&BlockContent) -> bool) -> bool {
    blocks
        .iter()
        .any(|b| wanted(&b.content) || any_content(&b.children, wanted))
}

fn any_run(title: &[InlineText], blocks: &[Block], wanted: &dyn Fn(&InlineText) -> bool) -> bool {
    title.iter().any(wanted)
        || blocks.iter().any(|block| {
            block.content.rich_texts().into_iter().flatten().any(wanted)
                || any_run(&[], &block.children, wanted)
        })
}

/// One leaf and everything it opens, ready to be written to a file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeafBundle {
    pub format: String,
    pub version: u32,
    /// The leaf the user shared; the others are its sub-pages.
    pub root: Uuid,
    pub leaves: Vec<Leaf>,
    /// Cover file name → image bytes, base 64. Filled by the FFI layer.
    #[serde(default)]
    pub covers: BTreeMap<String, String>,
    /// Image-block file name → original bytes, base 64. Filled by the FFI.
    #[serde(default)]
    pub images: BTreeMap<String, String>,
}

/// A cover stored as a file next to the database (not a preset, not a URL).
pub fn is_local_cover(cover: &str) -> bool {
    !cover.is_empty()
        && !cover.starts_with("cover.")
        && !cover.starts_with("http://")
        && !cover.starts_with("https://")
        && !cover.starts_with("file://")
        && !cover.contains('/')
}

fn plain(text: &[InlineText]) -> String {
    text.iter().map(|t| t.content.as_str()).collect()
}

// ── Collecting ───────────────────────────────────────────────────────────────

/// Every `Leaf { id }` block in a block tree, in order.
fn sub_pages(blocks: &[Block], out: &mut Vec<Uuid>) {
    for block in blocks {
        if let BlockContent::Leaf { id } = &block.content {
            out.push(*id);
        }
        sub_pages(&block.children, out);
    }
}

/// Replaces what cannot travel with what can be read: a book block becomes a
/// line naming the book (books are not part of a leaf bundle).
fn flatten_books(blocks: &mut [Block], title_of_book: &dyn Fn(Uuid) -> Option<String>) {
    for block in blocks.iter_mut() {
        if let BlockContent::Book { id } = block.content {
            let name = title_of_book(id).unwrap_or_else(|| "Book".to_string());
            block.content = BlockContent::Text(vec![InlineText {
                content: format!("📚 {name}"),
                styles: vec![],
            }]);
        }
        flatten_books(&mut block.children, title_of_book);
    }
}

/// The leaf `root` and every sub-page it opens, recursively, once each. A
/// sub-page that no longer exists is skipped: its block is rewritten as text
/// on import, like any link that leads outside the bundle.
pub fn collect_bundle(uow: &dyn UnitOfWork, root: Uuid) -> Result<LeafBundle, PinkhaError> {
    let title_of_book = |id: Uuid| uow.books().load(id).ok().map(|b| plain(&b.title));
    let mut seen = HashSet::new();
    let mut queue = VecDeque::from([root]);
    let mut leaves = Vec::new();
    while let Some(id) = queue.pop_front() {
        if !seen.insert(id) {
            continue;
        }
        let mut leaf = match uow.leaves().load(id) {
            Ok(leaf) => leaf,
            Err(PinkhaError::NotFound(_)) if id != root => continue,
            Err(e) => return Err(e),
        };
        let mut children = Vec::new();
        sub_pages(&leaf.blocks, &mut children);
        queue.extend(children);
        flatten_books(&mut leaf.blocks, &title_of_book);
        let leaf = without_comments(&leaf);
        leaves.push(leaf);
    }
    Ok(LeafBundle {
        format: BUNDLE_FORMAT.to_string(),
        version: version_needed(&leaves),
        root,
        leaves,
        covers: BTreeMap::new(),
        images: BTreeMap::new(),
    })
}

// ── Importing ────────────────────────────────────────────────────────────────

/// The same URL for the copies; `None` when the leaf it leads to stayed behind.
fn remapped_link(url: &str, ids: &HashMap<Uuid, Uuid>) -> Option<String> {
    let Some(link) = LeafLink::parse(url).filter(|link| link.leaf.is_some()) else {
        return Some(url.to_string());
    };
    let leaf = link.leaf.and_then(|old| ids.get(&old)).copied()?;
    Some(
        LeafLink {
            leaf: Some(leaf),
            ..link
        }
        .url(),
    )
}

/// The blocks a link of the bundle names by reference, old id → new id. A
/// block's id comes from its leaf's: the copies must be found as the
/// originals were.
fn referenced_blocks(leaves: &[Leaf], ids: &HashMap<Uuid, Uuid>) -> HashMap<Uuid, Uuid> {
    let mut found = HashMap::new();
    for leaf in leaves {
        for link in leaf_links(leaf) {
            let owner = link.leaf.unwrap_or(leaf.id);
            if let Some(reference) = link.reference()
                && let Some(copy) = ids.get(&owner)
            {
                found.insert(
                    block_id_for_reference(owner, reference),
                    block_id_for_reference(*copy, reference),
                );
            }
        }
    }
    found
}

/// Rewrites links in a run: to the new id when the target travelled, to
/// plain text when it did not.
fn remap_runs(runs: &mut [InlineText], ids: &HashMap<Uuid, Uuid>) {
    for run in runs.iter_mut() {
        run.styles.retain_mut(|style| match style {
            InlineStyle::Link(url) => match remapped_link(url, ids) {
                Some(new) => {
                    *url = new;
                    true
                }
                None => false,
            },
            _ => true,
        });
    }
}

/// Every picture and PDF the bundle's leaves show, once each — what the FFI
/// layer reads into `images` before writing the file.
pub fn image_files(bundle: &LeafBundle) -> Vec<String> {
    files(bundle, |content| match content {
        BlockContent::Image { file, .. } | BlockContent::Pdf { file, .. } => Some(file),
        _ => None,
    })
}

/// The video files of the bundle, which travel apart from the others.
pub fn video_files(bundle: &LeafBundle) -> Vec<String> {
    files(bundle, |content| match content {
        BlockContent::Video { file, .. } => Some(file),
        _ => None,
    })
}

fn files(bundle: &LeafBundle, file_of: fn(&BlockContent) -> Option<&String>) -> Vec<String> {
    fn walk(
        blocks: &[Block],
        file_of: fn(&BlockContent) -> Option<&String>,
        out: &mut Vec<String>,
    ) {
        for block in blocks {
            if let Some(file) = file_of(&block.content)
                && !out.contains(file)
            {
                out.push(file.clone());
            }
            walk(&block.children, file_of, out);
        }
    }
    let mut out = Vec::new();
    for leaf in &bundle.leaves {
        walk(&leaf.blocks, file_of, &mut out);
    }
    out
}

#[cfg(test)]
fn remap_blocks(blocks: &mut [Block], ids: &HashMap<Uuid, Uuid>) {
    remap_blocks_with_images(blocks, ids, &HashMap::new(), &HashMap::new());
}

/// `images` maps each image file of the bundle to the name it was saved
/// under on this device; an image missing from it keeps its old name and
/// shows as "not found" rather than vanishing with its caption.
fn remap_blocks_with_images(
    blocks: &mut [Block],
    ids: &HashMap<Uuid, Uuid>,
    images: &HashMap<String, String>,
    referenced: &HashMap<Uuid, Uuid>,
) {
    for block in blocks.iter_mut() {
        // Block ids are drawn anew too: importing one's own file must not put
        // two blocks with one id in the same library.
        block.id = referenced
            .get(&block.id)
            .copied()
            .unwrap_or_else(Uuid::new_v4);
        for runs in block.content.rich_texts_mut() {
            remap_runs(runs, ids);
        }
        match &mut block.content {
            BlockContent::Leaf { id } => match ids.get(id) {
                Some(new) => *id = *new,
                None => {
                    block.content = BlockContent::Text(vec![InlineText {
                        content: "↳ (page not included)".to_string(),
                        styles: vec![],
                    }])
                }
            },
            BlockContent::Embed { url } => {
                block.content = match remapped_link(url, ids) {
                    Some(url) => BlockContent::Embed { url },
                    None => BlockContent::Text(vec![InlineText {
                        content: "↳ (page not included)".to_string(),
                        styles: vec![],
                    }]),
                };
            }
            BlockContent::Book { .. } => {
                // Collected bundles never carry one (see `flatten_books`); a
                // hand-made file might. Nothing to point at here.
                block.content = BlockContent::Text(vec![InlineText {
                    content: "📚 Book".to_string(),
                    styles: vec![],
                }]);
            }
            // Renamed on import, with the other images of the bundle.
            BlockContent::Image { file, .. }
            | BlockContent::Pdf { file, .. }
            | BlockContent::Video { file, .. } => {
                if let Some(saved) = images.get(file.as_str()) {
                    *file = saved.clone();
                }
            }
            // A verse points at the ONT site, never at a leaf: nothing to remap.
            BlockContent::Divider
            | BlockContent::Breadcrumb
            | BlockContent::Text(_)
            | BlockContent::Heading { .. }
            | BlockContent::Quote { .. }
            | BlockContent::Callout { .. }
            | BlockContent::Todo { .. }
            | BlockContent::BulletedListItem(_)
            | BlockContent::NumberedListItem(_)
            | BlockContent::Table(_)
            | BlockContent::Footnote { .. }
            | BlockContent::Code { .. }
            | BlockContent::Math { .. }
            | BlockContent::Comment { .. }
            | BlockContent::Verse { .. }
            | BlockContent::Raw { .. } => {}
        }
        remap_blocks_with_images(&mut block.children, ids, images, referenced);
    }
}

/// Refuses what this build does not understand, before anything is written.
pub fn check_bundle(bundle: &LeafBundle) -> Result<(), PinkhaError> {
    if bundle.format != BUNDLE_FORMAT {
        return Err(PinkhaError::InvalidOperation(format!(
            "not a Pinkha leaf file (format `{}`)",
            bundle.format
        )));
    }
    if bundle.version > BUNDLE_VERSION {
        return Err(PinkhaError::InvalidOperation(format!(
            "this leaf comes from a newer Pinkha (file version {}, this one reads {BUNDLE_VERSION}) — update the app",
            bundle.version
        )));
    }
    if !bundle.leaves.iter().any(|l| l.id == bundle.root) {
        return Err(PinkhaError::InvalidOperation(
            "the leaf file does not contain its own root leaf".to_string(),
        ));
    }
    Ok(())
}

/// Writes a fresh copy of the bundle into the library and returns the new
/// id of its root leaf.
///
/// `covers` maps each cover file name of the bundle to the name the FFI layer
/// saved it under on this device; a cover missing from it is dropped.
///
/// What belongs to the sender's library is not copied: shelf, pin, manual
/// order, Notion origin. The copy lands at the library root, unlocked — it is
/// the recipient's note now.
pub fn import_bundle(
    uow: &dyn UnitOfWork,
    bundle: LeafBundle,
    covers: &HashMap<String, String>,
    images: &HashMap<String, String>,
) -> Result<Uuid, PinkhaError> {
    check_bundle(&bundle)?;
    let ids: HashMap<Uuid, Uuid> = bundle
        .leaves
        .iter()
        .map(|l| (l.id, Uuid::new_v4()))
        .collect();
    let new_root = ids[&bundle.root];
    let referenced = referenced_blocks(&bundle.leaves, &ids);

    for mut leaf in bundle.leaves {
        let old = leaf.id;
        leaf.id = ids[&old];
        leaf.parent_leaf_id = if old == bundle.root {
            None
        } else {
            Some(
                leaf.parent_leaf_id
                    .and_then(|p| ids.get(&p).copied())
                    .unwrap_or(new_root),
            )
        };
        leaf.shelf_id = None;
        leaf.pinned_at = None;
        leaf.manual_order = None;
        leaf.notion_id = None;
        leaf.locked = false;
        leaf.cover = match leaf.cover.take() {
            Some(c) if is_local_cover(&c) => covers.get(&c).cloned(),
            other => other,
        };
        remap_blocks_with_images(&mut leaf.blocks, &ids, images, &referenced);
        uow.leaves().save(&leaf)?;
    }
    Ok(new_root)
}

// ── Markdown ─────────────────────────────────────────────────────────────────

fn runs_to_markdown(runs: &[InlineText]) -> String {
    let mut out = String::new();
    for run in runs {
        if let Some(label) = run.styles.iter().find_map(|style| match style {
            InlineStyle::Footnote(label) => Some(label),
            _ => None,
        }) {
            out.push_str(&format!("[^{label}]"));
            continue;
        }
        if run.styles.contains(&InlineStyle::Comment) {
            continue;
        }
        let mut text = run.content.clone();
        if run.styles.contains(&InlineStyle::Math) {
            text = format!("${text}$");
        } else if run.styles.contains(&InlineStyle::Code) {
            text = chaqaq::fence_code(&text);
        } else if text.trim().is_empty() {
            out.push_str(&text);
            continue;
        }
        let titled = |url: &str| {
            let title = run.styles.iter().find_map(|style| match style {
                InlineStyle::Title(title) => Some(title.replace('"', "\\\"")),
                _ => None,
            });
            title.map_or_else(|| url.to_string(), |title| format!("{url} \"{title}\""))
        };
        for style in &run.styles {
            if let InlineStyle::Image(url) = style {
                text = format!("![{text}]({})", titled(url));
            }
        }
        for style in &run.styles {
            text = match style {
                InlineStyle::Bold => format!("**{text}**"),
                InlineStyle::Italic => format!("_{text}_"),
                InlineStyle::Strikethrough => format!("~~{text}~~"),
                InlineStyle::Highlight(_) => format!("=={text}=="),
                // An internal link means nothing outside Pinkha: keep the words.
                InlineStyle::Link(url) if url.starts_with("pinkha://") => text,
                InlineStyle::Link(url) => format!("[{text}]({})", titled(url)),
                // Underline and colours have no Markdown form.
                _ => text,
            };
        }
        out.push_str(&text);
    }
    out
}

fn push_quoted(paragraphs: &[String], indent: &str, out: &mut Vec<String>) {
    let lines: Vec<String> = paragraphs
        .join("\n\n")
        .split('\n')
        .map(|line| format!("{indent}> {line}").trim_end().to_string())
        .collect();
    out.push(lines.join("\n"));
}

/// What the Markdown of a block takes from around it.
struct Surroundings<'a> {
    title_of_leaf: &'a dyn Fn(Uuid) -> Option<String>,
    /// 1 under a leaf's title, which is then the only `#`; 0 for blocks alone.
    headings_below: usize,
}

fn blocks_to_markdown(
    blocks: &[Block],
    indent: &str,
    around: &Surroundings,
    out: &mut Vec<String>,
) {
    // Two lists that touch are told apart by their delimiter.
    let mut delimiter = '.';
    let mut follows_a_number = false;
    for (block, ordinal) in blocks.iter().zip(list_numbers(blocks)) {
        let is_numbered = matches!(block.content, BlockContent::NumberedListItem(_));
        if follows_a_number && is_numbered && block.list_start.is_some() {
            delimiter = if delimiter == '.' { ')' } else { '.' };
        }
        follows_a_number = is_numbered;
        // Markdown nests a block under a list item only past its marker:
        // two columns after `- `, three after `1. `.
        let child_indent = match block.content {
            BlockContent::NumberedListItem(_) => {
                format!(
                    "{indent}{}",
                    " ".repeat(format!("{ordinal}{delimiter} ").len())
                )
            }
            BlockContent::Footnote { .. } => format!("{indent}    "),
            _ => format!("{indent}  "),
        };
        let line = match &block.content {
            BlockContent::Text(runs) => format!("{indent}{}", runs_to_markdown(runs)),
            BlockContent::Heading { text, level } => {
                let lowest = 1 + around.headings_below;
                let hashes = "#".repeat((*level as usize + around.headings_below).clamp(lowest, 6));
                format!("{hashes} {}", runs_to_markdown(text))
            }
            // Every line of a quote, its blocks included, carries its `>`.
            BlockContent::Callout { kind, title, .. } => {
                let mut inside = Vec::new();
                blocks_to_markdown(&block.children, "", around, &mut inside);
                let words = match runs_to_markdown(title) {
                    words if words.trim().is_empty() => callout::default_title(kind),
                    words => words,
                };
                inside.insert(0, format!("**{words}**"));
                push_quoted(&inside, indent, out);
                continue;
            }
            BlockContent::Quote { icon, text } => {
                let words = runs_to_markdown(text);
                let mut inside = Vec::new();
                blocks_to_markdown(&block.children, "", around, &mut inside);
                // An SF Symbol icon is a name only the app can draw: outside
                // it, the callout keeps its words and drops the icon.
                let first = match icon.as_deref() {
                    Some(icon) if !icon.is_empty() && !is_symbol_icon(icon) => {
                        format!("{icon} {words}")
                    }
                    _ => words,
                };
                if !first.is_empty() || inside.is_empty() {
                    inside.insert(0, first);
                }
                push_quoted(&inside, indent, out);
                continue;
            }
            BlockContent::Todo { text, .. } => {
                let state = block.task_state().unwrap_or(task::OPEN);
                format!("{indent}- [{state}] {}", runs_to_markdown(text))
            }
            BlockContent::BulletedListItem(runs) => format!("{indent}- {}", runs_to_markdown(runs)),
            BlockContent::NumberedListItem(runs) => {
                format!("{indent}{ordinal}{delimiter} {}", runs_to_markdown(runs))
            }
            BlockContent::Code { language, text } => format!("```{language}\n{text}\n```"),
            // Markdown cannot carry a local file: the caption stands in.
            // One on the web can be shown by whoever reads this.
            BlockContent::Image { file, caption, .. } if is_web_address(file) => {
                format!("{indent}![{}]({file})", plain(caption))
            }
            BlockContent::Image { caption, .. } if plain(caption).trim().is_empty() => {
                format!("{indent}🖼 Image")
            }
            BlockContent::Image { caption, .. } => {
                format!("{indent}🖼 {}", runs_to_markdown(caption))
            }
            BlockContent::Footnote { label, text } => {
                format!("{indent}[^{label}]: {}", runs_to_markdown(text))
            }
            BlockContent::Table(table) => table_to_markdown(table, indent),
            BlockContent::Math { tex } => {
                let source = tex.replace('\n', &format!("\n{indent}"));
                format!("{indent}$$\n{indent}{source}\n{indent}$$")
            }
            BlockContent::Divider => "---".to_string(),
            BlockContent::Leaf { id } => format!(
                "{indent}→ {}",
                (around.title_of_leaf)(*id).unwrap_or_else(|| "Untitled".to_string())
            ),
            BlockContent::Embed { url } if LeafLink::parse(url).is_some() => continue,
            BlockContent::Pdf { file, .. } => format!("{indent}📄 {}", pdf::title(file)),
            BlockContent::Video { file, .. } => format!("{indent}🎬 {}", video::title(file)),
            BlockContent::Embed { url } => format!("{indent}{url}"),
            BlockContent::Verse { reference, passage } => {
                match verse_to_markdown(reference, passage.as_ref(), indent) {
                    Some(quote) => quote,
                    None => continue,
                }
            }
            // Already Markdown: shared as it was written.
            BlockContent::Raw { markdown } => format!("{indent}{markdown}"),
            // A comment is gone by now (`for_a_reader`): never written here.
            BlockContent::Book { .. } | BlockContent::Breadcrumb | BlockContent::Comment { .. } => {
                continue;
            }
        };
        out.push(line);
        blocks_to_markdown(&block.children, &child_indent, around, out);
    }
}

fn table_to_markdown(table: &Table, indent: &str) -> String {
    let line = |cells: Vec<String>| format!("{indent}| {} |", cells.join(" | "));
    let row = |cells: &Vec<Vec<InlineText>>| {
        line(
            cells
                .iter()
                .map(|cell| {
                    runs_to_markdown(cell)
                        .replace('|', "\\|")
                        .replace('\n', "<br>")
                })
                .collect(),
        )
    };
    let rule = table.alignments().iter().map(|alignment| {
        match alignment {
            ColumnAlignment::Natural => "---",
            ColumnAlignment::Left => ":--",
            ColumnAlignment::Center => ":-:",
            ColumnAlignment::Right => "--:",
        }
        .to_string()
    });
    let mut lines = vec![row(&table.rows()[0]), line(rule.collect())];
    lines.extend(table.rows()[1..].iter().map(row));
    lines.join("\n")
}

/// A verse block as a quotation, followed by where it comes from: the
/// attribution and the link travel with the text, wherever it is pasted.
/// `None` for a reference that names no passage (nothing to point at).
fn verse_to_markdown(
    reference: &str,
    passage: Option<&VersePassage>,
    indent: &str,
) -> Option<String> {
    let parsed = VerseReference::parse(reference).ok()?;
    let source = match passage {
        Some(p) => format!("{}, {ONT_ATTRIBUTION}", p.label()),
        None => ONT_ATTRIBUTION.to_string(),
    };
    let mut lines = Vec::new();
    if let Some(p) = passage {
        lines.push(format!("{indent}> {}", p.plain_text()));
        lines.push(format!("{indent}>"));
    }
    lines.push(format!("{indent}> — {source} · {}", parsed.web_url()));
    Some(lines.join("\n"))
}

/// The leaf as Markdown, for any app that is not Pinkha. Sub-pages appear as
/// their titles; Pinkha-internal links keep their words and lose their target.
pub fn leaf_to_markdown(leaf: &Leaf, title_of_leaf: &dyn Fn(Uuid) -> Option<String>) -> String {
    let leaf = for_a_reader(leaf);
    let mut lines = Vec::new();
    let title = plain(&leaf.title);
    if !title.trim().is_empty() {
        lines.push(format!("# {title}"));
    }
    let around = Surroundings {
        title_of_leaf,
        headings_below: 1,
    };
    blocks_to_markdown(&leaf.blocks, "", &around, &mut lines);
    let mut text = lines.join("\n\n");
    text.push('\n');
    text
}

/// Blocks on their own as Markdown, for any app that is not Pinkha. The items
/// of a list are not set apart by blank lines: this is read where it lands,
/// a message as often as a Markdown file.
pub(super) fn blocks_to_text(
    blocks: Vec<Block>,
    title_of_leaf: &dyn Fn(Uuid) -> Option<String>,
) -> String {
    let mut alone = Leaf::new(vec![]);
    alone.blocks = blocks;
    let mut lines = Vec::new();
    let around = Surroundings {
        title_of_leaf,
        headings_below: 0,
    };
    blocks_to_markdown(&for_a_reader(&alone).blocks, "", &around, &mut lines);
    let mut text = String::new();
    let mut follows_an_item = false;
    for line in lines {
        let is_item = is_list_item(&line);
        if !text.is_empty() {
            text.push_str(if follows_an_item && is_item {
                "\n"
            } else {
                "\n\n"
            });
        }
        text.push_str(&line);
        follows_an_item = is_item;
    }
    text
}

fn is_list_item(line: &str) -> bool {
    let line = line.trim_start();
    let after_number = line.trim_start_matches(|c: char| c.is_ascii_digit());
    line.starts_with("- ")
        || (after_number.len() < line.len()
            && (after_number.starts_with(". ") || after_number.starts_with(") ")))
}

/// The title of a leaf of the library, as another app may read it.
pub(super) fn title_in(uow: &dyn UnitOfWork, id: Uuid) -> Option<String> {
    let leaf = uow.leaves().load(id).ok()?;
    Some(plain_for_a_reader(&leaf.title))
}

/// Markdown of a stored leaf, sub-page titles looked up in the library.
pub fn export_leaf_markdown(uow: &dyn UnitOfWork, leaf_id: Uuid) -> Result<String, PinkhaError> {
    let leaf = uow.leaves().load(leaf_id)?;
    Ok(leaf_to_markdown(&leaf, &|id| title_in(uow, id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(content: &str, styles: Vec<InlineStyle>) -> InlineText {
        InlineText {
            content: content.to_string(),
            styles,
        }
    }

    fn block(content: BlockContent) -> Block {
        Block::new(content)
    }

    #[test]
    fn markdown_renders_each_block_kind() {
        let mut leaf = Leaf::new(vec![run("Title", vec![])]);
        leaf.blocks = vec![
            block(BlockContent::Heading {
                text: vec![run("Part", vec![])],
                level: 1,
            }),
            block(BlockContent::Text(vec![
                run("bold", vec![InlineStyle::Bold]),
                run(" and ", vec![]),
                run(
                    "site",
                    vec![InlineStyle::Link("https://example.com".into())],
                ),
            ])),
            block(BlockContent::Todo {
                text: vec![run("done", vec![])],
                done: true,
            }),
            block(BlockContent::BulletedListItem(vec![run("item", vec![])])),
            block(BlockContent::Quote {
                icon: Some("💡".into()),
                text: vec![run("tip", vec![])],
            }),
            block(BlockContent::Code {
                language: "rust".into(),
                text: "fn main() {}".into(),
            }),
            block(BlockContent::Divider),
        ];
        let md = leaf_to_markdown(&leaf, &|_| None);
        assert_eq!(
            md,
            "# Title\n\n## Part\n\n**bold** and [site](https://example.com)\n\n- [x] done\n\n- item\n\n> 💡 tip\n\n```rust\nfn main() {}\n```\n\n---\n"
        );
    }

    #[test]
    fn markdown_numbers_each_list_and_nests_under_its_item() {
        let numbered = |text: &str| block(BlockContent::NumberedListItem(vec![run(text, vec![])]));
        let mut parent = numbered("two");
        parent.children = vec![numbered("inner one"), numbered("inner two")];
        let mut leaf = Leaf::new(vec![]);
        leaf.blocks = vec![
            numbered("one"),
            parent,
            numbered("three"),
            block(BlockContent::Text(vec![run("between", vec![])])),
            numbered("again"),
        ];
        assert_eq!(
            leaf_to_markdown(&leaf, &|_| None),
            "1. one\n\n2. two\n\n   1. inner one\n\n   2. inner two\n\n3. three\n\nbetween\n\n1. again\n"
        );
    }

    #[test]
    fn markdown_drops_a_symbol_icon_but_keeps_an_emoji() {
        let mut leaf = Leaf::new(vec![]);
        leaf.blocks = vec![
            block(BlockContent::Quote {
                icon: Some("sf:lightbulb.fill".into()),
                text: vec![run("symbol", vec![])],
            }),
            block(BlockContent::Quote {
                icon: Some("💡".into()),
                text: vec![run("emoji", vec![])],
            }),
            block(BlockContent::Quote {
                icon: Some(String::new()),
                text: vec![run("blank", vec![])],
            }),
        ];
        assert_eq!(
            leaf_to_markdown(&leaf, &|_| None),
            "> symbol\n\n> 💡 emoji\n\n> blank\n"
        );
    }

    #[test]
    fn markdown_does_not_wrap_whitespace_in_markers() {
        let mut leaf = Leaf::new(vec![]);
        leaf.blocks = vec![block(BlockContent::Text(vec![
            run("a", vec![]),
            run(" ", vec![InlineStyle::Bold]),
            run("b", vec![]),
        ]))];
        assert_eq!(leaf_to_markdown(&leaf, &|_| None), "a b\n");
    }

    #[test]
    fn nested_blocks_are_indented() {
        let mut parent = block(BlockContent::BulletedListItem(vec![run("parent", vec![])]));
        parent.children = vec![block(BlockContent::BulletedListItem(vec![run(
            "child",
            vec![],
        )]))];
        let mut leaf = Leaf::new(vec![]);
        leaf.blocks = vec![parent];
        assert_eq!(
            leaf_to_markdown(&leaf, &|_| None),
            "- parent\n\n  - child\n"
        );
    }

    #[test]
    fn local_covers_are_told_apart_from_presets_and_urls() {
        assert!(is_local_cover("4f2a.jpg"));
        assert!(!is_local_cover("cover.clay"));
        assert!(!is_local_cover("https://example.com/a.jpg"));
        assert!(!is_local_cover("../escape.jpg"));
        assert!(!is_local_cover(""));
    }

    #[test]
    fn remapping_draws_new_block_ids_and_drops_unknown_targets() {
        let kept = Uuid::new_v4();
        let gone = Uuid::new_v4();
        let new = Uuid::new_v4();
        let ids = HashMap::from([(kept, new)]);
        let mut blocks = vec![
            block(BlockContent::Leaf { id: kept }),
            block(BlockContent::Leaf { id: gone }),
            block(BlockContent::Embed {
                url: format!("pinkha://leaf/{gone}"),
            }),
        ];
        let old_ids: Vec<Uuid> = blocks.iter().map(|b| b.id).collect();
        remap_blocks(&mut blocks, &ids);
        assert!(blocks.iter().zip(&old_ids).all(|(b, old)| b.id != *old));
        assert!(matches!(blocks[0].content, BlockContent::Leaf { id } if id == new));
        assert!(matches!(&blocks[1].content, BlockContent::Text(_)));
        assert!(matches!(&blocks[2].content, BlockContent::Text(_)));
    }
}
