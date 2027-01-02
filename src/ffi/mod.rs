//! UniFFI facade: the [`PinkhaApi`] object plus the FFI-facing error and
//! dictionary types. Composition root of the application — the only layer
//! allowed to know concrete store implementations.
//!
//! Method implementations are grouped by domain:
//! - [`leaves`] — leaves, blocks, search, leaf trash
//! - [`books`] — books, entries, properties, views, queries
//! - [`book_chain`] — a book's next and previous book, and crossing to them
//! - [`books_order`] — the Books tab's sort and manual order
//! - [`leaf_properties`] — what a leaf shows of its row under its title
//! - [`leaf_binding`] — which book holds a leaf, moving it to another
//! - [`recents`] — the Recents tab: open leaves as cards, in groups
//! - [`shelves`] — shelves and leaf placement
//! - [`library`] — cross-domain operations (super search, empty trash)
//! - [`extractors`] — Notion / Bear / Craft import endpoints
//! - [`vault`], [`vault_files`] — the vault of Markdown files (phase 2,
//!   opt-in): the host's files behind a foreign trait
//! - [`publish`] — publishing a leaf to the web (App Attest and the
//!   Keychain behind foreign traits)
//! - [`vault_backup`] — a vault's snapshots, restore and launch census

mod assets;
mod block_selection;
mod book_chain;
mod books;
mod books_order;
mod demo;
mod error;
mod extractors;
mod leaf_binding;
mod leaf_properties;
mod leaves;
mod library;
mod migration;
mod mirror;
mod places;
mod publish;
mod recents;
mod share;
mod shelves;
mod tables;
mod types;
mod validation;
mod vault;
mod vault_backup;
pub mod vault_files;
mod verses;

pub use assets::{
    AssetArrivalsFfi, AssetCatchUpFfi, AssetFetchFfi, AssetShareFfi, asset_device_name,
};
pub use block_selection::{
    BlockKindFfi, BlockSelectionActionFfi, BlockSelectionOutcomeFfi, CopiedBlocksFfi,
};
pub use book_chain::{BookLinkEffectFfi, BookNeighboursFfi, LinkedBooksFfi};
pub use books_order::{BookSortKeyFfi, LibraryOrderItemFfi};
pub use error::PinkhaError;
pub use leaf_binding::{LeafBindingPreviewFfi, LeftBehindCellFfi};
pub use leaf_properties::{LeafPropertiesFfi, LeafPropertyFfi, LeafRowFfi, ShownInLeafFfi};
pub use library::tags_in_text;
pub use migration::{
    MigrationAssetsFfi, MigrationCategoryFfi, MigrationCountsFfi, MigrationDestinationFfi,
    MigrationMismatchFfi, MigrationNormalisationFfi, MigrationProgressListener, MigrationReportFfi,
    MigrationSkippedFfi, MigrationSourcesFfi, MigrationStepFfi,
};
pub use mirror::MirrorFfi;
pub use places::{
    fresh_pdf_name, fresh_video_name, leaf_link, link_to_heading, pdf_title, video_title,
};
pub use publish::{
    AppAttestProvider, AttestError, CleanImage, DiagramDrawer, DiagramPictureFfi, ImageCleanError,
    KeychainError, PagePreviewFfi, PreviewAssetFfi, PublicationFfi, PublishError, PublishErrorCode,
    PublishImageCleaner, PublishKeychain, PublishOutcomeFfi, Publisher, RepublishReportFfi,
    StoredPublication,
};
pub use recents::{
    BlockPlaceFfi, ReadingPlaceFfi, RecentCardFfi, RecentChangeFfi, RecentGroupFfi, RecentOrderFfi,
    RecentPageFfi, RecentReadingFfi, RecentsExpiryFfi, RecentsFfi, RecentsRemovalFfi,
    ResolvedPlaceFfi,
};
pub use tables::{
    ColumnAlignmentFfi, TableEditFfi, callout_shown_as, content_markdown, edit_table,
    formula_from_typed, formula_is_readable, spoken_formula, table_from_header,
};
pub use types::{
    BlockSearchHitFfi, BookCrossingFfi, BookCrossingsFfi, BookMetaFfi, BulkOutcomeFfi,
    ColumnSummaryFfi, DemoLibraryFfi, DuplicateGroupFfi, DuplicateMemberFfi, DuplicateReportFfi,
    ImportResultFfi, LeafBookContextFfi, LeafLinkFfi, LeafMetaFfi, LeafPageStopFfi,
    LibraryCensusFfi, LibrarySnapshotFfi, NotionColorsFfi, NotionDatabaseSummaryFfi,
    NotionPageSummaryFfi, OptionCountFfi, RestoreOutcomeFfi, ShelfMetaFfi, SuperSearchResultsFfi,
    TagFfi, TagRangeFfi,
};
pub use vault_backup::{
    VaultLaunchAssessmentFfi, VaultLaunchRecordFfi, VaultLaunchVerdictFfi, VaultRestoreOutcomeFfi,
    VaultSnapshotCensusFfi, evaluate_vault_launch,
};
pub use vault_files::{
    ForeignFileSystem, LocalVaultFiles, VaultDownload, VaultEntryKind, VaultFiles, VaultIoError,
    VaultRead, VaultStat, VaultWalkEntry,
};
pub use verses::ont_app_url;

use std::sync::{Arc, Mutex};

use uuid::Uuid;

use crate::application::error::PinkhaError as CoreError;
use crate::infrastructure::no_op_unit_of_work::NoOpUnitOfWork;
use crate::infrastructure::sqlite_book_store::SqliteBookStore;
use crate::infrastructure::sqlite_leaf_store::SqliteLeafStore;
use crate::infrastructure::sqlite_recents_store::SqliteRecentsStore;
use crate::infrastructure::sqlite_shelf_store::SqliteShelfStore;
use crate::infrastructure::vault::store::{MarkdownVaultStore, StdFileSystem};

/// Top-level API exposed to Swift via UniFFI.
///
/// Opens the leaf, book and shelf stores and exposes all CRUD operations
/// on them. Blocks and full books cross the boundary as JSON strings (Swift
/// decodes them with `Codable`) to avoid expressing recursive types in the
/// UDL.
///
/// Two backends behind the same API (PHASE-2-VAULT-APP § 6.2): the classic
/// SQLite library — the default, unchanged — and, opt-in, a vault of
/// Markdown files. The use cases run unchanged on either, through
/// [`PinkhaApi::uow`].
pub struct PinkhaApi {
    backend: Backend,
    /// The Recents tab, kept in a file of its own whatever the backend.
    /// `None` until `open_recents`.
    recents: Mutex<Option<SqliteRecentsStore>>,
    recents_removal: Mutex<Option<recents::KeptRemoval>>,
}

enum Backend {
    /// The library of `pinkha.db`: the three SQLite stores on one file.
    Classic {
        docs: SqliteLeafStore,
        dbs: SqliteBookStore,
        shelves: SqliteShelfStore,
    },
    /// A vault of Markdown files: one store implements the three ports.
    Vault { store: MarkdownVaultStore },
}

impl PinkhaApi {
    /// Creates a new API instance backed by a SQLite file at `db_path`.
    ///
    /// The three stores each open their own connection to the same path.
    /// For a real file that is exactly one shared database — but a bare
    /// `":memory:"` gives every connection its own *private* database, so
    /// the leaf, book and shelf stores would silently stop seeing each
    /// other. Any cross-store statement (e.g. `ShelfStore::purge` re-homing
    /// the leaves that referenced the shelf) would then be a no-op, and a
    /// whole class of bug becomes structurally invisible to tests.
    ///
    /// So `":memory:"` is rewritten to a uniquely-named *shared-cache*
    /// in-memory URI: one database, three connections, same semantics as a
    /// file — while staying isolated from any other `PinkhaApi` in the same
    /// process. The database lives as long as a connection is open, which
    /// here is the lifetime of `self`.
    pub fn new(db_path: String) -> Result<Self, PinkhaError> {
        let resolved = if db_path == ":memory:" {
            format!(
                "file:pinkha-mem-{}?mode=memory&cache=shared",
                Uuid::new_v4()
            )
        } else {
            db_path
        };
        let docs = SqliteLeafStore::new(&resolved).map_err(PinkhaError::from)?;
        let dbs = SqliteBookStore::new(&resolved).map_err(PinkhaError::from)?;
        let shelves = SqliteShelfStore::new(&resolved).map_err(PinkhaError::from)?;
        Ok(Self {
            backend: Backend::Classic { docs, dbs, shelves },
            recents: Mutex::new(None),
            recents_removal: Mutex::new(None),
        })
    }

    /// Opens a vault of Markdown files (PHASE-2-VAULT-APP § 2, § 6.2):
    /// `files` is the host's access to it (file coordination on iOS), the
    /// index lives at `index_path` and the caches the app can refetch in
    /// `cache_dir`, both outside the vault. The classic library is not
    /// opened: in vault mode `pinkha.db` is never touched.
    pub fn open_vault(
        files: Arc<dyn VaultFiles>,
        index_path: String,
        cache_dir: String,
    ) -> Result<Self, PinkhaError> {
        validation::validate_string(&index_path, "index_path")?;
        validation::validate_string(&cache_dir, "cache_dir")?;
        let fs = Arc::new(ForeignFileSystem::new(files));
        let cache = Arc::new(StdFileSystem::new(cache_dir));
        let store = MarkdownVaultStore::open_with_cache(
            fs,
            &index_path,
            Box::new(crate::infrastructure::vault::dates::LocalZone),
            Some(cache),
        )
        .map_err(PinkhaError::from)?;
        Ok(Self {
            backend: Backend::Vault { store },
            recents: Mutex::new(None),
            recents_removal: Mutex::new(None),
        })
    }

    /// Opens a non-transactional unit of work that borrows the three
    /// repositories of the backend. Use cases consume `&dyn UnitOfWork`;
    /// this is the bridge that wires the composition root to each call.
    /// The returned UoW's `commit()` is a no-op (the stores write through
    /// on their own); a future transactional impl will swap in here.
    fn uow(&self) -> NoOpUnitOfWork<'_> {
        match &self.backend {
            Backend::Classic { docs, dbs, shelves } => NoOpUnitOfWork::new(docs, dbs, shelves),
            Backend::Vault { store } => NoOpUnitOfWork::new(store, store, store),
        }
    }

    /// Runs an edit of `leaf` that loads it, changes it and saves it back
    /// (PHASE-2-VAULT-APP § 4.5).
    ///
    /// On a vault, such an edit names its blocks by the ids of the text the
    /// editor was served. When the file changed elsewhere since, it is
    /// refused with `Conflict` before it reads anything, rather than
    /// failing on a block whose id was dealt again (`NotFound`). These are
    /// exactly the edits the save's guard (§ 4.3) already refuses after a
    /// change elsewhere: the check names that conflict before the load.
    ///
    /// The file can still change between that check and the edit's own
    /// read. An edit that then fails is checked once more: if the file no
    /// longer holds the served text, its error was computed against a text
    /// the editor never saw, and the answer is `Conflict` again. The save's
    /// guard covers the same race for an edit that succeeds.
    ///
    /// The Library's own rewrites (pin, manual order, move to a shelf,
    /// compost) go through their own port methods, start from the file as
    /// it is, and stay outside, as R4 decided: they lose nothing, and a
    /// leaf served long ago must not block them.
    fn edit_leaf<T>(
        &self,
        leaf: Uuid,
        edit: impl FnOnce(&NoOpUnitOfWork<'_>) -> Result<T, CoreError>,
    ) -> Result<T, PinkhaError> {
        let uow = self.uow();
        let Backend::Vault { store } = &self.backend else {
            return edit(&uow).map_err(PinkhaError::from);
        };
        store.ensure_unchanged_since_served(leaf)?;
        edit(&uow).map_err(|error| match error {
            CoreError::Conflict { .. } => error.into(),
            error => match store.ensure_unchanged_since_served(leaf) {
                Err(conflict @ CoreError::Conflict { .. }) => conflict.into(),
                _ => error.into(),
            },
        })
    }

    /// The SQLite stores, for what only the classic library does (its
    /// file: snapshots, restore, census; the imports). A vault refuses.
    fn classic(
        &self,
    ) -> Result<(&SqliteLeafStore, &SqliteBookStore, &SqliteShelfStore), PinkhaError> {
        match &self.backend {
            Backend::Classic { docs, dbs, shelves } => Ok((docs, dbs, shelves)),
            Backend::Vault { .. } => Err(PinkhaError::InvalidOperation {
                detail: "classic library only: this API is open on a vault".to_string(),
            }),
        }
    }

    /// The vault store, for what only a vault does.
    fn vault(&self) -> Result<&MarkdownVaultStore, PinkhaError> {
        match &self.backend {
            Backend::Vault { store } => Ok(store),
            Backend::Classic { .. } => Err(PinkhaError::InvalidOperation {
                detail: "vault only: this API is open on the classic library".to_string(),
            }),
        }
    }
}
