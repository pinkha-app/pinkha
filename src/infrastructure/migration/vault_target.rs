//! The vault a migration writes: a [`MarkdownVaultStore`] over the
//! destination folder, opened only once the folder has been found
//! acceptable, and a second store over the same files — with a fresh index
//! in memory — to read everything back.
//!
//! The destination carries one file of its own, `.pinkha/migration.json`:
//! it says a migration was started here (so a run after a crash continues
//! instead of refusing a non-empty folder) and whether it was verified.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::migration::{
    AssetOutcome, Comparison, DestinationState, ItemKind, ItemPlace, ReadBackLibrary, ReadItem,
    VaultDestination, VaultReadBack,
};
use crate::domain::book::{Book, PropertyValue};
use crate::domain::leaf::Leaf;
use crate::domain::shelf::Shelf;
use crate::infrastructure::vault::dates::same_date;
use crate::infrastructure::vault::leaf_format::is_asset_name;
use crate::infrastructure::vault::store::{
    AssetWrite, EntryKind, MarkdownVaultStore, StoreZone, VaultFileSystem, Whereabouts,
};

use super::compare;

/// Where the migration notes itself in the vault.
pub const MARKER_PATH: &str = ".pinkha/migration.json";
const MARKER_FORMAT: &str = "pinkha-migration";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkerState {
    /// Items are being written, or were when the run stopped.
    Writing,
    /// Written, but the comparison found differences.
    Mismatched,
    /// Written and compared clean.
    Verified,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Marker {
    pub format: String,
    pub version: u32,
    /// The snapshot's file name (not its path): what the vault came from.
    pub snapshot: String,
    pub started_at: String,
    pub state: MarkerState,
}

/// Makes the time zone each store reads and writes dates in.
pub type ZoneFactory = Box<dyn Fn() -> Box<dyn StoreZone> + Send + Sync>;

pub struct VaultTarget {
    fs: Arc<dyn VaultFileSystem>,
    index_path: String,
    cache: Option<Arc<dyn VaultFileSystem>>,
    zone: ZoneFactory,
    store: OnceLock<MarkdownVaultStore>,
}

impl VaultTarget {
    /// A destination over `fs`, its index at `index_path` (outside the
    /// vault), verse passages cached in `cache`. Nothing is read yet.
    pub fn new(
        fs: Arc<dyn VaultFileSystem>,
        index_path: impl Into<String>,
        cache: Option<Arc<dyn VaultFileSystem>>,
        zone: ZoneFactory,
    ) -> Self {
        Self {
            fs,
            index_path: index_path.into(),
            cache,
            zone,
            store: OnceLock::new(),
        }
    }

    fn store(&self) -> Result<&MarkdownVaultStore, PinkhaError> {
        if let Some(store) = self.store.get() {
            return Ok(store);
        }
        let store = MarkdownVaultStore::open_with_cache(
            self.fs.clone(),
            &self.index_path,
            (self.zone)(),
            self.cache.clone(),
        )?;
        Ok(self.store.get_or_init(|| store))
    }

    pub fn marker(&self) -> Result<Option<Marker>, PinkhaError> {
        read_marker(self.fs.as_ref())
    }

    fn write_marker(&self, marker: &Marker) -> Result<(), PinkhaError> {
        let text = serde_json::to_string_pretty(marker)?;
        self.fs.write_atomic(MARKER_PATH, &format!("{text}\n"))?;
        Ok(())
    }
}

fn read_marker(fs: &dyn VaultFileSystem) -> Result<Option<Marker>, PinkhaError> {
    if fs.kind(MARKER_PATH)? != Some(EntryKind::File) {
        return Ok(None);
    }
    let marker: Marker = serde_json::from_str(&fs.read(MARKER_PATH)?)?;
    Ok((marker.format == MARKER_FORMAT).then_some(marker))
}

/// What a destination folder holds, without opening a store on it.
///
/// Accepted as empty: nothing, Finder's `.DS_Store`, and Obsidian's
/// `.obsidian/` (never touched). A migration marker makes the folder ours:
/// interrupted, or migrated once verified.
pub fn destination_state(fs: &dyn VaultFileSystem) -> Result<DestinationState, PinkhaError> {
    if let Some(marker) = read_marker(fs)? {
        return Ok(match marker.state {
            MarkerState::Verified => DestinationState::Migrated,
            MarkerState::Writing | MarkerState::Mismatched => DestinationState::Interrupted,
        });
    }
    let mut obsidian = false;
    for entry in fs.list("")? {
        match (entry.name.as_str(), entry.kind) {
            (".obsidian", EntryKind::Dir) => obsidian = true,
            (".DS_Store", EntryKind::File) => {}
            _ => return Ok(DestinationState::NotEmpty),
        }
    }
    Ok(if obsidian {
        DestinationState::ObsidianOnly
    } else {
        DestinationState::Empty
    })
}

impl From<AssetWrite> for AssetOutcome {
    fn from(write: AssetWrite) -> Self {
        match write {
            AssetWrite::Written => Self::Written,
            AssetWrite::AlreadyThere => Self::AlreadyThere,
            AssetWrite::Different => Self::Different,
        }
    }
}

impl VaultDestination for VaultTarget {
    fn state(&self) -> Result<DestinationState, PinkhaError> {
        destination_state(self.fs.as_ref())
    }

    fn begin(&self, snapshot_path: &str) -> Result<(), PinkhaError> {
        let snapshot = std::path::Path::new(snapshot_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let started_at = self
            .marker()?
            .map(|m| m.started_at)
            .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());
        // The marker first: from here on, the folder is a migration's.
        self.write_marker(&Marker {
            format: MARKER_FORMAT.to_string(),
            version: 1,
            snapshot,
            started_at,
            state: MarkerState::Writing,
        })?;
        self.store().map(|_| ())
    }

    fn finish(&self, clean: bool) -> Result<(), PinkhaError> {
        // What the writes left in the index (a row written into a book in
        // the compost, say) becomes what a fresh read of the files gives.
        self.store()?.rebuild_index()?;
        let Some(mut marker) = self.marker()? else {
            return Err(PinkhaError::InvalidOperation(
                "the migration marker disappeared".to_string(),
            ));
        };
        marker.state = if clean {
            MarkerState::Verified
        } else {
            MarkerState::Mismatched
        };
        self.write_marker(&marker)
    }

    fn is_asset_name(&self, value: &str) -> bool {
        is_asset_name(value)
    }

    fn put_shelf(&self, shelf: &Shelf) -> Result<(), PinkhaError> {
        self.store()?.import_shelf(shelf)
    }

    fn put_book_schema(&self, book: &Book) -> Result<(), PinkhaError> {
        let mut schema = book.clone();
        schema.entries.clear();
        self.store()?.import_book_schema(&schema)
    }

    fn put_book(&self, book: &Book) -> Result<(), PinkhaError> {
        use crate::application::book_repository::BookRepository;
        BookRepository::save(self.store()?, book)
    }

    fn put_leaf(&self, leaf: &Leaf, book: Option<Uuid>) -> Result<(), PinkhaError> {
        self.store()?.import_leaf(leaf, book)
    }

    fn put_composted_leaf(
        &self,
        leaf: &Leaf,
        row: Option<(Uuid, &HashMap<Uuid, PropertyValue>)>,
        deleted_at: Option<&str>,
    ) -> Result<(), PinkhaError> {
        self.store()?.import_composted_leaf(leaf, row, deleted_at)
    }

    fn compost(&self, kind: ItemKind, id: Uuid, deleted_at: &str) -> Result<(), PinkhaError> {
        let store = self.store()?;
        match kind {
            ItemKind::Leaf => store.compost_leaf_at(id, deleted_at),
            ItemKind::Book => store.compost_book_at(id, deleted_at),
            ItemKind::Shelf => store.compost_shelf_at(id, deleted_at),
            ItemKind::Asset => Ok(()),
        }
    }

    fn put_asset(&self, name: &str, bytes: &[u8]) -> Result<AssetOutcome, PinkhaError> {
        Ok(self.store()?.import_asset(name, bytes)?.into())
    }

    fn copy_asset(&self, name: &str, source: &Path) -> Result<AssetOutcome, PinkhaError> {
        Ok(self.store()?.copy_asset(name, source)?.into())
    }

    fn read_back(&self) -> Result<Box<dyn VaultReadBack + '_>, PinkhaError> {
        let store = MarkdownVaultStore::open_with_cache(
            self.fs.clone(),
            ":memory:",
            (self.zone)(),
            self.cache.clone(),
        )?;
        Ok(Box::new(ReadBack { store }))
    }
}

/// The vault as a fresh store reads it: what the app would see after
/// switching.
pub struct ReadBack {
    store: MarkdownVaultStore,
}

fn place(whereabouts: Whereabouts) -> ItemPlace {
    match whereabouts {
        Whereabouts::Live => ItemPlace::Live,
        Whereabouts::Compost => ItemPlace::Compost,
    }
}

impl VaultReadBack for ReadBack {
    fn library(&self) -> Result<ReadBackLibrary, PinkhaError> {
        let inventory = self.store.inventory()?;
        let mut out = ReadBackLibrary::default();
        for (id, whereabouts) in inventory.leaves {
            let (leaf, _) = self.store.load_any_leaf(id)?;
            out.leaves.push(ReadItem {
                item: leaf,
                place: place(whereabouts),
                deleted_at: self.store.leaf_deleted_at(id)?,
            });
        }
        for leaf in inventory.rows_in_compost {
            out.leaves.push(ReadItem {
                item: leaf,
                place: ItemPlace::InsideComposted,
                deleted_at: None,
            });
        }
        for (id, whereabouts) in inventory.books {
            let (book, _) = self.store.load_any_book(id)?;
            out.books.push(ReadItem {
                item: book,
                place: place(whereabouts),
                deleted_at: self.store.book_deleted_at(id)?,
            });
        }
        for (shelf, whereabouts, deleted_at) in inventory.shelves {
            out.shelves.push(ReadItem {
                item: shelf,
                place: place(whereabouts),
                deleted_at,
            });
        }
        Ok(out)
    }

    fn has_asset(&self, name: &str) -> Result<bool, PinkhaError> {
        self.store.has_asset(name)
    }

    fn compare_leaf(&self, expected: &Leaf, actual: &Leaf) -> Comparison {
        compare::compare_leaf(expected, actual)
    }

    fn compare_book(&self, expected: &Book, actual: &Book) -> Comparison {
        compare::compare_book(expected, actual)
    }

    fn compare_shelf(&self, expected: &Shelf, actual: &Shelf) -> Comparison {
        compare::compare_shelf(expected, actual)
    }

    fn same_instant(&self, a: &str, b: &str) -> bool {
        same_date(a, b)
    }
}
