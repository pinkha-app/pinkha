//! The files beside the text, kept in step between the device's folders
//! and a vault's `_assets/` (#659). In a classic library there is nothing to
//! keep in step: every call answers `NotAVault` (or an empty catch-up).
//!
//! All three may wait on iCloud and on file coordination: call them off the
//! main thread.

use std::path::{Path, PathBuf};

use crate::application::asset_files;
use crate::infrastructure::migration::pictures::PictureFolders;
use crate::infrastructure::vault::store::{
    AssetArrivals, AssetCatchUp, AssetFetch, AssetWrite, DeviceFolders,
};

use super::validation::validate_string;
use super::{Backend, PinkhaApi, PinkhaError};

/// What sharing a file the device just made did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetShareFfi {
    NotAVault,
    Written,
    /// The same file was already in `_assets/`.
    AlreadyThere,
    /// Another file holds that name in `_assets/`: both are kept, nothing
    /// is replaced.
    Different,
}

/// What fetching a file the device lacks did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetFetchFfi {
    NotAVault,
    Fetched,
    /// iCloud is downloading it: ask again later.
    OnItsWay,
    /// The vault does not have it.
    Missing,
}

/// What a catch-up did, counted — never a file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AssetCatchUpFfi {
    pub copied: u32,
    pub already_there: u32,
    pub different: u32,
    pub missing_here: u32,
    /// Could not be copied: passed over, tried again at the next opening.
    pub failed: u32,
}

impl From<AssetCatchUp> for AssetCatchUpFfi {
    fn from(report: AssetCatchUp) -> Self {
        Self {
            copied: report.copied,
            already_there: report.already_there,
            different: report.different,
            missing_here: report.missing_here,
            failed: report.failed,
        }
    }
}

/// What bringing the device every file it lacks did, counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AssetArrivalsFfi {
    pub fetched: u32,
    /// iCloud is downloading them: call again later.
    pub on_their_way: u32,
    pub missing: u32,
    /// Videos and files over the limit, left for their row.
    pub deferred: u32,
    /// Could not be copied: passed over, tried again at the next pass.
    pub failed: u32,
}

impl From<AssetArrivals> for AssetArrivalsFfi {
    fn from(report: AssetArrivals) -> Self {
        Self {
            fetched: report.fetched,
            on_their_way: report.on_their_way,
            missing: report.missing,
            deferred: report.deferred,
            failed: report.failed,
        }
    }
}

/// The name `file` (a bare name, or a path of the vault) has in the
/// device's folder of pictures. Free: the device's folders are reached
/// before any library is open.
pub fn asset_device_name(file: String) -> String {
    asset_files::device_name(&file)
}

impl PinkhaApi {
    /// Copies a file the device just wrote (`source_path`, in its folder of
    /// covers or pictures) into `_assets/<name>`. Never replaces a file.
    pub fn share_asset(
        &self,
        name: String,
        source_path: String,
    ) -> Result<AssetShareFfi, PinkhaError> {
        validate_string(&name, "name")?;
        validate_string(&source_path, "source_path")?;
        let Backend::Vault { store } = &self.backend else {
            return Ok(AssetShareFfi::NotAVault);
        };
        Ok(match store.copy_asset(&name, Path::new(&source_path))? {
            AssetWrite::Written => AssetShareFfi::Written,
            AssetWrite::AlreadyThere => AssetShareFfi::AlreadyThere,
            AssetWrite::Different => AssetShareFfi::Different,
        })
    }

    /// Copies the vault's copy of `file` (a bare name, or a path inside the
    /// vault) to `destination_path`, a file of the device where nothing is
    /// yet. Writes nothing in the vault.
    pub fn fetch_asset(
        &self,
        file: String,
        destination_path: String,
    ) -> Result<AssetFetchFfi, PinkhaError> {
        validate_string(&file, "file")?;
        validate_string(&destination_path, "destination_path")?;
        let Backend::Vault { store } = &self.backend else {
            return Ok(AssetFetchFfi::NotAVault);
        };
        Ok(
            match store.fetch_asset(&file, Path::new(&destination_path))? {
                AssetFetch::Fetched => AssetFetchFfi::Fetched,
                AssetFetch::OnItsWay => AssetFetchFfi::OnItsWay,
                AssetFetch::Missing => AssetFetchFfi::Missing,
            },
        )
    }

    /// Copies into `_assets/` every file the library names that it lacks
    /// and the device has, in `covers_dir` or `images_dir`. Meant for each
    /// opening of a vault: the index gives the names, one listing of
    /// `_assets/` what is there.
    pub fn catch_up_assets(
        &self,
        covers_dir: String,
        images_dir: String,
    ) -> Result<AssetCatchUpFfi, PinkhaError> {
        validate_string(&covers_dir, "covers_dir")?;
        validate_string(&images_dir, "images_dir")?;
        let Backend::Vault { store } = &self.backend else {
            return Ok(AssetCatchUpFfi::default());
        };
        let device = PictureFolders {
            covers: PathBuf::from(covers_dir),
            images: PathBuf::from(images_dir),
        };
        Ok(store.catch_up_assets(&device)?.into())
    }

    /// Copies to the device, in `covers_dir` or `images_dir` under each
    /// file's device name, every cover and picture the library names that
    /// the device lacks. Videos and files over `max_bytes` are left for
    /// their row to fetch with `fetch_asset` when it is shown. Call it
    /// again, spaced out, while some are on their way.
    pub fn fetch_missing_assets(
        &self,
        covers_dir: String,
        images_dir: String,
        max_bytes: u64,
    ) -> Result<AssetArrivalsFfi, PinkhaError> {
        validate_string(&covers_dir, "covers_dir")?;
        validate_string(&images_dir, "images_dir")?;
        let Backend::Vault { store } = &self.backend else {
            return Ok(AssetArrivalsFfi::default());
        };
        let device = DeviceFolders {
            covers: Path::new(&covers_dir),
            images: Path::new(&images_dir),
        };
        Ok(store.fetch_missing_assets(device, max_bytes)?.into())
    }
}
