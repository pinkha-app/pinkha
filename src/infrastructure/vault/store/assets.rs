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

use super::fs::{VaultCondition, VaultFileSystem};
use super::import::{AssetWrite, asset_path};
use super::index::Place;
use super::{MarkdownVaultStore, Vault, paths, vault_error};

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
    /// Could not be copied (unreadable, a write refused): passed over, tried
    /// again at the next opening.
    pub failed: u32,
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
    /// Could not be copied (unreadable, a write refused): passed over, tried
    /// again at the next pass.
    pub failed: u32,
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
}

/// Copies `source`, a file of the device, into `_assets/<name>` unless a
/// file already holds the name — told by its size: reading back a whole
/// video that iCloud may have to download would cost more than it proves.
/// For a file too big to be held in memory, unlike `import_asset`. Works on the files alone: the caller holds
/// no lock of the index, so that hashing and copying a large video under
/// iCloud coordination never stalls the app's other calls. `_assets/` at
/// the root is never indexed, so there is nothing to note afterwards.
pub(super) fn share_into(
    fs: &dyn VaultFileSystem,
    name: &str,
    source: &Path,
) -> Result<AssetWrite, PinkhaError> {
    let path = asset_path(name)?;
    if let Some(holder) = holder_of(fs, &path, source)? {
        return Ok(holder);
    }
    match fs.copy_in(source, &path) {
        Ok(()) => Ok(AssetWrite::Written),
        // Another share wrote it between the look and the copy.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Ok(holder_of(fs, &path, source)?.unwrap_or(AssetWrite::AlreadyThere))
        }
        Err(error) => Err(error.into()),
    }
}

/// What already holds `path` in the vault, told from `source` by size.
fn holder_of(
    fs: &dyn VaultFileSystem,
    path: &str,
    source: &Path,
) -> Result<Option<AssetWrite>, PinkhaError> {
    let Some(there) = fs.stat(path)? else {
        return Ok(None);
    };
    let size = std::fs::metadata(source)?.len();
    Ok(Some(if there.size == Some(size) {
        AssetWrite::AlreadyThere
    } else {
        AssetWrite::Different
    }))
}

fn fetch_into(
    fs: &dyn VaultFileSystem,
    file: &str,
    destination: &Path,
) -> Result<AssetFetch, PinkhaError> {
    let Some(path) = vault_path_of(file) else {
        return Ok(AssetFetch::Missing);
    };
    match fs.copy_out(&path, destination) {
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

/// What one file of a pass to the device came to.
enum Arrival {
    AlreadyHere,
    LeftForItsRow,
    Fetch(AssetFetch),
}

fn arrival(
    fs: &dyn VaultFileSystem,
    device: DeviceFolders,
    kind: AssetKind,
    file: &str,
    max_bytes: u64,
) -> Result<Arrival, PinkhaError> {
    let place = device.place(kind, file);
    if place.try_exists()? {
        return Ok(Arrival::AlreadyHere);
    }
    if kind == AssetKind::Image && left_for_its_row(fs, file, max_bytes)? {
        return Ok(Arrival::LeftForItsRow);
    }
    fetch_into(fs, file, &place).map(Arrival::Fetch)
}

/// A video, or a file the vault says is over `max_bytes`. A size iCloud
/// does not know yet does not hold a picture back.
fn left_for_its_row(
    fs: &dyn VaultFileSystem,
    file: &str,
    max_bytes: u64,
) -> Result<bool, PinkhaError> {
    if is_video_name(file) {
        return Ok(true);
    }
    let Some(path) = vault_path_of(file) else {
        return Ok(false);
    };
    let size = fs.stat(&path)?.and_then(|stat| stat.size);
    Ok(size.is_some_and(|size| size > max_bytes))
}

/// The names of `_assets/`, empty when it does not exist yet. Any other
/// failure means the vault itself cannot be reached: the pass stops there.
fn names_in_assets(fs: &dyn VaultFileSystem) -> Result<BTreeSet<String>, PinkhaError> {
    match fs.list(ASSETS_DIR) {
        Ok(entries) => Ok(entries.into_iter().map(|entry| entry.name).collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(error.into()),
    }
}

// Every copy below runs without the index's lock: only the list of names is
// read under it. One file that fails is counted and passed over, so that it
// never holds back the files after it at each opening.
impl MarkdownVaultStore {
    /// Copies `source`, a file the device just wrote (or one too big for
    /// [`Self::import_asset`]), into `_assets/<name>`. Never replaces a file.
    pub fn copy_asset(&self, name: &str, source: &Path) -> Result<AssetWrite, PinkhaError> {
        share_into(self.fs.as_ref(), name, source).map_err(vault_error)
    }

    /// Copies the vault's copy of a file a leaf names (a bare name, or a
    /// path inside the vault) to `destination`, a file of the device where
    /// nothing is yet. Never writes in the vault.
    pub fn fetch_asset(&self, file: &str, destination: &Path) -> Result<AssetFetch, PinkhaError> {
        fetch_into(self.fs.as_ref(), file, destination).map_err(vault_error)
    }

    /// Copies into `_assets/` every file the library names that it lacks
    /// and `device` has. Cheap enough for each opening: the index gives the
    /// names, one listing of `_assets/` what is there.
    pub fn catch_up_assets(&self, device: &dyn AssetSource) -> Result<AssetCatchUp, PinkhaError> {
        let referenced = self.with(|v| v.referenced_assets())?;
        let fs = self.fs.as_ref();
        let present = names_in_assets(fs).map_err(vault_error)?;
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
            match share_into(fs, &name, &file) {
                Ok(AssetWrite::Written) => report.copied += 1,
                Ok(AssetWrite::AlreadyThere) => report.already_there += 1,
                Ok(AssetWrite::Different) => report.different += 1,
                Err(_) => report.failed += 1,
            }
        }
        Ok(report)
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
        let referenced = self.with(|v| v.referenced_assets())?;
        let fs = self.fs.as_ref();
        names_in_assets(fs).map_err(vault_error)?;
        let mut report = AssetArrivals::default();
        for (kind, file) in referenced {
            match arrival(fs, device, kind, &file, max_bytes) {
                Ok(Arrival::AlreadyHere) => {}
                Ok(Arrival::LeftForItsRow) => report.deferred += 1,
                Ok(Arrival::Fetch(AssetFetch::Fetched)) => report.fetched += 1,
                Ok(Arrival::Fetch(AssetFetch::OnItsWay)) => report.on_their_way += 1,
                Ok(Arrival::Fetch(AssetFetch::Missing)) => report.missing += 1,
                Err(_) => report.failed += 1,
            }
        }
        Ok(report)
    }
}
