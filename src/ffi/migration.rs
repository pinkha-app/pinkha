//! The migration to a vault, for the app (PINKHA-CLOUD § 4): on the classic
//! `PinkhaApi`, which stays the classic library throughout. Its database is
//! read once, by the snapshot; everything else reads the snapshot.

use std::sync::Arc;

use super::validation::validate_string;
use super::vault_files::{ForeignFileSystem, VaultFiles};
use super::{PinkhaApi, PinkhaError};
use crate::application::migration::{
    DestinationState, LibraryCounts, MigrationProgress, MigrationReport, MigrationStep,
    migrate_library_to_vault,
};
use crate::infrastructure::migration::{
    PictureFolders, SqliteClassicLibrary, VaultTarget, destination_state,
};
use crate::infrastructure::vault::dates::LocalZone;
use crate::infrastructure::vault::store::{StdFileSystem, StoreZone, VaultFileSystem};

/// What a destination folder holds (`migration_destination_state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationDestinationFfi {
    Empty,
    ObsidianOnly,
    Interrupted,
    Migrated,
    NotEmpty,
}

impl From<DestinationState> for MigrationDestinationFfi {
    fn from(state: DestinationState) -> Self {
        match state {
            DestinationState::Empty => Self::Empty,
            DestinationState::ObsidianOnly => Self::ObsidianOnly,
            DestinationState::Interrupted => Self::Interrupted,
            DestinationState::Migrated => Self::Migrated,
            DestinationState::NotEmpty => Self::NotEmpty,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationStepFfi {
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

impl From<MigrationStep> for MigrationStepFfi {
    fn from(step: MigrationStep) -> Self {
        match step {
            MigrationStep::Snapshot => Self::Snapshot,
            MigrationStep::Shelves => Self::Shelves,
            MigrationStep::Books => Self::Books,
            MigrationStep::Leaves => Self::Leaves,
            MigrationStep::Bodies => Self::Bodies,
            MigrationStep::Rows => Self::Rows,
            MigrationStep::Compost => Self::Compost,
            MigrationStep::Assets => Self::Assets,
            MigrationStep::Verify => Self::Verify,
        }
    }
}

/// Where the classic library's snapshot goes, and where its pictures are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationSourcesFfi {
    pub snapshot_dir: String,
    pub covers_dir: String,
    pub images_dir: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MigrationCountsFfi {
    pub live_leaves: u32,
    pub composted_leaves: u32,
    pub live_books: u32,
    pub composted_books: u32,
    pub rows: u32,
    pub live_shelves: u32,
    pub composted_shelves: u32,
}

impl From<LibraryCounts> for MigrationCountsFfi {
    fn from(c: LibraryCounts) -> Self {
        Self {
            live_leaves: c.live_leaves,
            composted_leaves: c.composted_leaves,
            live_books: c.live_books,
            composted_books: c.composted_books,
            rows: c.rows,
            live_shelves: c.live_shelves,
            composted_shelves: c.composted_shelves,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MigrationAssetsFfi {
    pub copied: u32,
    pub already_there: u32,
    pub missing: u32,
    pub different: u32,
    /// HEIC/HEIF copied unchanged, which Obsidian does not display: a
    /// warning, with the bare file names (`<uuid>.heic`, no content).
    pub heic: u32,
    pub heic_files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationMismatchFfi {
    pub kind: String,
    pub id: String,
    pub field: String,
    pub category: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationCategoryFfi {
    pub kind: String,
    pub category: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationSkippedFfi {
    pub kind: String,
    pub id: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationNormalisationFfi {
    pub code: String,
    /// True for N1–N11 (met while comparing), false for a change the
    /// migration made before writing.
    pub equivalence: bool,
    pub count: u32,
}

/// What a migration did. Counts, ids, kinds, field names, codes — never
/// content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationReportFfi {
    pub clean: bool,
    pub resumed: bool,
    pub snapshot_path: String,
    pub source: MigrationCountsFfi,
    pub vault: MigrationCountsFfi,
    pub assets: MigrationAssetsFfi,
    pub mismatch_categories: Vec<MigrationCategoryFfi>,
    pub mismatches: Vec<MigrationMismatchFfi>,
    pub skipped: Vec<MigrationSkippedFfi>,
    pub normalisations: Vec<MigrationNormalisationFfi>,
    /// The same report as plain text, to copy into a message.
    pub text: String,
}

impl From<MigrationReport> for MigrationReportFfi {
    fn from(report: MigrationReport) -> Self {
        Self {
            clean: report.is_clean(),
            resumed: report.resumed,
            snapshot_path: report.snapshot_path.clone(),
            source: report.source.into(),
            vault: report.vault.into(),
            assets: MigrationAssetsFfi {
                copied: report.assets.copied,
                already_there: report.assets.already_there,
                missing: report.assets.missing,
                different: report.assets.different,
                heic: report.assets.heic,
                heic_files: report.assets.heic_files.clone(),
            },
            mismatch_categories: report
                .mismatches_by_category()
                .into_iter()
                .map(|((kind, category), count)| MigrationCategoryFfi {
                    kind: kind.as_str().to_string(),
                    category,
                    count,
                })
                .collect(),
            mismatches: report
                .mismatches
                .iter()
                .map(|m| MigrationMismatchFfi {
                    kind: m.kind.as_str().to_string(),
                    id: m.id.to_string(),
                    field: m.field.clone(),
                    category: m.category(),
                })
                .collect(),
            skipped: report
                .skipped
                .iter()
                .map(|s| MigrationSkippedFfi {
                    kind: s.kind.as_str().to_string(),
                    id: s.id.to_string(),
                    reason: s.reason.clone(),
                })
                .collect(),
            normalisations: report
                .normalisations
                .iter()
                .map(|(n, count)| MigrationNormalisationFfi {
                    code: n.code().to_string(),
                    equivalence: n.is_equivalence(),
                    count: *count,
                })
                .collect(),
            text: report.render_text(false),
        }
    }
}

/// Told of each step of a migration, from the thread that runs it. Never
/// calls back into `PinkhaApi`.
#[uniffi::trait_interface]
pub trait MigrationProgressListener: Send + Sync + std::fmt::Debug {
    fn on_progress(&self, step: MigrationStepFfi, done: u32, total: u32);
}

impl PinkhaApi {
    /// What the folder behind `dest_files` holds, for the app to offer the
    /// migration only where it may run: empty, an Obsidian vault with
    /// nothing else, or an interrupted migration. Works on either backend.
    pub fn migration_destination_state(
        &self,
        dest_files: Arc<dyn VaultFiles>,
    ) -> Result<MigrationDestinationFfi, PinkhaError> {
        let fs = ForeignFileSystem::new(dest_files);
        destination_state(&fs)
            .map(Into::into)
            .map_err(PinkhaError::from)
    }

    /// Migrates the classic library into the vault behind `dest_files`
    /// (PINKHA-CLOUD § 4): a snapshot in `sources.snapshot_dir` first, then
    /// every item written from that snapshot, covers and images copied
    /// from their folders, the vault re-read through a fresh index and
    /// compared item by item. The classic library is never written.
    ///
    /// `index_path` and `cache_dir` are the ones the app will open the
    /// vault with. Blocking: call it off the main thread.
    pub fn migrate_library_to_vault(
        &self,
        dest_files: Arc<dyn VaultFiles>,
        index_path: String,
        cache_dir: String,
        sources: MigrationSourcesFfi,
        progress: Option<Arc<dyn MigrationProgressListener>>,
    ) -> Result<MigrationReportFfi, PinkhaError> {
        let (docs, _, _) = self.classic()?;
        validate_string(&index_path, "index_path")?;
        validate_string(&cache_dir, "cache_dir")?;
        validate_string(&sources.snapshot_dir, "snapshot_dir")?;
        validate_string(&sources.covers_dir, "covers_dir")?;
        validate_string(&sources.images_dir, "images_dir")?;

        let library = SqliteClassicLibrary::new(docs, &sources.snapshot_dir);
        let pictures = PictureFolders {
            covers: sources.covers_dir.into(),
            images: sources.images_dir.into(),
        };
        let fs: Arc<dyn VaultFileSystem> = Arc::new(ForeignFileSystem::new(dest_files));
        let cache: Arc<dyn VaultFileSystem> = Arc::new(StdFileSystem::new(cache_dir));
        let target = VaultTarget::new(
            fs,
            index_path,
            Some(cache),
            Box::new(|| Box::new(LocalZone) as Box<dyn StoreZone>),
        );
        let report_progress = |p: MigrationProgress| {
            if let Some(listener) = &progress {
                listener.on_progress(p.step.into(), p.done, p.total);
            }
        };
        migrate_library_to_vault(&library, &pictures, &target, &report_progress)
            .map(Into::into)
            .map_err(PinkhaError::from)
    }
}
