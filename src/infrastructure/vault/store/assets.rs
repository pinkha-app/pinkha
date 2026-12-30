//! The files beside a vault's text — covers, icons, pictures, PDFs, videos —
//! and the device's own copies of them (#659).
//!
//! The device keeps every such file in its folders (`Covers/`, `Images/`),
//! which is what the app shows; the vault keeps them in `_assets/`, which is
//! what travels to another device and what Obsidian shows. Three moves keep
//! the two in step, and none of them ever deletes or replaces a file of
//! `_assets/`:
//!
//! - **share**: a file the device just made is copied in
//!   ([`MarkdownVaultStore::copy_asset`]);
//! - **fetch**: what the device lacks is copied out, one file
//!   ([`MarkdownVaultStore::fetch_asset`]) or all those the library names
//!   ([`MarkdownVaultStore::fetch_missing_assets`]), asking iCloud first for
//!   a file it has not downloaded;
//! - **catch up**: every file the library names and `_assets/` lacks is
//!   copied in from the device, at each opening
//!   ([`MarkdownVaultStore::catch_up_assets`]) — the files a share missed (the
//!   app killed between saving and sharing, a share that failed) and those
//!   that no share ever saw (an import, a `.pinkha`, restored covers, a
//!   library converted by an earlier build).

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

use crate::application::asset_files::{device_name, is_video_name};
use crate::application::error::PinkhaError;
use crate::application::migration::{AssetKind, AssetSource};
use crate::infrastructure::vault::leaf_format::{ASSETS_DIR, is_asset_name};

use super::fs::VaultCondition;
use super::import::AssetWrite;
use super::index::Place;
use super::{MarkdownVaultStore, Vault, paths};

/// What fetching one file to the device did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetFetch {
    /// Copied to the destination.
    Fetched,
    /// The vault has it but not its bytes: iCloud was asked for them. Fetch
    /// again later.
    OnItsWay,
    /// The vault does not have it (yet: another device may not have shared
    /// it), or the name tries to leave the vault.
    Missing,
}

/// What a catch-up did, counted: never a file name, so that it can be
/// reported anywhere.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AssetCatchUp {
    /// Copied into `_assets/`.
    pub copied: u32,
    /// Already in `_assets/`.
    pub already_there: u32,
    /// Another file holds the name in `_assets/`: both are kept as they are.
    pub different: u32,
    /// Named by the library, but neither in `_assets/` nor on this device.
    pub missing_here: u32,
}

/// What bringing the device every file it lacks did, counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AssetArrivals {
    /// Copied to the device.
    pub fetched: u32,
    /// iCloud is downloading them: bring them again later.
    pub on_their_way: u32,
    /// Not in the vault (yet).
    pub missing: u32,
    /// Videos and files over the limit: left for their row to fetch when
    /// it is shown, so that a device never downloads them unseen.
    pub deferred: u32,
}

/// The device's two folders, flat: covers and icons in one, pictures, PDFs
/// and videos in the other.
#[derive(Debug, Clone, Copy)]
pub struct DeviceFolders<'a> {
    pub covers: &'a Path,
    pub images: &'a Path,
}

impl DeviceFolders<'_> {
    /// Where the device keeps `file`, under its device name.
    fn place(&self, kind: AssetKind, file: &str) -> PathBuf {
        let folder = match kind {
            AssetKind::Cover => self.covers,
            AssetKind::Image => self.images,
        };
        folder.join(device_name(file))
    }
}

/// The path in the vault of a file a leaf names: a bare name (`<uuid>.png`)
/// lives in `_assets/`, a path (`Folder/photo.png`, from Obsidian) is
/// relative to the vault. `None` for anything that would leave the vault:
/// `..`, an absolute path, a backslash, an empty part.
pub(super) fn vault_path_of(file: &str) -> Option<String> {
    let escapes = file.starts_with('/')
        || file.contains('\\')
        || file.split('/').any(|part| part.is_empty() || part == "..");
    if file.is_empty() || escapes {
        return None;
    }
    Some(if file.contains('/') {
        file.to_string()
    } else {
        paths::join(ASSETS_DIR, file)
    })
}

impl Vault<'_> {
    /// Every file of `_assets/` the library names, live or in the compost,
    /// by the folder of the device it lives in. Read from the index alone:
    /// no file of the vault is opened.
    fn referenced_assets(&self) -> Result<BTreeSet<(AssetKind, String)>, PinkhaError> {
        let mut out = BTreeSet::new();
        let mut picture = |value: &Option<String>| {
            if let Some(value) = value.as_deref()
                && is_asset_name(value)
            {
                out.insert((AssetKind::Cover, value.to_string()));
            }
        };
        let mut files = Vec::new();
        for place in [Place::Live, Place::Compost] {
            for leaf in self.index.leaves(place)? {
                picture(&leaf.cover);
                picture(&leaf.icon);
                files.extend(leaf.files);
            }
            for book in self.index.books(place)? {
                picture(&book.cover);
                picture(&book.icon);
            }
            for shelf in self.index.shelves(place)? {
                picture(&shelf.icon);
            }
        }
        out.extend(files.into_iter().map(|name| (AssetKind::Image, name)));
        Ok(out)
    }

    fn fetch_asset(&self, file: &str, destination: &Path) -> Result<AssetFetch, PinkhaError> {
        let Some(path) = vault_path_of(file) else {
            return Ok(AssetFetch::Missing);
        };
        match self.fs.copy_out(&path, destination) {
            Ok(()) => Ok(AssetFetch::Fetched),
            // Another fetch got there first: the device has it.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(AssetFetch::Fetched),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(AssetFetch::Missing),
            Err(error) => match VaultCondition::of(&error) {
                Some(VaultCondition::NotDownloaded { .. }) => Ok(AssetFetch::OnItsWay),
                _ => Err(error.into()),
            },
        }
    }

    fn catch_up_assets(&self, device: &dyn AssetSource) -> Result<AssetCatchUp, PinkhaError> {
        let referenced = self.referenced_assets()?;
        let present: BTreeSet<String> = match self.fs.list(ASSETS_DIR) {
            Ok(entries) => entries.into_iter().map(|entry| entry.name).collect(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeSet::new(),
            Err(error) => return Err(error.into()),
        };
        let mut report = AssetCatchUp::default();
        // A path of the vault is already where the leaf names it.
        let bare = referenced
            .into_iter()
            .filter(|(_, name)| !name.contains('/'));
        for (kind, name) in bare {
            if present.contains(&name) {
                report.already_there += 1;
                continue;
            }
            let Some(file) = device.asset_file(kind, &name) else {
                report.missing_here += 1;
                continue;
            };
            match self.copy_asset(&name, &file)? {
                AssetWrite::Written => report.copied += 1,
                AssetWrite::AlreadyThere => report.already_there += 1,
                AssetWrite::Different => report.different += 1,
            }
        }
        Ok(report)
    }

    fn fetch_missing_assets(
        &self,
        device: DeviceFolders,
        max_bytes: u64,
    ) -> Result<AssetArrivals, PinkhaError> {
        let mut report = AssetArrivals::default();
        for (kind, file) in self.referenced_assets()? {
            let place = device.place(kind, &file);
            if place.try_exists()? {
                continue;
            }
            if kind == AssetKind::Image && self.left_for_its_row(&file, max_bytes)? {
                report.deferred += 1;
                continue;
            }
            match self.fetch_asset(&file, &place)? {
                AssetFetch::Fetched => report.fetched += 1,
                AssetFetch::OnItsWay => report.on_their_way += 1,
                AssetFetch::Missing => report.missing += 1,
            }
        }
        Ok(report)
    }

    /// A video, or a file the vault says is over `max_bytes`. A size iCloud
    /// does not know yet does not hold a picture back.
    fn left_for_its_row(&self, file: &str, max_bytes: u64) -> Result<bool, PinkhaError> {
        if is_video_name(file) {
            return Ok(true);
        }
        let Some(path) = vault_path_of(file) else {
            return Ok(false);
        };
        let size = self.fs.stat(&path)?.and_then(|stat| stat.size);
        Ok(size.is_some_and(|size| size > max_bytes))
    }
}

impl MarkdownVaultStore {
    /// Copies the vault's copy of a file a leaf names (a bare name, or a
    /// path inside the vault) to `destination`, a file of the device where
    /// nothing is yet. Never writes in the vault.
    pub fn fetch_asset(&self, file: &str, destination: &Path) -> Result<AssetFetch, PinkhaError> {
        self.with(|v| v.fetch_asset(file, destination))
    }

    /// Copies into `_assets/` every file the library names that it lacks
    /// and `device` has. Cheap enough for each opening: the index gives the
    /// names, one listing of `_assets/` what is there.
    pub fn catch_up_assets(&self, device: &dyn AssetSource) -> Result<AssetCatchUp, PinkhaError> {
        self.with(|v| v.catch_up_assets(device))
    }

    /// Copies to the device every cover and picture the library names that
    /// the device lacks — from `_assets/`, or from its path in the vault —
    /// asking iCloud for those it has not downloaded. Videos and files over
    /// `max_bytes` are left for their row (`fetch_asset`). Run it again
    /// while some are on their way.
    pub fn fetch_missing_assets(
        &self,
        device: DeviceFolders,
        max_bytes: u64,
    ) -> Result<AssetArrivals, PinkhaError> {
        self.with(|v| v.fetch_missing_assets(device, max_bytes))
    }
}
