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

mod assets;
pub mod backup;
mod books;
pub mod fs;
mod import;
mod index;
mod leaves;
mod lens;
mod links;
mod mirror;
pub mod paths;
mod refresh;
mod scan;
mod shelf_file;
mod shelves;
mod write;

use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use uuid::Uuid;
use yaml_rust2::Yaml;

use crate::application::error::PinkhaError;
use crate::domain::leaf::{Block, BlockContent, InlineStyle, InlineText};
use crate::domain::tag;
use crate::domain::{pdf, video};
use crate::infrastructure::vault::VaultFormatError;
use crate::infrastructure::vault::dates::WallClockZone;

pub use assets::{AssetArrivals, AssetCatchUp, AssetFetch, DeviceFolders};
pub use backup::{CaptureState, CapturedFile, ItemKind, RestoreReport};
pub use fs::{
    DirEntry, Download, EntryKind, FileStat, Fingerprint, MemoryFileSystem, ReadOutcome,
    StdFileSystem, VaultCondition, VaultFileSystem, WalkEntry,
};
pub use import::{AssetWrite, Inventory, Whereabouts};
pub use index::Place;

use index::Index;
use lens::Lens;

/// The time zone the store reads and writes dates in, shareable across threads.
pub trait StoreZone: WallClockZone + Send + Sync {}
impl<T: WallClockZone + Send + Sync> StoreZone for T {}

/// The repositories of a Markdown vault. See the module documentation.
pub struct MarkdownVaultStore {
    fs: Arc<dyn VaultFileSystem>,
    /// The app's caches (verse passages); `None`: the vault's `.pinkha/`.
    cache: Option<Arc<dyn VaultFileSystem>>,
    zone: Box<dyn StoreZone>,
    index: Mutex<Index>,
    /// Answers what the index alone knows (lists, titles, paths). A refresh
    /// holds `index` for as long as iCloud takes to hand the files over; the
    /// app draws its lists from the main thread and must not wait for that.
    reader: Option<Mutex<Index>>,
    /// The same for what also reads files (a leaf, a book): apart from
    /// `reader`, so that a file slow to come does not hold the lists.
    file_reader: Option<Mutex<Index>>,
    /// Per leaf, the fingerprint of the text the last `load` served (§ 4.3
    /// of PHASE-2-VAULT-APP): what the editor's model was built from. A
    /// `save` whose file no longer holds that text is a conflict.
    served: Mutex<std::collections::HashMap<Uuid, String>>,
}

/// What one operation sees: the files, the zone, the locked index.
pub(crate) struct Vault<'a> {
    fs: &'a dyn VaultFileSystem,
    /// The same files, for what only a [`Lens`] does: batches.
    lens: &'a Lens<'a>,
    /// Where verse passages are cached, and in which folder of it.
    cache: &'a dyn VaultFileSystem,
    passages_dir: &'a str,
    zone: &'a dyn WallClockZone,
    index: &'a Index,
    /// Book schemas read during this operation, by book id.
    schemas: std::cell::RefCell<std::collections::HashMap<Uuid, crate::domain::book::Book>>,
    /// What the index knew of the items it forgot during this operation:
    /// an iCloud placeholder keeps that record (PHASE-2 § 3.2).
    remembered: std::cell::RefCell<scan::Remembered>,
    /// The link names the leaf being parsed could not resolve.
    misses: std::cell::RefCell<std::collections::BTreeSet<String>>,
    /// Set by an incremental refresh: what it cannot do as a full rebuild
    /// would (two files claiming one id, an id that changed) is noted in
    /// `escalate`, and the refresh hands over to a full rebuild.
    strict: std::cell::Cell<bool>,
    escalate: std::cell::Cell<bool>,
    /// The text a `save` expects to find on disk: (leaf, fingerprint served).
    guard: std::cell::RefCell<Option<(Uuid, String)>>,
    /// Every leaf file written: (leaf, fingerprint before, fingerprint after).
    written: std::cell::RefCell<Vec<(Uuid, String, String)>>,
}

impl MarkdownVaultStore {
    /// Opens the vault behind `fs`, with its index at `index_path` (outside
    /// the vault; `":memory:"` for an index that lives as long as the store).
    /// An index built by this version catches up with what changed
    /// ([`MarkdownVaultStore::refresh`]); any other is rebuilt from the
    /// files. Reading writes nothing in the vault.
    pub fn open(
        fs: Arc<dyn VaultFileSystem>,
        index_path: &str,
        zone: Box<dyn StoreZone>,
    ) -> Result<Self, PinkhaError> {
        Self::open_with_cache(fs, index_path, zone, None)
    }

    /// [`MarkdownVaultStore::open`], with the caches the app can refetch
    /// (verse passages) in `cache` — the app's own caches folder, outside
    /// the vault (PHASE-2-VAULT-APP § 10: a cache never travels through
    /// iCloud). Without it, they go to the vault's `.pinkha/`.
    pub fn open_with_cache(
        fs: Arc<dyn VaultFileSystem>,
        index_path: &str,
        zone: Box<dyn StoreZone>,
        cache: Option<Arc<dyn VaultFileSystem>>,
    ) -> Result<Self, PinkhaError> {
        let store = Self {
            fs,
            cache,
            zone,
            index: Mutex::new(Index::open(index_path)?),
            reader: Index::open_reader(index_path)?.map(Mutex::new),
            file_reader: Index::open_reader(index_path)?.map(Mutex::new),
            served: Mutex::new(std::collections::HashMap::new()),
        };
        store.with(|vault| vault.refresh(None).map(|_| ()))?;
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
        self.with(|vault| vault.full_rebuild().map(|_| ()))
    }

    /// Catches the index up with the files (PHASE-2-VAULT-APP § 7.1): the
    /// whole vault for `None`, else the given paths (a folder with all it
    /// holds). One `walk`, a comparison with what the index knew, one
    /// `read_many` for what changed; only folders whose structure changed
    /// are read again. Gives the leaves whose record changed, appeared or
    /// went away, for the app to reload what shows them.
    pub fn refresh(&self, paths: Option<&[String]>) -> Result<Vec<Uuid>, PinkhaError> {
        self.with(|vault| vault.refresh(paths))
    }

    /// The whole index as canonical text: every record, link, unresolved
    /// name and file row, sorted. For tests that compare two indexes (an
    /// incremental refresh against a full rebuild).
    #[doc(hidden)]
    pub fn index_dump(&self) -> Result<String, PinkhaError> {
        self.with(|vault| {
            let mut out = String::new();
            for place in [index::Place::Live, index::Place::Compost] {
                for record in vault.index.leaves(place)? {
                    out.push_str(&serde_json::to_value(&record)?.to_string());
                    out.push('\n');
                }
                for record in vault.index.shelves(place)? {
                    out.push_str(&serde_json::to_value(&record)?.to_string());
                    out.push('\n');
                }
                for record in vault.index.books(place)? {
                    out.push_str(&serde_json::to_value(&record)?.to_string());
                    out.push('\n');
                }
            }
            for (source, target) in vault.index.all_links()? {
                out.push_str(&format!("link {source} -> {target}\n"));
            }
            for (path, row) in vault.index.files_within("")? {
                out.push_str(&format!("file {path} {row:?}\n"));
            }
            Ok(out)
        })
    }

    /// The live leaves whose file iCloud holds unresolved versions of
    /// (PHASE-2-VAULT-APP § 4.2), as of the last refresh.
    pub fn conflicted_leaves(&self) -> Result<Vec<Uuid>, PinkhaError> {
        self.read(|index| {
            let mut out = Vec::new();
            for (path, row) in index.files_within("")? {
                if row.has_conflicts
                    && let Some(leaf) = index.leaf_at(&path)?
                    && leaf.place == index::Place::Live
                {
                    out.push(leaf.id);
                }
            }
            Ok(out)
        })
    }

    /// Live leaves whose title or text contains `query` (accents, case and
    /// dashes folded, as the app's search does), answered by the index.
    pub fn search_leaves(
        &self,
        query: &str,
    ) -> Result<Vec<crate::domain::leaf::LeafMeta>, PinkhaError> {
        let folded = crate::application::text_fold::fold_query(query);
        self.read(|index| {
            Ok(index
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
        self.read(|index| {
            Ok(index
                .leaves(Place::Live)?
                .into_iter()
                .filter(|r| !r.available)
                .map(|r| r.id)
                .collect())
        })
    }

    /// The vault path of a leaf, live or composted: for tests and tooling.
    pub fn leaf_path(&self, id: Uuid) -> Result<Option<String>, PinkhaError> {
        self.read(|index| Ok(index.leaf(id)?.map(|r| r.path)))
    }

    /// The vault folder of a shelf, live or composted.
    pub fn shelf_path(&self, id: Uuid) -> Result<Option<String>, PinkhaError> {
        self.read(|index| Ok(index.shelf(id)?.map(|r| r.path)))
    }

    /// The vault folder of a book, live or composted.
    pub fn book_path(&self, id: Uuid) -> Result<Option<String>, PinkhaError> {
        self.read(|index| Ok(index.book(id)?.map(|r| r.path)))
    }

    /// Reads the index without waiting for a refresh or a write under way:
    /// the answer is the last committed state, this store's finished writes
    /// included. For work that touches no file and changes nothing.
    fn read<T>(
        &self,
        work: impl FnOnce(&Index) -> Result<T, PinkhaError>,
    ) -> Result<T, PinkhaError> {
        let index = self.reader.as_ref().unwrap_or(&self.index);
        work(&index.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn with<T>(
        &self,
        work: impl FnOnce(&Vault<'_>) -> Result<T, PinkhaError>,
    ) -> Result<T, PinkhaError> {
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        self.view(&index, |vault| {
            let outcome = work(vault);
            // What Pinkha wrote is known by its bytes, not yet by its date. A
            // failure here costs only a reread at the next refresh.
            let _ = vault.note_touches(vault.lens.take_touches());
            // A leaf Pinkha rewrote from the text it served (a pin, a rename…)
            // is still served; one that had changed elsewhere stays in conflict.
            let mut served = self.served.lock().unwrap_or_else(|e| e.into_inner());
            for (id, before, after) in vault.written.take() {
                if served.get(&id) == Some(&before) {
                    served.insert(id, after);
                }
            }
            outcome.map_err(vault_error)
        })
    }

    /// Tries `work` without waiting for a refresh under way, for a read that
    /// finds everything as the index knows it. `None` when it did not — a
    /// file changed elsewhere, moved, or an error to report properly: the
    /// caller goes through [`MarkdownVaultStore::with`], which may write.
    fn peek<T>(
        &self,
        work: impl FnOnce(&Vault<'_>) -> Result<Option<T>, PinkhaError>,
    ) -> Option<T> {
        let index = self.file_reader.as_ref()?;
        let index = index.lock().unwrap_or_else(|e| e.into_inner());
        // One transaction: every query sees the same committed state.
        self.view(&index, |vault| index.attempt(|| work(vault)))
            .ok()
            .flatten()
    }

    fn view<T>(&self, index: &Index, work: impl FnOnce(&Vault<'_>) -> T) -> T {
        let lens = Lens::new(self.fs.as_ref());
        let (cache, passages_dir): (&dyn VaultFileSystem, &str) = match &self.cache {
            Some(cache) => (cache.as_ref(), links::CACHE_PASSAGES_DIR),
            None => (&lens, links::VAULT_PASSAGES_DIR),
        };
        let vault = Vault {
            fs: &lens,
            lens: &lens,
            cache,
            passages_dir,
            zone: self.zone.as_ref(),
            index,
            schemas: Default::default(),
            remembered: Default::default(),
            misses: Default::default(),
            strict: Default::default(),
            escalate: Default::default(),
            guard: Default::default(),
            written: Default::default(),
        };
        work(&vault)
    }

    /// Loads a leaf **for the editor** (PHASE-2-VAULT-APP § 4.3): the text
    /// served is remembered, and every later save of that leaf — by any use
    /// case — refuses with [`PinkhaError::Conflict`] if the file then holds
    /// something else. Loads made by the use cases themselves do not serve:
    /// each of them reads the file fresh and is not the editor's model.
    pub fn load_for_editing(&self, id: Uuid) -> Result<crate::domain::leaf::Leaf, PinkhaError> {
        if let Some((leaf, fingerprint)) = self.peek(|v| v.load_known_leaf(id)) {
            self.serve(id, Some(fingerprint));
            return Ok(leaf);
        }
        let (leaf, fingerprint) = self.with(|v| {
            let leaf = v.load_leaf(id)?;
            Ok((leaf, v.index.leaf(id)?.map(|r| r.fingerprint)))
        })?;
        self.serve(id, fingerprint);
        Ok(leaf)
    }

    /// Refuses an edit of the editor before it starts (PHASE-2-VAULT-APP
    /// § 4.5): [`PinkhaError::Conflict`] when the leaf was served to the
    /// editor and its file holds something else now. A leaf never served
    /// has no editor model to protect, and passes.
    ///
    /// Each edit the app sends (`update_block`, `update_leaf_title`…) loads
    /// the leaf again before changing it; from a text changed elsewhere,
    /// that load deals the ids of the blocks again, and the edit would miss
    /// its block (`NotFound`) before the save's guard could name the
    /// conflict.
    pub fn ensure_unchanged_since_served(&self, id: Uuid) -> Result<(), PinkhaError> {
        let Some(served) = self.served(id) else {
            return Ok(());
        };
        self.with(|vault| vault.ensure_still_served(id, &served))
    }

    /// Remembers the text a load served, for the guard of the next save.
    fn serve(&self, id: Uuid, fingerprint: Option<String>) {
        let mut served = self.served.lock().unwrap_or_else(|e| e.into_inner());
        match fingerprint {
            Some(fingerprint) => served.insert(id, fingerprint),
            None => served.remove(&id),
        };
    }

    fn served(&self, id: Uuid) -> Option<String> {
        self.served
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .cloned()
    }

    /// « Keep both » (PHASE-2-VAULT-APP § 4.4): `leaf` — the version the
    /// editor holds — saved as a **new** leaf beside the original, with a
    /// new id and `suffix` added to its title (« conflict, iPhone »,
    /// written by the app in the user's language). The original file is
    /// not touched. Gives the new leaf's id.
    pub fn keep_both(
        &self,
        leaf: &crate::domain::leaf::Leaf,
        suffix: &str,
    ) -> Result<Uuid, PinkhaError> {
        self.with(|vault| vault.keep_both(leaf, suffix))
    }

    /// « Keep both » for another version of a leaf's file (an iCloud
    /// conflict version, read by the app): `text` written beside the leaf
    /// as a new leaf, its blocks byte for byte, with a new id and `suffix`
    /// added to its title. Gives the new leaf's id.
    pub fn keep_version_copy(
        &self,
        id: Uuid,
        text: &str,
        suffix: &str,
    ) -> Result<Uuid, PinkhaError> {
        self.with(|vault| vault.keep_version_copy(id, text, suffix))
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

/// The tags of a leaf: those of its `tags` property, a list or a text where
/// commas and blanks separate them, then those written in it.
pub(crate) fn all_tags(blocks: &[Block], frontmatter: &yaml_rust2::yaml::Hash) -> Vec<String> {
    let mut found: Vec<String> = ["tags", "tag"]
        .iter()
        .filter_map(|key| frontmatter.get(&Yaml::String((*key).to_string())))
        .flat_map(|value| match value {
            Yaml::Array(items) => items.iter().filter_map(tag_text).collect(),
            other => tag_text(other).into_iter().collect::<Vec<_>>(),
        })
        .flat_map(|text| {
            text.split([',', ' '])
                .map(|name| tag::canonical(name).to_string())
                .collect::<Vec<_>>()
        })
        .filter(|name| !name.is_empty())
        .collect();
    found.extend(tag::tags_of(blocks));
    found
}

fn tag_text(value: &Yaml) -> Option<String> {
    match value {
        Yaml::String(text) | Yaml::Real(text) => Some(text.clone()),
        Yaml::Integer(number) => Some(number.to_string()),
        _ => None,
    }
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
            | BlockContent::Callout { title: runs, .. }
            | BlockContent::Todo { text: runs, .. }
            | BlockContent::Footnote { text: runs, .. }
            | BlockContent::Image { caption: runs, .. } => plain(runs),
            BlockContent::Table(table) => table.plain_text(),
            BlockContent::Code { text, .. }
            | BlockContent::Comment { text }
            | BlockContent::Math { tex: text } => text.clone(),
            BlockContent::Raw { markdown } => markdown.clone(),
            BlockContent::Embed { url } => url.clone(),
            BlockContent::Pdf { file, .. } => pdf::title(file).to_string(),
            BlockContent::Video { file, .. } => video::title(file).to_string(),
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
    use crate::domain::place::linked_leaf;
    let push = |id: Uuid, out: &mut Vec<Uuid>| {
        if !out.contains(&id) {
            out.push(id);
        }
    };
    for block in blocks {
        for run in block.content.rich_texts().into_iter().flatten() {
            for style in &run.styles {
                if let InlineStyle::Link(url) = style
                    && let Some(id) = linked_leaf(url)
                {
                    push(id, out);
                }
            }
        }
        match &block.content {
            BlockContent::Leaf { id } | BlockContent::Book { id } => push(*id, out),
            BlockContent::Embed { url } => {
                if let Some(id) = linked_leaf(url) {
                    push(id, out);
                }
            }
            _ => {}
        }
        link_targets(&block.children, out);
    }
}

#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod placeholder_tests;
#[cfg(test)]
mod refresh_tests;
#[cfg(test)]
mod tests;
