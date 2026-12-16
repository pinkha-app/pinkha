//! A vault's safety net across the FFI (PHASE-2-VAULT-APP § 6.3, § 6.4,
//! step R7): its snapshots, restoring what it lost, and its launch census.
//!
//! The classic library keeps its own (`snapshot_library`, `restore_library`,
//! `library_census`), which refuse on a vault. Here the opposite: what
//! reads the vault refuses on the classic library; what reads a snapshot
//! file (`inspect_vault_snapshot`, `list_vault_snapshots`,
//! `export_vault_snapshot`) works on either.
//!
//! Where they go: `<container>/Documents/Snapshots/Vault/<key>/`, or
//! `Application Support/Pinkha/Snapshots/Vault/<key>/` without iCloud —
//! a folder of their own, so the classic rotation (prefix `pinkha-`) never
//! sees them, and **outside the vault**, so they do not die with it. The
//! host passes the folder; Rust writes the file.

use std::path::Path;

use crate::application::vault_launch::{self, VaultLaunchRecord, VaultLaunchVerdict};
use crate::infrastructure::vault_snapshot::{self, VaultSnapshotCensus};

use super::library::{free_safety_path, prune_snapshots, snapshot_names};
use super::types::LibraryCensusFfi;
use super::validation::validate_string;
use super::{PinkhaApi, PinkhaError};

/// The name every vault snapshot starts with: the rotation touches nothing
/// else in its folder.
const VAULT_SNAPSHOT_PREFIX: &str = "vault-";

/// What a vault snapshot holds (`inspect_vault_snapshot`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultSnapshotCensusFfi {
    pub census: LibraryCensusFfi,
    pub files: u32,
    pub without_bytes: u32,
    pub bytes: u64,
    pub created_at: String,
}

impl From<VaultSnapshotCensus> for VaultSnapshotCensusFfi {
    fn from(c: VaultSnapshotCensus) -> Self {
        Self {
            census: c.census.into(),
            files: c.files,
            without_bytes: c.without_bytes,
            bytes: c.bytes,
            created_at: c.created_at,
        }
    }
}

/// What « restore missing leaves » did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultRestoreOutcomeFfi {
    pub restored: Vec<String>,
    pub path_taken: Vec<String>,
    pub already_present: u32,
    pub without_bytes: u32,
    pub damaged: u32,
    pub census: LibraryCensusFfi,
    pub safety_copy_path: String,
}

/// One launch of one vault (`vault_launch_record`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultLaunchRecordFfi {
    pub vault_key: String,
    pub reachable: bool,
    pub container_marker_found: bool,
    pub census: LibraryCensusFfi,
    pub placeholders: u32,
}

impl From<&VaultLaunchRecordFfi> for VaultLaunchRecord {
    fn from(r: &VaultLaunchRecordFfi) -> Self {
        Self {
            vault_key: r.vault_key.clone(),
            reachable: r.reachable,
            container_marker_found: r.container_marker_found,
            live_leaves: r.census.live_leaves,
            composted_leaves: r.census.composted_leaves,
            live_books: r.census.live_books,
            live_shelves: r.census.live_shelves,
            placeholders: r.placeholders,
        }
    }
}

/// The verdict of a vault's launch census, as Swift sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultLaunchVerdictFfi {
    FirstLaunch,
    Normal,
    LibraryVanished,
    ContainerReset,
    VaultUnreachable,
}

impl From<VaultLaunchVerdict> for VaultLaunchVerdictFfi {
    fn from(v: VaultLaunchVerdict) -> Self {
        match v {
            VaultLaunchVerdict::FirstLaunch => Self::FirstLaunch,
            VaultLaunchVerdict::Normal => Self::Normal,
            VaultLaunchVerdict::LibraryVanished => Self::LibraryVanished,
            VaultLaunchVerdict::ContainerReset => Self::ContainerReset,
            VaultLaunchVerdict::VaultUnreachable => Self::VaultUnreachable,
        }
    }
}

/// The verdict, whether it is worth an alert, and whether this launch's
/// record replaces the previous one in the keychain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultLaunchAssessmentFfi {
    pub verdict: VaultLaunchVerdictFfi,
    pub alarming: bool,
    pub remember: bool,
}

/// Compares this launch of a vault with its previous one (§ 6.4). A free
/// function: an unreachable vault has no `PinkhaApi` to ask.
pub fn evaluate_vault_launch(
    previous: Option<VaultLaunchRecordFfi>,
    current: VaultLaunchRecordFfi,
) -> VaultLaunchAssessmentFfi {
    let previous = previous.as_ref().map(VaultLaunchRecord::from);
    let a = vault_launch::evaluate(previous.as_ref(), &(&current).into());
    VaultLaunchAssessmentFfi {
        verdict: a.verdict.into(),
        alarming: a.alarming,
        remember: a.remember,
    }
}

fn storage(e: std::io::Error) -> PinkhaError {
    PinkhaError::Storage {
        detail: e.to_string(),
    }
}

fn timestamp() -> String {
    chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string()
}

impl PinkhaApi {
    /// Writes a snapshot of the vault's content in `dir` and keeps only the
    /// `keep` most recent there — never dropping the last one with content.
    /// Gives the path written.
    ///
    /// Everything is read before anything is written: a read the host
    /// cancels (the app suspended) abandons the snapshot, creates no file
    /// and never runs the rotation.
    pub fn snapshot_vault(&self, dir: String, keep: u32) -> Result<String, PinkhaError> {
        let store = self.vault()?;
        validate_string(&dir, "dir")?;
        if keep == 0 {
            return Err(PinkhaError::InvalidOperation {
                detail: "keep must be at least 1 — a rotation that keeps nothing is not a backup"
                    .to_string(),
            });
        }
        let files = store.capture()?;
        let base = Path::new(&dir);
        std::fs::create_dir_all(base).map_err(storage)?;
        let target = base.join(format!("{VAULT_SNAPSHOT_PREFIX}{}.db", timestamp()));
        vault_snapshot::write(&target, &files)?;
        prune_snapshots(
            base,
            keep as usize,
            VAULT_SNAPSHOT_PREFIX,
            vault_snapshot::has_content,
        )?;
        Ok(target.to_string_lossy().into_owned())
    }

    /// The vault snapshots in `dir`, newest first.
    pub fn list_vault_snapshots(&self, dir: String) -> Result<Vec<String>, PinkhaError> {
        validate_string(&dir, "dir")?;
        let mut names = snapshot_names(Path::new(&dir), VAULT_SNAPSHOT_PREFIX)?;
        names.reverse();
        Ok(names)
    }

    /// What the vault snapshot at `path` holds, opened read-only. Dates
    /// alone mislead: after a wipe, the newest snapshots are empty.
    pub fn inspect_vault_snapshot(
        &self,
        path: String,
    ) -> Result<VaultSnapshotCensusFfi, PinkhaError> {
        validate_string(&path, "path")?;
        Ok(vault_snapshot::inspect(&path)?.into())
    }

    /// « Restore missing leaves » (§ 6.3): writes back from the snapshot at
    /// `source_path` every file that is missing from the vault — only those,
    /// never replacing a file that is there.
    ///
    /// The snapshot is vetted first; then the vault as it is now is written
    /// to `safety_dir` as a `…-before-restore` snapshot, so the restore
    /// shows up in the list. If that copy cannot be written, nothing is
    /// restored.
    pub fn restore_vault_missing(
        &self,
        source_path: String,
        safety_dir: String,
    ) -> Result<VaultRestoreOutcomeFfi, PinkhaError> {
        let store = self.vault()?;
        validate_string(&source_path, "source_path")?;
        validate_string(&safety_dir, "safety_dir")?;
        // Vetted before the safety copy: a refusal costs nothing.
        let files = vault_snapshot::read(&source_path)?;

        let now = store.capture()?;
        let base = Path::new(&safety_dir);
        std::fs::create_dir_all(base).map_err(storage)?;
        let safety = free_safety_path(base, VAULT_SNAPSHOT_PREFIX, &timestamp());
        vault_snapshot::write(&safety, &now)?;

        let report = store.restore_missing(&files)?;
        Ok(VaultRestoreOutcomeFfi {
            restored: report.restored,
            path_taken: report.path_taken,
            already_present: report.already_present,
            without_bytes: report.without_bytes,
            damaged: report.damaged,
            census: self.vault_census()?,
            safety_copy_path: safety.to_string_lossy().into_owned(),
        })
    }

    /// Writes the files of the vault snapshot at `path` into `dest_dir`, as
    /// a plain folder the user can open anywhere. Adds only: a file already
    /// there is kept. Gives how many files were written.
    pub fn export_vault_snapshot(
        &self,
        path: String,
        dest_dir: String,
    ) -> Result<u32, PinkhaError> {
        validate_string(&path, "path")?;
        validate_string(&dest_dir, "dest_dir")?;
        Ok(vault_snapshot::export_to_folder(&path, &dest_dir)?)
    }

    /// Writes one snapshot of the vault to `dest_path` (for the share
    /// sheet), without rotation. Gives its size in bytes.
    pub fn export_vault(&self, dest_path: String) -> Result<u64, PinkhaError> {
        let store = self.vault()?;
        validate_string(&dest_path, "dest_path")?;
        let files = store.capture()?;
        Ok(vault_snapshot::write(Path::new(&dest_path), &files)?)
    }

    /// This launch of the vault, for its launch census (§ 6.4): the vault's
    /// counts under `vault_key`, placeholders counted as present. The host
    /// measures its container marker before, as for the classic library.
    pub fn vault_launch_record(
        &self,
        vault_key: String,
        container_marker_found: bool,
    ) -> Result<VaultLaunchRecordFfi, PinkhaError> {
        validate_string(&vault_key, "vault_key")?;
        let census = self.vault_census()?;
        let placeholders =
            u32::try_from(self.vault_unavailable_leaves()?.len()).unwrap_or(u32::MAX);
        Ok(VaultLaunchRecordFfi {
            vault_key,
            reachable: true,
            container_marker_found,
            census,
            placeholders,
        })
    }
}
