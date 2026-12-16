//! `MarkdownVaultStore`: the repository ports on a vault of Markdown files
//! (phase 1C of `PINKHA-CLOUD.md`; format in `VAULT-FORMAT.md`).
//!
//! One store implements [`LeafRepository`], [`BookRepository`] and
//! [`ShelfRepository`], so the use cases run unchanged on files. It sits on
//! two ports and one cache:
//!
//! ```text
//!   use cases ──► LeafRepository / BookRepository / ShelfRepository
//!                          │
//!                 MarkdownVaultStore ── leaf_format / book_format (pure codecs)
//!                   │            │
//!          VaultFileSystem     Index (SQLite, rebuildable from the files)
//!       (std::fs, memory; phase 2: NSFileCoordinator)
//! ```
//!
//! The rules it keeps (§ 1.3, § 2, § 5, § 9.7, § 17):
//!
//! - **reading never writes**: opening, indexing and loading change no file;
//! - `.obsidian/` is never read or written; `.pinkha/` is not indexed;
//!   `.trash/` is the Compost, shared with Obsidian: read whatever its
//!   layout, never live, never searched;
//! - **Pinkha deletes no file**: discarding moves an item to
//!   `.trash/<its path>`, restoring moves it back (a shelf goes with its
//!   folder, leaves included — decision O13), and a purge hands it to the
//!   system trash, or fails and leaves it where it is;
//! - a leaf is rewritten from its previous source, so untouched blocks keep
//!   their bytes; a `.base` is written only when its meaning changes;
//! - renaming a leaf rewrites the links that target it; renaming a column
//!   rewrites the rows, and resumes after an interruption;
//! - a file without `id` keeps a provisional one until Pinkha first writes it.
//!
//! [`LeafRepository`]: crate::application::repository::LeafRepository
//! [`BookRepository`]: crate::application::book_repository::BookRepository
//! [`ShelfRepository`]: crate::application::shelf_repository::ShelfRepository

mod books;
pub mod fs;
mod index;
mod leaves;
mod links;
pub mod paths;
mod scan;
mod shelf_file;
mod shelves;
mod write;

use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::domain::leaf::{Block, BlockContent, InlineStyle, InlineText};
use crate::infrastructure::vault::VaultFormatError;
use crate::infrastructure::vault::dates::WallClockZone;

pub use fs::{
    DirEntry, Download, EntryKind, FileStat, Fingerprint, MemoryFileSystem, ReadOutcome,
    StdFileSystem, VaultCondition, VaultFileSystem, WalkEntry,
};
pub use index::Place;

use index::Index;

/// The time zone the store reads and writes dates in, shareable across threads.
pub trait StoreZone: WallClockZone + Send + Sync {}
impl<T: WallClockZone + Send + Sync> StoreZone for T {}

/// The repositories of a Markdown vault. See the module documentation.
pub struct MarkdownVaultStore {
    fs: Arc<dyn VaultFileSystem>,
    zone: Box<dyn StoreZone>,
    index: Mutex<Index>,
}

/// What one operation sees: the files, the zone, the locked index.
pub(crate) struct Vault<'a> {
    fs: &'a dyn VaultFileSystem,
    zone: &'a dyn WallClockZone,
    index: &'a Index,
    /// Book schemas read during this operation, by book id.
    schemas: std::cell::RefCell<std::collections::HashMap<Uuid, crate::domain::book::Book>>,
    /// What the index knew of the items it forgot during this operation:
    /// an iCloud placeholder keeps that record (PHASE-2 § 3.2).
    remembered: std::cell::RefCell<scan::Remembered>,
}

impl MarkdownVaultStore {
    /// Opens the vault behind `fs`, with its index at `index_path` (outside
    /// the vault; `":memory:"` for an index that lives as long as the store),
    /// and indexes every file. Reading writes nothing in the vault.
    pub fn open(
        fs: Arc<dyn VaultFileSystem>,
        index_path: &str,
        zone: Box<dyn StoreZone>,
    ) -> Result<Self, PinkhaError> {
        let store = Self {
            fs,
            zone,
            index: Mutex::new(Index::open(index_path)?),
        };
        store.rebuild_index()?;
        Ok(store)
    }

    /// A vault in memory, with its index in memory, in the device's zone:
    /// for tests.
    pub fn in_memory() -> Result<(Self, Arc<MemoryFileSystem>), PinkhaError> {
        let fs = Arc::new(MemoryFileSystem::new());
        let store = Self::open(
            fs.clone(),
            ":memory:",
            Box::new(crate::infrastructure::vault::dates::LocalZone),
        )?;
        Ok((store, fs))
    }

    /// Forgets the index and reads the whole vault again (§ 5.1): a file
    /// renamed or moved outside the app is found by its `id`. Then finishes
    /// any column rename an interruption left half done (§ 9.7) — the only
    /// writes a reindex makes, and they complete a change Pinkha started.
    pub fn rebuild_index(&self) -> Result<(), PinkhaError> {
        self.with(|vault| {
            vault.rebuild()?;
            vault.finish_pending_renames()
        })
    }

    /// Live leaves whose title or text contains `query` (accents, case and
    /// dashes folded, as the app's search does), answered by the index.
    pub fn search_leaves(
        &self,
        query: &str,
    ) -> Result<Vec<crate::domain::leaf::LeafMeta>, PinkhaError> {
        let folded = crate::application::text_fold::fold_query(query);
        self.with(|vault| {
            Ok(vault
                .index
                .search_live_leaves(&folded)?
                .iter()
                .map(index::LeafRecord::meta)
                .collect())
        })
    }

    /// The live leaves whose file is an iCloud placeholder: listed like the
    /// others, from what the index knew, but not readable until they
    /// download (PHASE-2 § 3.2). The app greys them out.
    pub fn unavailable_leaves(&self) -> Result<Vec<Uuid>, PinkhaError> {
        self.with(|vault| {
            Ok(vault
                .index
                .leaves(index::Place::Live)?
                .into_iter()
                .filter(|r| !r.available)
                .map(|r| r.id)
                .collect())
        })
    }

    /// The vault path of a leaf, live or composted: for tests and tooling.
    pub fn leaf_path(&self, id: Uuid) -> Result<Option<String>, PinkhaError> {
        self.with(|vault| Ok(vault.index.leaf(id)?.map(|r| r.path)))
    }

    /// The vault folder of a shelf, live or composted.
    pub fn shelf_path(&self, id: Uuid) -> Result<Option<String>, PinkhaError> {
        self.with(|vault| Ok(vault.index.shelf(id)?.map(|r| r.path)))
    }

    /// The vault folder of a book, live or composted.
    pub fn book_path(&self, id: Uuid) -> Result<Option<String>, PinkhaError> {
        self.with(|vault| Ok(vault.index.book(id)?.map(|r| r.path)))
    }

    fn with<T>(
        &self,
        work: impl FnOnce(&Vault<'_>) -> Result<T, PinkhaError>,
    ) -> Result<T, PinkhaError> {
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let vault = Vault {
            fs: self.fs.as_ref(),
            zone: self.zone.as_ref(),
            index: &index,
            schemas: Default::default(),
            remembered: Default::default(),
        };
        work(&vault).map_err(vault_error)
    }
}

/// The store's errors as the use cases see them: a placeholder met on the
/// way says so, whichever file it was.
fn vault_error(error: PinkhaError) -> PinkhaError {
    if let PinkhaError::Io(io) = &error
        && let Some(VaultCondition::NotDownloaded { path }) = VaultCondition::of(io)
    {
        return PinkhaError::NotDownloaded { path: path.clone() };
    }
    error
}

// ---------------------------------------------------------------------------
// Small shared helpers
// ---------------------------------------------------------------------------

pub(crate) fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub(crate) fn time_text(time: Option<SystemTime>) -> String {
    time.map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339())
        .unwrap_or_else(now)
}

/// The SHA-256 of a file's text: the form the host recomputes (§ 4.3).
pub(crate) fn fingerprint(text: &str) -> String {
    Fingerprint::of(text.as_bytes()).into_string()
}

pub(crate) fn plain(runs: &[InlineText]) -> String {
    runs.iter().map(|r| r.content.as_str()).collect()
}

pub(crate) fn format_error(path: &str, error: VaultFormatError) -> PinkhaError {
    PinkhaError::InvalidOperation(format!("{path}: {error}"))
}

/// The plain text of a block tree, for search.
pub(crate) fn body_text(blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        let text = match &block.content {
            BlockContent::Text(runs)
            | BlockContent::BulletedListItem(runs)
            | BlockContent::NumberedListItem(runs)
            | BlockContent::Heading { text: runs, .. }
            | BlockContent::Quote { text: runs, .. }
            | BlockContent::Todo { text: runs, .. }
            | BlockContent::Image { caption: runs, .. } => plain(runs),
            BlockContent::Code { text, .. } => text.clone(),
            BlockContent::Raw { markdown } => markdown.clone(),
            BlockContent::Embed { url } => url.clone(),
            BlockContent::Verse { reference, .. } => reference.clone(),
            BlockContent::Divider
            | BlockContent::Breadcrumb
            | BlockContent::Book { .. }
            | BlockContent::Leaf { .. } => String::new(),
        };
        if !text.is_empty() {
            out.push_str(&text);
            out.push('\n');
        }
        out.push_str(&body_text(&block.children));
    }
    out
}

/// Every leaf and book a block tree points to: the backlinks of § 5.4.
pub(crate) fn link_targets(blocks: &[Block], out: &mut Vec<Uuid>) {
    use crate::infrastructure::vault::leaf_format::leaf_link_id;
    let push = |id: Uuid, out: &mut Vec<Uuid>| {
        if !out.contains(&id) {
            out.push(id);
        }
    };
    for block in blocks {
        let runs: &[InlineText] = match &block.content {
            BlockContent::Text(runs)
            | BlockContent::BulletedListItem(runs)
            | BlockContent::NumberedListItem(runs)
            | BlockContent::Heading { text: runs, .. }
            | BlockContent::Quote { text: runs, .. }
            | BlockContent::Todo { text: runs, .. }
            | BlockContent::Image { caption: runs, .. } => runs,
            _ => &[],
        };
        for run in runs {
            for style in &run.styles {
                if let InlineStyle::Link(url) = style
                    && let Some(id) = leaf_link_id(url)
                {
                    push(id, out);
                }
            }
        }
        match &block.content {
            BlockContent::Leaf { id } | BlockContent::Book { id } => push(*id, out),
            BlockContent::Embed { url } => {
                if let Some(id) = leaf_link_id(url) {
                    push(id, out);
                }
            }
            _ => {}
        }
        link_targets(&block.children, out);
    }
}

#[cfg(test)]
mod placeholder_tests;
#[cfg(test)]
mod tests;
