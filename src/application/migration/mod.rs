//! Phase 3 of `PINKHA-CLOUD.md` (§ 4): the classic library moves into a
//! vault of Markdown files, and nothing is trusted before it is proved.
//!
//! ```text
//!  classic library ──snapshot──► snapshot file (read-only from here on)
//!                                   │ read
//!                                   ▼
//!                           plan: normalisations (VAULT-FORMAT § 12, § 21)
//!                                   │ write: shelves, books, leaves (twice:
//!                                   │ names first, so links resolve), rows,
//!                                   │ compost, assets
//!                                   ▼
//!                             vault folder ──re-read: fresh store, fresh index
//!                                   │
//!                                   ▼
//!                  compare item by item with ≅ (§ 1.1) ──► MigrationReport
//! ```
//!
//! - **The snapshot comes first**, and the source is the snapshot: the live
//!   database is read once, by `VACUUM INTO`, and never written.
//! - The destination must be empty — or hold only an Obsidian `.obsidian/`,
//!   left alone — or hold a migration a crash interrupted: every write is
//!   by id, so running again converges on the same vault.
//! - The report names items by id, kind and field. Never by content.
//!
//! The use case knows only ports: [`ClassicLibrary`] (the snapshot and its
//! reading), [`AssetSource`] (covers and images), [`VaultDestination`] and
//! the [`VaultReadBack`] it opens — whose comparison is the vault's own
//! definition of `≅`.

mod plan;
mod report;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::domain::book::Book;
use crate::domain::leaf::Leaf;
use crate::domain::shelf::Shelf;
use crate::domain::video;

pub use plan::{Plan, PlannedBook, PlannedLeaf, PlannedShelf, plan};
pub use report::{
    AssetCounts, ItemKind, LibraryCounts, MigrationReport, Mismatch, Normalisation,
    NormalisationTally, Skipped,
};

// ---------------------------------------------------------------------------
// What the classic library gives
// ---------------------------------------------------------------------------

/// A leaf of the classic library, live or in the compost.
#[derive(Debug, Clone)]
pub struct SourceLeaf {
    pub leaf: Leaf,
    pub deleted_at: Option<String>,
    /// The creation date of the indexed column — what the Library lists —
    /// for a leaf whose stored data lacks one.
    pub listed_created_at: String,
}

#[derive(Debug, Clone)]
pub struct SourceBook {
    pub book: Book,
    pub deleted_at: Option<String>,
    pub listed_created_at: String,
}

#[derive(Debug, Clone)]
pub struct SourceShelf {
    pub shelf: Shelf,
    pub deleted_at: Option<String>,
}

/// Everything a classic library holds, the compost included.
#[derive(Debug, Clone, Default)]
pub struct SourceLibrary {
    pub leaves: Vec<SourceLeaf>,
    pub books: Vec<SourceBook>,
    pub shelves: Vec<SourceShelf>,
}

impl SourceLibrary {
    pub fn counts(&self) -> LibraryCounts {
        let mut counts = LibraryCounts::default();
        for leaf in &self.leaves {
            match leaf.deleted_at {
                None => counts.live_leaves += 1,
                Some(_) => counts.composted_leaves += 1,
            }
        }
        for book in &self.books {
            match book.deleted_at {
                None => counts.live_books += 1,
                Some(_) => counts.composted_books += 1,
            }
            counts.rows += u32::try_from(book.book.entries.len()).unwrap_or(u32::MAX);
        }
        for shelf in &self.shelves {
            match shelf.deleted_at {
                None => counts.live_shelves += 1,
                Some(_) => counts.composted_shelves += 1,
            }
        }
        counts
    }
}

/// The classic library, seen by the migration: it is snapshotted, then only
/// the snapshot is read.
pub trait ClassicLibrary {
    /// Writes a snapshot of the whole library outside the vault; gives its
    /// path. Nothing else happens before it succeeds.
    fn take_snapshot(&self) -> Result<String, PinkhaError>;
    /// Everything the snapshot at `path` holds, read without writing to it.
    fn read_snapshot(&self, path: &str) -> Result<SourceLibrary, PinkhaError>;
}

/// The two folders of pictures the app keeps beside its database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AssetKind {
    Cover,
    Image,
}

/// Where covers and images are read from.
pub trait AssetSource {
    /// The bytes of a picture, `None` when the app's folder lacks it.
    fn read_asset(&self, kind: AssetKind, name: &str) -> Result<Option<Vec<u8>>, PinkhaError>;
    /// Where the file is, `None` when the app's folder lacks it.
    fn asset_file(&self, kind: AssetKind, name: &str) -> Option<PathBuf>;
}

// ---------------------------------------------------------------------------
// What the vault offers
// ---------------------------------------------------------------------------

/// What a destination folder holds before a migration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestinationState {
    /// Nothing at all.
    Empty,
    /// Only an Obsidian `.obsidian/` folder, which the migration never touches.
    ObsidianOnly,
    /// A migration started here and did not finish (a crash, or a
    /// comparison that failed): running again continues it.
    Interrupted,
    /// A migration finished and was verified here: nothing to do.
    Migrated,
    /// Anything else: refused, never written into.
    NotEmpty,
}

impl DestinationState {
    pub fn accepts_migration(self) -> bool {
        matches!(self, Self::Empty | Self::ObsidianOnly | Self::Interrupted)
    }
}

/// What writing one asset did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetOutcome {
    Written,
    AlreadyThere,
    Different,
}

/// The vault being written.
pub trait VaultDestination {
    fn state(&self) -> Result<DestinationState, PinkhaError>;
    /// Marks the destination as holding a migration in progress, from the
    /// snapshot at `snapshot_path`. Written before any item.
    fn begin(&self, snapshot_path: &str) -> Result<(), PinkhaError>;
    /// Marks the migration finished: verified when `clean`, else still
    /// open to a run again. The index the app will open the vault with is
    /// rebuilt first, as a fresh read would make it.
    fn finish(&self, clean: bool) -> Result<(), PinkhaError>;
    /// True when an icon or a cover names a picture file to copy.
    fn is_asset_name(&self, value: &str) -> bool;
    fn put_shelf(&self, shelf: &Shelf) -> Result<(), PinkhaError>;
    /// The book's folder and `.base`, without touching its rows.
    fn put_book_schema(&self, book: &Book) -> Result<(), PinkhaError>;
    /// The book and its rows' values.
    fn put_book(&self, book: &Book) -> Result<(), PinkhaError>;
    /// A leaf, in `book`'s folder for a row.
    fn put_leaf(&self, leaf: &Leaf, book: Option<Uuid>) -> Result<(), PinkhaError>;
    /// A leaf written straight into the compost, never live on the way:
    /// where its live place is mirrored, or in its book's folder for a row
    /// (`row`: the book and the row's values). `deleted_at`: none for a row
    /// of a book in the compost, which comes back with it.
    fn put_composted_leaf(
        &self,
        leaf: &Leaf,
        row: Option<(Uuid, &HashMap<Uuid, crate::domain::book::PropertyValue>)>,
        deleted_at: Option<&str>,
    ) -> Result<(), PinkhaError>;
    fn compost(&self, kind: ItemKind, id: Uuid, deleted_at: &str) -> Result<(), PinkhaError>;
    fn put_asset(&self, name: &str, bytes: &[u8]) -> Result<AssetOutcome, PinkhaError>;
    /// [`Self::put_asset`] from file to file.
    fn copy_asset(&self, name: &str, source: &Path) -> Result<AssetOutcome, PinkhaError>;
    /// The vault opened afresh — a new store, a new index — as the app
    /// would open it after switching.
    fn read_back(&self) -> Result<Box<dyn VaultReadBack + '_>, PinkhaError>;
}

/// Where an item read back lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemPlace {
    Live,
    Compost,
    /// Inside a book in the compost (its rows): it comes back with it.
    InsideComposted,
}

#[derive(Debug, Clone)]
pub struct ReadItem<T> {
    pub item: T,
    pub place: ItemPlace,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ReadBackLibrary {
    pub leaves: Vec<ReadItem<Leaf>>,
    pub books: Vec<ReadItem<Book>>,
    pub shelves: Vec<ReadItem<Shelf>>,
}

impl ReadBackLibrary {
    pub fn counts(&self) -> LibraryCounts {
        let mut counts = LibraryCounts::default();
        for leaf in &self.leaves {
            match leaf.place {
                ItemPlace::Live => counts.live_leaves += 1,
                _ => counts.composted_leaves += 1,
            }
        }
        for book in &self.books {
            match book.place {
                ItemPlace::Live => counts.live_books += 1,
                _ => counts.composted_books += 1,
            }
            counts.rows += u32::try_from(book.item.entries.len()).unwrap_or(u32::MAX);
        }
        for shelf in &self.shelves {
            match shelf.place {
                ItemPlace::Live => counts.live_shelves += 1,
                _ => counts.composted_shelves += 1,
            }
        }
        counts
    }
}

/// The result of comparing one item: the first field that differs, and the
/// classes of equivalence (N1–N11) the comparison relied on.
#[derive(Debug, Clone, Default)]
pub struct Comparison {
    pub difference: Option<String>,
    pub used: Vec<Normalisation>,
}

/// The vault, re-read.
pub trait VaultReadBack {
    fn library(&self) -> Result<ReadBackLibrary, PinkhaError>;
    fn has_asset(&self, name: &str) -> Result<bool, PinkhaError>;
    fn compare_leaf(&self, expected: &Leaf, actual: &Leaf) -> Comparison;
    fn compare_book(&self, expected: &Book, actual: &Book) -> Comparison;
    fn compare_shelf(&self, expected: &Shelf, actual: &Shelf) -> Comparison;
    fn same_instant(&self, a: &str, b: &str) -> bool;
}

// ---------------------------------------------------------------------------
// Progress
// ---------------------------------------------------------------------------

/// The steps of a migration, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationStep {
    Snapshot,
    Shelves,
    Books,
    Leaves,
    Bodies,
    Rows,
    Compost,
    Assets,
    Verify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MigrationProgress {
    pub step: MigrationStep,
    pub done: u32,
    pub total: u32,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The name of an error's kind: what a report may say of a failure. Its
/// text can hold a path, and a path holds a title.
pub fn error_kind(error: &PinkhaError) -> String {
    match error {
        PinkhaError::NotFound(_) => "NotFound",
        PinkhaError::InvalidOperation(_) => "InvalidOperation",
        PinkhaError::Io(_) => "Io",
        PinkhaError::Json(_) => "Json",
        PinkhaError::Db(_) => "Db",
        PinkhaError::TrashUnavailable { .. } => "TrashUnavailable",
        PinkhaError::NotDownloaded { .. } => "NotDownloaded",
        PinkhaError::Conflict { .. } => "Conflict",
    }
    .to_string()
}

// ---------------------------------------------------------------------------
// The use case
// ---------------------------------------------------------------------------

/// Migrates the classic library into the vault, then proves it.
///
/// Refuses a destination that is not empty (`.obsidian/` aside) unless it
/// holds an interrupted migration. Takes the snapshot before anything,
/// reads only the snapshot, writes, re-reads through a fresh index and
/// compares every item. The report says whether switching is safe
/// ([`MigrationReport::is_clean`]); the classic library is untouched
/// either way.
pub fn migrate_library_to_vault(
    library: &dyn ClassicLibrary,
    assets: &dyn AssetSource,
    destination: &dyn VaultDestination,
    progress: &dyn Fn(MigrationProgress),
) -> Result<MigrationReport, PinkhaError> {
    let state = destination.state()?;
    if !state.accepts_migration() {
        return Err(PinkhaError::InvalidOperation(match state {
            DestinationState::Migrated => {
                "this folder already holds a verified migration".to_string()
            }
            _ => "the destination folder is not empty".to_string(),
        }));
    }
    let step = |step, done, total| progress(MigrationProgress { step, done, total });

    step(MigrationStep::Snapshot, 0, 1);
    let snapshot_path = library.take_snapshot()?;
    let source = library.read_snapshot(&snapshot_path)?;
    step(MigrationStep::Snapshot, 1, 1);

    let mut report = MigrationReport {
        snapshot_path: snapshot_path.clone(),
        source: source.counts(),
        resumed: state == DestinationState::Interrupted,
        ..MigrationReport::default()
    };
    let plan = plan(&source, &|value| destination.is_asset_name(value));
    for (normalisation, n) in &plan.tally {
        *report.normalisations.entry(*normalisation).or_insert(0) += n;
    }

    destination.begin(&snapshot_path)?;
    let mut failed: BTreeSet<(ItemKind, Uuid)> = BTreeSet::new();

    // Shelves, parents first.
    let total = count(plan.shelves.len());
    for (i, planned) in plan.shelves.iter().enumerate() {
        if let Err(e) = destination.put_shelf(&planned.shelf) {
            skip(
                &mut report,
                &mut failed,
                ItemKind::Shelf,
                planned.shelf.id,
                &e,
            );
        }
        step(MigrationStep::Shelves, count(i + 1), total);
    }

    // Book folders and schemas, twice: a rollup names columns of another
    // book, which must exist for its `.base` to say so.
    let total = count(plan.books.len() * 2);
    for round in 0..2 {
        for (i, planned) in plan.books.iter().enumerate() {
            if let Err(e) = destination.put_book_schema(&planned.book) {
                skip(
                    &mut report,
                    &mut failed,
                    ItemKind::Book,
                    planned.book.id,
                    &e,
                );
            }
            step(
                MigrationStep::Books,
                count(round * plan.books.len() + i + 1),
                total,
            );
        }
    }

    // Live leaves, parents first: names and places only, so that every
    // link of the bodies written next resolves to a file (`[[Name]]`, not
    // an id). Nothing of the compost is live meanwhile: a link to a
    // discarded leaf is written by its id, and still reads once it is.
    let live: Vec<&PlannedLeaf> = plan
        .leaves
        .iter()
        .filter(|l| l.place == ItemPlace::Live)
        .collect();
    let total = count(live.len());
    for (i, planned) in live.iter().enumerate() {
        let mut skeleton = planned.leaf.clone();
        skeleton.blocks.clear();
        if let Err(e) = destination.put_leaf(&skeleton, planned.book) {
            skip(
                &mut report,
                &mut failed,
                ItemKind::Leaf,
                planned.leaf.id,
                &e,
            );
        }
        step(MigrationStep::Leaves, count(i + 1), total);
    }
    for (i, planned) in live.iter().enumerate() {
        if failed.contains(&(ItemKind::Leaf, planned.leaf.id)) {
            continue;
        }
        if let Err(e) = destination.put_leaf(&planned.leaf, planned.book) {
            skip(
                &mut report,
                &mut failed,
                ItemKind::Leaf,
                planned.leaf.id,
                &e,
            );
        }
        step(MigrationStep::Bodies, count(i + 1), total);
    }

    // The values of each row, for a row written straight into the compost.
    let row_values: HashMap<Uuid, (Uuid, &HashMap<Uuid, crate::domain::book::PropertyValue>)> =
        plan.books
            .iter()
            .flat_map(|b| {
                b.book
                    .entries
                    .iter()
                    .map(move |e| (e.id, (b.book.id, &e.values)))
            })
            .collect();
    let put_composted = |report: &mut MigrationReport,
                         failed: &mut BTreeSet<(ItemKind, Uuid)>,
                         planned: &PlannedLeaf| {
        let row = planned
            .book
            .and_then(|_| row_values.get(&planned.leaf.id).copied());
        if let Err(e) =
            destination.put_composted_leaf(&planned.leaf, row, planned.deleted_at.as_deref())
        {
            skip(report, failed, ItemKind::Leaf, planned.leaf.id, &e);
        }
    };

    // The compost, in an order that keeps it readable. In `.trash/`, a
    // `X.md` beside a folder `X/` reads as X and its sub-pages, hiding what
    // the folder holds; every writer takes a free name, so what comes first
    // keeps its name: the discarded rows of live books (their folder must be
    // the book's, and the book's rows must find them there), then books and
    // shelves, then the other leaves, deepest folders first.
    let composted_books: Vec<&PlannedBook> = plan
        .books
        .iter()
        .filter(|b| b.deleted_at.is_some())
        .collect();
    let composted_shelves: Vec<&PlannedShelf> = plan
        .shelves
        .iter()
        .rev()
        .filter(|s| s.deleted_at.is_some())
        .collect();
    let (composted_rows, mut composted): (Vec<&PlannedLeaf>, Vec<&PlannedLeaf>) = plan
        .leaves
        .iter()
        .filter(|l| l.place == ItemPlace::Compost)
        .partition(|l| l.book.is_some());
    let depths = folder_depths(&plan);
    composted.sort_by_key(|l| std::cmp::Reverse(depths.get(&l.leaf.id).copied().unwrap_or(0)));
    let inside: Vec<&PlannedLeaf> = plan
        .leaves
        .iter()
        .filter(|l| l.place == ItemPlace::InsideComposted)
        .collect();
    let total = count(
        composted_rows.len()
            + composted.len()
            + inside.len()
            + composted_books.len()
            + composted_shelves.len(),
    );
    let mut done = 0;
    for planned in &composted_rows {
        put_composted(&mut report, &mut failed, planned);
        done += 1;
        step(MigrationStep::Compost, done, total);
    }

    // Rows of the live books: values, titles, dates.
    let live_books: Vec<&PlannedBook> = plan
        .books
        .iter()
        .filter(|b| b.deleted_at.is_none())
        .collect();
    let rows_total = count(live_books.len());
    for (i, planned) in live_books.iter().enumerate() {
        if !failed.contains(&(ItemKind::Book, planned.book.id))
            && let Err(e) = destination.put_book(&planned.book)
        {
            skip(
                &mut report,
                &mut failed,
                ItemKind::Book,
                planned.book.id,
                &e,
            );
        }
        step(MigrationStep::Rows, count(i + 1), rows_total);
    }

    // A discarded book goes to the compost as a folder, and its rows are
    // written into it there.
    for planned in &composted_books {
        if let Some(at) = &planned.deleted_at
            && !failed.contains(&(ItemKind::Book, planned.book.id))
        {
            if let Err(e) = destination.compost(ItemKind::Book, planned.book.id, at) {
                skip(
                    &mut report,
                    &mut failed,
                    ItemKind::Book,
                    planned.book.id,
                    &e,
                );
            } else {
                for row in inside.iter().filter(|l| l.book == Some(planned.book.id)) {
                    put_composted(&mut report, &mut failed, row);
                    done += 1;
                    step(MigrationStep::Compost, done, total);
                }
            }
        }
        done += 1;
        step(MigrationStep::Compost, done, total);
    }
    for planned in &composted_shelves {
        if let Some(at) = &planned.deleted_at
            && !failed.contains(&(ItemKind::Shelf, planned.shelf.id))
            && let Err(e) = destination.compost(ItemKind::Shelf, planned.shelf.id, at)
        {
            skip(
                &mut report,
                &mut failed,
                ItemKind::Shelf,
                planned.shelf.id,
                &e,
            );
        }
        done += 1;
        step(MigrationStep::Compost, done, total);
    }
    for planned in &composted {
        put_composted(&mut report, &mut failed, planned);
        done += 1;
        step(MigrationStep::Compost, done, total);
    }

    // Covers and images, copied — never moved: the classic library keeps
    // its own.
    let total = count(plan.assets.len());
    let mut copied: Vec<String> = Vec::new();
    for (i, (kind, name)) in plan.assets.iter().enumerate() {
        match transfer(assets, destination, *kind, name) {
            Ok(Some(AssetOutcome::Written)) => {
                report.assets.copied += 1;
                copied.push(name.clone());
            }
            Ok(Some(AssetOutcome::AlreadyThere)) => {
                report.assets.already_there += 1;
                copied.push(name.clone());
            }
            Ok(Some(AssetOutcome::Different)) => report.assets.different += 1,
            Ok(None) => report.assets.missing += 1,
            Err(e) => skip(
                &mut report,
                &mut failed,
                ItemKind::Asset,
                asset_id(name),
                &e,
            ),
        }
        step(MigrationStep::Assets, count(i + 1), total);
    }
    // Copied, but Obsidian will not display them: said, never silent.
    let heic: BTreeSet<&str> = copied
        .iter()
        .filter(|name| report::is_heic(name))
        .map(|name| report::bare_name(name))
        .collect();
    report.assets.heic = count(heic.len());
    report.assets.heic_files = heic.into_iter().map(str::to_string).collect();

    // Re-read through a fresh index, and compare.
    step(MigrationStep::Verify, 0, 1);
    let read_back = destination.read_back()?;
    let vault = read_back.library()?;
    report.vault = vault.counts();
    compare(&plan, &vault, read_back.as_ref(), &failed, &mut report);
    for name in &copied {
        if !read_back.has_asset(name)? {
            report.mismatches.push(Mismatch {
                kind: ItemKind::Asset,
                id: asset_id(name),
                field: "missing".to_string(),
            });
        }
    }
    step(MigrationStep::Verify, 1, 1);

    destination.finish(report.is_clean())?;
    Ok(report)
}

/// How deep the folder each leaf is written in lies: 0 for the root, one
/// more per shelf, book or parent's sub-page folder.
fn folder_depths(plan: &Plan) -> HashMap<Uuid, usize> {
    let shelf_parent: HashMap<Uuid, Option<Uuid>> = plan
        .shelves
        .iter()
        .map(|s| (s.shelf.id, s.shelf.parent_id))
        .collect();
    let shelf_depth = |mut id: Option<Uuid>| {
        let mut depth = 0;
        while let Some(shelf) = id {
            depth += 1;
            if depth > shelf_parent.len() {
                break;
            }
            id = shelf_parent.get(&shelf).copied().flatten();
        }
        depth
    };
    let leaves: HashMap<Uuid, &PlannedLeaf> = plan.leaves.iter().map(|l| (l.leaf.id, l)).collect();
    let mut out = HashMap::new();
    for leaf in &plan.leaves {
        let mut depth = 0;
        let mut current = Some(leaf);
        let mut hops = 0;
        while let Some(l) = current {
            hops += 1;
            if hops > leaves.len() {
                break;
            }
            if l.book.is_some() {
                depth += 1;
                break;
            }
            match l.leaf.parent_leaf_id.and_then(|p| leaves.get(&p)) {
                Some(parent) => {
                    depth += 1;
                    current = Some(*parent);
                }
                None => {
                    depth += shelf_depth(l.leaf.shelf_id);
                    break;
                }
            }
        }
        out.insert(leaf.leaf.id, depth);
    }
    out
}

/// Records an item that could not be written, once.
fn skip(
    report: &mut MigrationReport,
    failed: &mut BTreeSet<(ItemKind, Uuid)>,
    kind: ItemKind,
    id: Uuid,
    error: &PinkhaError,
) {
    if failed.insert((kind, id)) {
        report.skipped.push(Skipped {
            kind,
            id,
            reason: error_kind(error),
        });
    }
}

/// Copies one file; `None` when the app's folder lacks it. A video never
/// passes through memory.
fn transfer(
    assets: &dyn AssetSource,
    destination: &dyn VaultDestination,
    kind: AssetKind,
    name: &str,
) -> Result<Option<AssetOutcome>, PinkhaError> {
    if video::is_video(name) {
        return assets
            .asset_file(kind, name)
            .map(|source| destination.copy_asset(name, &source))
            .transpose();
    }
    assets
        .read_asset(kind, name)?
        .map(|bytes| destination.put_asset(name, &bytes))
        .transpose()
}

/// An asset's id for the report: its name is `<uuid>.<ext>`; any other name
/// is reported under the nil id rather than by its text.
fn asset_id(name: &str) -> Uuid {
    name.split('.')
        .next()
        .and_then(|stem| Uuid::parse_str(stem).ok())
        .unwrap_or_else(Uuid::nil)
}

/// The item-by-item comparison: every planned item must read back, in the
/// same place, `≅` to what was planned; nothing else may appear.
fn compare(
    plan: &Plan,
    vault: &ReadBackLibrary,
    read_back: &dyn VaultReadBack,
    failed: &BTreeSet<(ItemKind, Uuid)>,
    report: &mut MigrationReport,
) {
    let mismatch = |report: &mut MigrationReport, kind, id, field: String| {
        report.mismatches.push(Mismatch { kind, id, field });
    };
    let note_used = |report: &mut MigrationReport, used: &[Normalisation]| {
        for n in used {
            report.note(*n);
        }
    };

    let leaves: HashMap<Uuid, &ReadItem<Leaf>> =
        vault.leaves.iter().map(|l| (l.item.id, l)).collect();
    for planned in &plan.leaves {
        let id = planned.leaf.id;
        if failed.contains(&(ItemKind::Leaf, id)) {
            continue;
        }
        let Some(actual) = leaves.get(&id) else {
            mismatch(report, ItemKind::Leaf, id, "missing".to_string());
            continue;
        };
        if actual.place != planned.place {
            mismatch(report, ItemKind::Leaf, id, "place".to_string());
            continue;
        }
        let comparison = read_back.compare_leaf(&planned.leaf, &actual.item);
        note_used(report, &comparison.used);
        if let Some(field) = comparison.difference {
            mismatch(report, ItemKind::Leaf, id, field);
            continue;
        }
        if planned.place == ItemPlace::Compost
            && let (Some(a), Some(b)) = (&planned.deleted_at, &actual.deleted_at)
            && !read_back.same_instant(a, b)
        {
            mismatch(report, ItemKind::Leaf, id, "deleted_at".to_string());
        }
    }
    let planned_leaves: BTreeSet<Uuid> = plan.leaves.iter().map(|l| l.leaf.id).collect();
    for actual in &vault.leaves {
        if !planned_leaves.contains(&actual.item.id) {
            mismatch(report, ItemKind::Leaf, actual.item.id, "unexpected".into());
        }
    }

    let books: HashMap<Uuid, &ReadItem<Book>> =
        vault.books.iter().map(|b| (b.item.id, b)).collect();
    for planned in &plan.books {
        let id = planned.book.id;
        if failed.contains(&(ItemKind::Book, id)) {
            continue;
        }
        let Some(actual) = books.get(&id) else {
            mismatch(report, ItemKind::Book, id, "missing".to_string());
            continue;
        };
        let expected_place = if planned.deleted_at.is_some() {
            ItemPlace::Compost
        } else {
            ItemPlace::Live
        };
        if actual.place != expected_place {
            mismatch(report, ItemKind::Book, id, "place".to_string());
            continue;
        }
        let comparison = read_back.compare_book(&planned.book, &actual.item);
        note_used(report, &comparison.used);
        if let Some(field) = comparison.difference {
            mismatch(report, ItemKind::Book, id, field);
        }
    }
    let planned_books: BTreeSet<Uuid> = plan.books.iter().map(|b| b.book.id).collect();
    for actual in &vault.books {
        if !planned_books.contains(&actual.item.id) {
            mismatch(report, ItemKind::Book, actual.item.id, "unexpected".into());
        }
    }

    let shelves: HashMap<Uuid, &ReadItem<Shelf>> =
        vault.shelves.iter().map(|s| (s.item.id, s)).collect();
    for planned in &plan.shelves {
        let id = planned.shelf.id;
        if failed.contains(&(ItemKind::Shelf, id)) {
            continue;
        }
        let Some(actual) = shelves.get(&id) else {
            mismatch(report, ItemKind::Shelf, id, "missing".to_string());
            continue;
        };
        let expected_place = if planned.deleted_at.is_some() {
            ItemPlace::Compost
        } else {
            ItemPlace::Live
        };
        if actual.place != expected_place {
            mismatch(report, ItemKind::Shelf, id, "place".to_string());
            continue;
        }
        let comparison = read_back.compare_shelf(&planned.shelf, &actual.item);
        note_used(report, &comparison.used);
        if let Some(field) = comparison.difference {
            mismatch(report, ItemKind::Shelf, id, field);
        }
    }
    let planned_shelves: BTreeSet<Uuid> = plan.shelves.iter().map(|s| s.shelf.id).collect();
    for actual in &vault.shelves {
        if !planned_shelves.contains(&actual.item.id) {
            mismatch(report, ItemKind::Shelf, actual.item.id, "unexpected".into());
        }
    }
    // N9: never compared, for every item.
    let items = plan.leaves.len() + plan.books.len() + plan.shelves.len();
    if items > 0 {
        *report
            .normalisations
            .entry(Normalisation::UpdatedAt)
            .or_insert(0) += count(items);
    }
}

#[cfg(test)]
mod tests;
