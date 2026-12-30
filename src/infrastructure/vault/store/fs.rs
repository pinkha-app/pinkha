//! The filesystem port of the vault store.
//!
//! Every path is **relative to the vault**, `/`-separated, without a leading
//! slash; `""` is the vault itself. The store never sees an absolute path,
//! so phase 2 puts `NSFileCoordinator` (and a security-scoped bookmark)
//! behind the FFI adapter without touching anything above this trait.
//!
//! The contract the store relies on:
//!
//! - files are **bytes**: [`VaultFileSystem::read_bytes`] gives them back
//!   exactly, and [`VaultFileSystem::read`] decodes them as UTF-8 in Rust,
//!   never in the host (PHASE-2-VAULT-APP § 1.2);
//! - [`VaultFileSystem::write_atomic_if`] replaces a file in one step (a
//!   temp file in the same folder, then a rename): a reader sees the old
//!   bytes or the new ones, never half of each. Given the fingerprint of
//!   the bytes the caller last read, it refuses with
//!   [`VaultCondition::Changed`] when the file holds something else (§ 4.3);
//! - an iCloud placeholder (a file whose bytes are not on the device) is
//!   never read and never written: both fail with
//!   [`VaultCondition::NotDownloaded`] (§ 3.2);
//! - [`VaultFileSystem::rename`] moves a file or a folder and **refuses** to
//!   replace anything — a move can never overwrite a note;
//! - **nothing here deletes a user file**. A purge hands the item to the
//!   system trash ([`VaultFileSystem::move_to_trash`]: the Finder Trash, or
//!   iCloud Drive's « Recently Deleted »), where the user can still take it
//!   back. When that is impossible the item stays in `.trash/` and the
//!   purge fails (decision of Gloire, 2026-12-16). The one removal left,
//!   [`VaultFileSystem::remove_empty_dir`], refuses any folder that holds
//!   something.
//!
//! Batches matter: across file coordination each call costs about 1 ms,
//! and one coordinated batch reads 2,500 files 12–14× faster (§ 7.2). Hence
//! [`VaultFileSystem::walk`] and [`VaultFileSystem::read_many`], whose
//! default implementations make one call per item for the backends where a
//! call costs nothing.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use uuid::Uuid;

/// What a path names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
}

/// One item of a folder listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub kind: EntryKind,
}

/// Whether a file's bytes are on this device (`URLUbiquitousItemDownloadingStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Download {
    /// iCloud, and the most recent version known to the device is here.
    Local,
    /// iCloud, here but stale: readable, a newer version exists elsewhere.
    Stale,
    /// iCloud, and only the metadata is here: a placeholder. Reading it
    /// would block until it downloads, so it is never read (§ 3.2).
    NotDownloaded,
    /// Not in iCloud: a plain file.
    #[default]
    NotUbiquitous,
}

impl Download {
    /// False for a placeholder, whose bytes are elsewhere.
    pub fn is_readable(self) -> bool {
        self != Download::NotDownloaded
    }

    /// The name the index stores.
    pub fn as_str(self) -> &'static str {
        match self {
            Download::Local => "local",
            Download::Stale => "stale",
            Download::NotDownloaded => "not_downloaded",
            Download::NotUbiquitous => "not_ubiquitous",
        }
    }

    /// The inverse of [`Download::as_str`]; anything else is a plain file.
    pub fn parse(text: &str) -> Self {
        match text {
            "local" => Download::Local,
            "stale" => Download::Stale,
            "not_downloaded" => Download::NotDownloaded,
            _ => Download::NotUbiquitous,
        }
    }
}

/// What the filesystem knows of an item without reading it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStat {
    pub kind: EntryKind,
    pub modified: Option<SystemTime>,
    /// The file's size in bytes; `None` for a folder.
    pub size: Option<u64>,
    pub download: Download,
    /// iCloud holds other versions of this file that nobody chose between (§ 4.2).
    pub has_conflicts: bool,
}

impl FileStat {
    /// A plain local folder.
    pub fn dir(modified: Option<SystemTime>) -> Self {
        Self {
            kind: EntryKind::Dir,
            modified,
            size: None,
            download: Download::NotUbiquitous,
            has_conflicts: false,
        }
    }

    /// A plain local file.
    pub fn file(modified: Option<SystemTime>, size: u64) -> Self {
        Self {
            kind: EntryKind::File,
            modified,
            size: Some(size),
            download: Download::NotUbiquitous,
            has_conflicts: false,
        }
    }
}

/// One item of a [`VaultFileSystem::walk`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkEntry {
    /// Relative to the vault, not to the folder walked.
    pub path: String,
    pub stat: FileStat,
}

/// One file of a [`VaultFileSystem::read_many`]: its bytes, or why not.
#[derive(Debug)]
pub struct ReadOutcome {
    pub path: String,
    pub contents: io::Result<Vec<u8>>,
}

/// The SHA-256 of a file's bytes, lowercase hexadecimal: what the store
/// compares to know that a file changed, and what the host recomputes
/// (CryptoKit `SHA256`) inside a coordinated write (§ 4.3).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Fingerprint(String);

impl Fingerprint {
    pub fn of(bytes: &[u8]) -> Self {
        Self::hex(ring::digest::digest(&ring::digest::SHA256, bytes))
    }

    /// The fingerprint of a file too big to be held in memory.
    pub fn of_file(path: &Path) -> io::Result<Self> {
        use std::io::Read;
        let mut file = std::fs::File::open(path)?;
        let mut context = ring::digest::Context::new(&ring::digest::SHA256);
        let mut piece = vec![0; 1 << 20];
        loop {
            let read = file.read(&mut piece)?;
            if read == 0 {
                return Ok(Self::hex(context.finish()));
            }
            context.update(&piece[..read]);
        }
    }

    fn hex(digest: ring::digest::Digest) -> Self {
        let mut hex = String::with_capacity(64);
        for byte in digest.as_ref() {
            hex.push_str(&format!("{byte:02x}"));
        }
        Self(hex)
    }

    /// A fingerprint as the index or the host wrote it.
    pub fn from_hex(hex: impl Into<String>) -> Self {
        Self(hex.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The two failures that are not accidents: the store recognises them
/// inside an [`io::Error`] ([`VaultCondition::of`]) and acts on them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultCondition {
    /// The file is an iCloud placeholder: nothing was read or written; the
    /// host has asked for it to download.
    NotDownloaded { path: String },
    /// The file no longer holds the bytes whose fingerprint the write
    /// expected: it changed elsewhere. Nothing was written.
    Changed { path: String },
}

impl VaultCondition {
    /// The condition carried by an I/O error, if any.
    pub fn of(error: &io::Error) -> Option<&VaultCondition> {
        error.get_ref()?.downcast_ref::<VaultCondition>()
    }

    pub fn path(&self) -> &str {
        match self {
            VaultCondition::NotDownloaded { path } | VaultCondition::Changed { path } => path,
        }
    }
}

impl fmt::Display for VaultCondition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VaultCondition::NotDownloaded { path } => {
                write!(f, "`{path}` is not downloaded yet")
            }
            VaultCondition::Changed { path } => write!(f, "`{path}` changed elsewhere"),
        }
    }
}

impl std::error::Error for VaultCondition {}

impl From<VaultCondition> for io::Error {
    fn from(condition: VaultCondition) -> Self {
        io::Error::other(condition)
    }
}

/// The files of a vault, behind a port.
pub trait VaultFileSystem: Send + Sync {
    /// The bytes of a file. A placeholder fails with
    /// [`VaultCondition::NotDownloaded`], without waiting for it.
    fn read_bytes(&self, path: &str) -> io::Result<Vec<u8>>;

    /// The text of a file, decoded here as UTF-8 (as `read_to_string`).
    fn read(&self, path: &str) -> io::Result<String> {
        String::from_utf8(self.read_bytes(path)?).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("`{path}` is not UTF-8: {e}"),
            )
        })
    }

    /// Many files in one call. A file that cannot be read fails alone;
    /// the call itself fails only when nothing could be tried.
    fn read_many(&self, paths: &[String]) -> io::Result<Vec<ReadOutcome>> {
        Ok(paths
            .iter()
            .map(|path| ReadOutcome {
                path: path.clone(),
                contents: self.read_bytes(path),
            })
            .collect())
    }

    /// Replaces (or creates) a file in one step; creates missing folders.
    /// With `expected`, refuses with [`VaultCondition::Changed`] unless the
    /// file exists and holds bytes of that fingerprint. A placeholder is
    /// never written ([`VaultCondition::NotDownloaded`]).
    fn write_atomic_if(
        &self,
        path: &str,
        contents: &[u8],
        expected: Option<&Fingerprint>,
    ) -> io::Result<()>;

    /// [`VaultFileSystem::write_atomic_if`] with no expectation.
    fn write_atomic(&self, path: &str, contents: &str) -> io::Result<()> {
        self.write_atomic_if(path, contents.as_bytes(), None)
    }

    /// Copies a file of the device to `path`, where nothing is yet. A real
    /// folder overrides it: a video must not pass through memory.
    fn copy_in(&self, source: &Path, path: &str) -> io::Result<()> {
        self.write_atomic_if(path, &std::fs::read(source)?, None)
    }

    /// Copies the file at `path` to a file of the device, `destination`,
    /// where nothing is yet — never replaced. A placeholder is not read: its
    /// download is asked for ([`VaultCondition::NotDownloaded`]). A real
    /// folder overrides it: a video must not pass through memory.
    fn copy_out(&self, path: &str, destination: &Path) -> io::Result<()> {
        if destination.try_exists()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let bytes = self.read_bytes(path)?;
        in_one_step(destination, |temp| std::fs::write(temp, &bytes))
    }

    fn create_dir_all(&self, path: &str) -> io::Result<()>;

    /// The items of a folder, in no particular order.
    fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>>;

    /// What is at `path`, `None` when nothing is there. A placeholder is a
    /// file, under its real name, with [`Download::NotDownloaded`].
    fn stat(&self, path: &str) -> io::Result<Option<FileStat>>;

    /// What `path` names, `None` when nothing is there.
    fn kind(&self, path: &str) -> io::Result<Option<EntryKind>> {
        Ok(self.stat(path)?.map(|s| s.kind))
    }

    /// When the item was last modified, `None` when nothing is there.
    fn modified(&self, path: &str) -> io::Result<Option<SystemTime>> {
        Ok(self.stat(path)?.and_then(|s| s.modified))
    }

    /// Every item under `dir` (not `dir` itself), at any depth, with what
    /// [`VaultFileSystem::stat`] says of it; in no particular order.
    fn walk(&self, dir: &str) -> io::Result<Vec<WalkEntry>> {
        let mut out = Vec::new();
        walk_by_listing(self, dir, &mut out)?;
        Ok(out)
    }

    /// Moves a file or a folder; creates `to`'s parent folders. Fails with
    /// [`io::ErrorKind::AlreadyExists`] when `to` exists.
    fn rename(&self, from: &str, to: &str) -> io::Result<()>;

    /// Hands a file or a whole folder to the system trash. Purge only.
    /// Fails with [`io::ErrorKind::Unsupported`] where there is no trash to
    /// hand it to; the item is then left exactly where it was.
    fn move_to_trash(&self, path: &str) -> io::Result<TrashOutcome>;

    /// Removes a folder **only if it is empty**: the path mirrors that an
    /// item leaves in the compost when it comes back. Fails on anything else.
    fn remove_empty_dir(&self, path: &str) -> io::Result<()>;
}

/// The default walk: one `list`, then one `stat` per item.
fn walk_by_listing<F: VaultFileSystem + ?Sized>(
    fs: &F,
    dir: &str,
    out: &mut Vec<WalkEntry>,
) -> io::Result<()> {
    for entry in fs.list(dir)? {
        let path = if dir.is_empty() {
            entry.name
        } else {
            format!("{dir}/{}", entry.name)
        };
        let Some(stat) = fs.stat(&path)? else {
            continue;
        };
        let is_dir = stat.kind == EntryKind::Dir;
        out.push(WalkEntry {
            path: path.clone(),
            stat,
        });
        if is_dir {
            walk_by_listing(fs, &path, out)?;
        }
    }
    Ok(())
}

/// Where the system trash put an item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrashOutcome {
    /// The item's path in the trash, when the system says it.
    pub location: Option<String>,
}

/// Which trash [`StdFileSystem`] hands purged items to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrashTarget {
    /// The user's trash. macOS 15+ only, through `/usr/bin/trash`
    /// (`NSFileManager.trashItem`); unsupported elsewhere. On iOS the trash
    /// comes through the FFI with `NSFileCoordinator` (phase 2).
    System,
    /// A folder outside the vault, standing in for the trash: for tests and
    /// tools, so that they never fill the user's real Trash.
    Folder(PathBuf),
}

fn unsupported(detail: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, detail.into())
}

/// `/usr/bin/trash -v` says `# Moved "<from>" to "<to>"`.
#[cfg(any(target_os = "macos", test))]
fn trashed_location(stdout: &str) -> Option<String> {
    let (_, rest) = stdout.rsplit_once("\" to \"")?;
    rest.trim_end().strip_suffix('"').map(str::to_string)
}

// ---------------------------------------------------------------------------
// std::fs
// ---------------------------------------------------------------------------

/// A vault on a real disk.
#[derive(Debug)]
pub struct StdFileSystem {
    root: PathBuf,
    trash: TrashTarget,
}

impl StdFileSystem {
    /// A vault whose purges go to the user's trash.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            trash: TrashTarget::System,
        }
    }

    /// A vault whose purges go to `folder` (outside the vault) instead.
    pub fn with_trash_folder(root: impl Into<PathBuf>, folder: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            trash: TrashTarget::Folder(folder.into()),
        }
    }

    pub fn trash(&self) -> &TrashTarget {
        &self.trash
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The absolute path of a vault path. A path that would leave the vault
    /// (`..`, an absolute path) is refused.
    fn resolve(&self, path: &str) -> io::Result<PathBuf> {
        let relative = Path::new(path);
        let escapes = relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir));
        if escapes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("`{path}` is not a path inside the vault"),
            ));
        }
        Ok(self.root.join(relative))
    }
}

/// Fills a hidden file beside `target`, then gives it its name: same
/// volume, so the rename is atomic.
fn in_one_step(target: &Path, fill: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent folder"))?;
    std::fs::create_dir_all(parent)?;
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = parent.join(format!(".{name}.pinkha-tmp-{}", Uuid::new_v4().simple()));
    let written = fill(&temp).and_then(|()| std::fs::rename(&temp, target));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

impl VaultFileSystem for StdFileSystem {
    fn read_bytes(&self, path: &str) -> io::Result<Vec<u8>> {
        std::fs::read(self.resolve(path)?)
    }

    fn write_atomic_if(
        &self,
        path: &str,
        contents: &[u8],
        expected: Option<&Fingerprint>,
    ) -> io::Result<()> {
        use std::io::Write;
        let target = self.resolve(path)?;
        if let Some(expected) = expected {
            // Without file coordination there is a window between this
            // read and the rename; the host adapter closes it (§ 1.6).
            let unchanged = match std::fs::read(&target) {
                Ok(bytes) => Fingerprint::of(&bytes) == *expected,
                Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                Err(e) => return Err(e),
            };
            if !unchanged {
                return Err(VaultCondition::Changed {
                    path: path.to_string(),
                }
                .into());
            }
        }
        in_one_step(&target, |temp| {
            let mut file = std::fs::File::create(temp)?;
            file.write_all(contents)?;
            file.sync_all()
        })
    }

    fn copy_in(&self, source: &Path, path: &str) -> io::Result<()> {
        let target = self.resolve(path)?;
        if target.try_exists()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        in_one_step(&target, |temp| std::fs::copy(source, temp).map(|_| ()))
    }

    fn copy_out(&self, path: &str, destination: &Path) -> io::Result<()> {
        let source = self.resolve(path)?;
        if destination.try_exists()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        in_one_step(destination, |temp| std::fs::copy(&source, temp).map(|_| ()))
    }

    fn create_dir_all(&self, path: &str) -> io::Result<()> {
        std::fs::create_dir_all(self.resolve(path)?)
    }

    fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(self.resolve(dir)?)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let kind = if file_type.is_dir() {
                EntryKind::Dir
            } else if file_type.is_file() {
                EntryKind::File
            } else {
                // Symbolic links and the like: never followed.
                continue;
            };
            out.push(DirEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                kind,
            });
        }
        Ok(out)
    }

    fn stat(&self, path: &str) -> io::Result<Option<FileStat>> {
        match std::fs::symlink_metadata(self.resolve(path)?) {
            Ok(meta) if meta.is_dir() => Ok(Some(FileStat::dir(meta.modified().ok()))),
            Ok(meta) if meta.is_file() => {
                Ok(Some(FileStat::file(meta.modified().ok(), meta.len())))
            }
            // A symbolic link is never followed: nothing the vault holds.
            Ok(_) => Ok(None),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let source = self.resolve(from)?;
        let target = self.resolve(to)?;
        if std::fs::symlink_metadata(&target).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("`{to}` already exists"),
            ));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(source, target)
    }

    fn move_to_trash(&self, path: &str) -> io::Result<TrashOutcome> {
        if path.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the vault itself never goes to the trash",
            ));
        }
        let source = self.resolve(path)?;
        if std::fs::symlink_metadata(&source).is_err() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("`{path}` does not exist"),
            ));
        }
        match &self.trash {
            TrashTarget::Folder(folder) => {
                std::fs::create_dir_all(folder)?;
                let name = source
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let mut target = folder.join(&name);
                if std::fs::symlink_metadata(&target).is_ok() {
                    target = folder.join(format!("{name} {}", Uuid::new_v4().simple()));
                }
                std::fs::rename(&source, &target)?;
                Ok(TrashOutcome {
                    location: Some(target.to_string_lossy().into_owned()),
                })
            }
            TrashTarget::System => system_trash(&source),
        }
    }

    fn remove_empty_dir(&self, path: &str) -> io::Result<()> {
        if path.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the vault itself is never removed",
            ));
        }
        // `remove_dir` refuses a folder that holds anything.
        std::fs::remove_dir(self.resolve(path)?)
    }
}

/// The user's trash on macOS 15+: `/usr/bin/trash` calls
/// `NSFileManager.trashItem` and says where the item went.
#[cfg(target_os = "macos")]
fn system_trash(source: &Path) -> io::Result<TrashOutcome> {
    const TOOL: &str = "/usr/bin/trash";
    if !Path::new(TOOL).exists() {
        return Err(unsupported("the system trash needs macOS 15 or later"));
    }
    let output = std::process::Command::new(TOOL)
        .arg("-s")
        .arg("-v")
        .arg(source)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "the system refused to move it to the trash: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(TrashOutcome {
        location: trashed_location(&String::from_utf8_lossy(&output.stdout)),
    })
}

#[cfg(not(target_os = "macos"))]
fn system_trash(_source: &Path) -> io::Result<TrashOutcome> {
    Err(unsupported(
        "no system trash on this platform: the item stays in the compost",
    ))
}

// ---------------------------------------------------------------------------
// In memory
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum MemoryNode {
    File {
        bytes: Vec<u8>,
        modified: SystemTime,
        download: Download,
        has_conflicts: bool,
    },
    Dir {
        modified: SystemTime,
    },
}

impl MemoryNode {
    fn kind(&self) -> EntryKind {
        match self {
            MemoryNode::File { .. } => EntryKind::File,
            MemoryNode::Dir { .. } => EntryKind::Dir,
        }
    }

    fn stat(&self) -> FileStat {
        match self {
            MemoryNode::File {
                bytes,
                modified,
                download,
                has_conflicts,
            } => FileStat {
                kind: EntryKind::File,
                modified: Some(*modified),
                size: Some(bytes.len() as u64),
                download: *download,
                has_conflicts: *has_conflicts,
            },
            MemoryNode::Dir { modified } => FileStat::dir(Some(*modified)),
        }
    }
}

/// A vault in memory, for tests: the same contract as [`StdFileSystem`],
/// with a log of every write so a test can prove that reading wrote nothing.
///
/// It also plays what only iCloud and other apps do: a file can become a
/// placeholder ([`MemoryFileSystem::set_download`]), carry a conflict
/// ([`MemoryFileSystem::set_conflicts`]), or be changed, moved and removed
/// by someone else (the `*_externally` methods, which the write log does
/// not record). Its clock is strictly increasing, one millisecond at least
/// per change, so two writes never share a modification date.
#[derive(Debug, Default)]
pub struct MemoryFileSystem {
    nodes: Mutex<BTreeMap<String, MemoryNode>>,
    clock: Mutex<Option<SystemTime>>,
    writes: Mutex<Vec<String>>,
    downloads: Mutex<Vec<String>>,
    /// What went to the trash: original path, and its files by path.
    trashed: Mutex<Vec<(String, BTreeMap<String, String>)>>,
    trash_refused: std::sync::atomic::AtomicBool,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl MemoryFileSystem {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every path written, renamed to or removed, in order.
    pub fn writes(&self) -> Vec<String> {
        locked(&self.writes).clone()
    }

    /// Every placeholder a read asked to download, in order.
    pub fn requested_downloads(&self) -> Vec<String> {
        locked(&self.downloads).clone()
    }

    /// Everything handed to the trash, in order: its vault path, and the
    /// text of every file it held (by vault path).
    pub fn trash(&self) -> Vec<(String, BTreeMap<String, String>)> {
        locked(&self.trashed).clone()
    }

    /// Makes the trash unavailable (`false`), as on a platform without one.
    pub fn set_trash_available(&self, available: bool) {
        self.trash_refused
            .store(!available, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn clear_writes(&self) {
        locked(&self.writes).clear();
    }

    /// Every file, path → text, sorted by path. A placeholder is listed
    /// with the bytes it will download.
    pub fn files(&self) -> BTreeMap<String, String> {
        locked(&self.nodes)
            .iter()
            .filter_map(|(path, node)| match node {
                MemoryNode::File { bytes, .. } => {
                    Some((path.clone(), String::from_utf8_lossy(bytes).into_owned()))
                }
                MemoryNode::Dir { .. } => None,
            })
            .collect()
    }

    /// Sets what iCloud says of a file's bytes: [`Download::NotDownloaded`]
    /// makes it a placeholder (its bytes stay, as they do in iCloud). False
    /// when there is no such file.
    pub fn set_download(&self, path: &str, state: Download) -> bool {
        match locked(&self.nodes).get_mut(path) {
            Some(MemoryNode::File { download, .. }) => {
                *download = state;
                true
            }
            _ => false,
        }
    }

    /// Marks a file as having (or no longer having) unresolved conflict versions.
    pub fn set_conflicts(&self, path: &str, conflicts: bool) -> bool {
        match locked(&self.nodes).get_mut(path) {
            Some(MemoryNode::File { has_conflicts, .. }) => {
                *has_conflicts = conflicts;
                true
            }
            _ => false,
        }
    }

    /// Another app (or another device) writes a file: not in the write log.
    /// A placeholder stays one — the new version is elsewhere too.
    pub fn write_externally(&self, path: &str, text: &str) -> io::Result<()> {
        let now = self.tick();
        let mut nodes = locked(&self.nodes);
        if matches!(nodes.get(path), Some(MemoryNode::Dir { .. })) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("`{path}` is a folder"),
            ));
        }
        Self::ensure_parents(&mut nodes, path, now)?;
        let (download, has_conflicts) = match nodes.get(path) {
            Some(MemoryNode::File {
                download,
                has_conflicts,
                ..
            }) => (*download, *has_conflicts),
            _ => (Download::NotUbiquitous, false),
        };
        nodes.insert(
            path.to_string(),
            MemoryNode::File {
                bytes: text.as_bytes().to_vec(),
                modified: now,
                download,
                has_conflicts,
            },
        );
        Ok(())
    }

    /// Another app moves a file or a folder: not in the write log.
    pub fn rename_externally(&self, from: &str, to: &str) -> io::Result<()> {
        let now = self.tick();
        let mut nodes = locked(&self.nodes);
        Self::move_nodes(&mut nodes, from, to, now)
    }

    /// Another app (Finder, Obsidian) takes a file or a folder out of the
    /// vault: not in the write log. What it held is returned, by path.
    pub fn take_externally(&self, path: &str) -> io::Result<BTreeMap<String, String>> {
        let mut nodes = locked(&self.nodes);
        if !nodes.contains_key(path) {
            return Err(Self::not_found(path));
        }
        Ok(Self::detach(&mut nodes, path))
    }

    /// The next modification date: now, and always after the previous one.
    fn tick(&self) -> SystemTime {
        let mut last = locked(&self.clock);
        let now = SystemTime::now();
        let next = match *last {
            Some(previous) if now <= previous + Duration::from_millis(1) => {
                previous + Duration::from_millis(1)
            }
            _ => now,
        };
        *last = Some(next);
        next
    }

    fn log(&self, path: &str) {
        locked(&self.writes).push(path.to_string());
    }

    fn ensure_parents(
        nodes: &mut BTreeMap<String, MemoryNode>,
        path: &str,
        now: SystemTime,
    ) -> io::Result<()> {
        let mut prefix = String::new();
        let parts: Vec<&str> = path.split('/').collect();
        for part in &parts[..parts.len().saturating_sub(1)] {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            match nodes.get(&prefix) {
                Some(MemoryNode::Dir { .. }) => {}
                Some(MemoryNode::File { .. }) => {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        format!("`{prefix}` is a file"),
                    ));
                }
                None => {
                    nodes.insert(prefix.clone(), MemoryNode::Dir { modified: now });
                }
            }
        }
        Ok(())
    }

    /// Moves `from` and everything under it to `to`, refusing to replace.
    fn move_nodes(
        nodes: &mut BTreeMap<String, MemoryNode>,
        from: &str,
        to: &str,
        now: SystemTime,
    ) -> io::Result<()> {
        if !nodes.contains_key(from) {
            return Err(Self::not_found(from));
        }
        if nodes.contains_key(to) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("`{to}` already exists"),
            ));
        }
        if Self::is_under(to, from) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a folder cannot move into itself",
            ));
        }
        Self::ensure_parents(nodes, to, now)?;
        for path in Self::paths_at(nodes, from) {
            if let Some(node) = nodes.remove(&path) {
                let new_path = format!("{to}{}", &path[from.len()..]);
                nodes.insert(new_path, node);
            }
        }
        Ok(())
    }

    /// `path` and everything under it.
    fn paths_at(nodes: &BTreeMap<String, MemoryNode>, path: &str) -> Vec<String> {
        nodes
            .keys()
            .filter(|p| p.as_str() == path || Self::is_under(p, path))
            .cloned()
            .collect()
    }

    /// Takes `path` and everything under it out of the tree; returns the files.
    fn detach(nodes: &mut BTreeMap<String, MemoryNode>, path: &str) -> BTreeMap<String, String> {
        let mut files = BTreeMap::new();
        for p in Self::paths_at(nodes, path) {
            if let Some(MemoryNode::File { bytes, .. }) = nodes.remove(&p) {
                files.insert(p, String::from_utf8_lossy(&bytes).into_owned());
            }
        }
        files
    }

    fn not_found(path: &str) -> io::Error {
        io::Error::new(io::ErrorKind::NotFound, format!("`{path}` does not exist"))
    }

    fn is_under(path: &str, dir: &str) -> bool {
        dir.is_empty() || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
    }
}

impl VaultFileSystem for MemoryFileSystem {
    fn read_bytes(&self, path: &str) -> io::Result<Vec<u8>> {
        match locked(&self.nodes).get(path) {
            Some(MemoryNode::File {
                download: Download::NotDownloaded,
                ..
            }) => {
                locked(&self.downloads).push(path.to_string());
                Err(VaultCondition::NotDownloaded {
                    path: path.to_string(),
                }
                .into())
            }
            Some(MemoryNode::File { bytes, .. }) => Ok(bytes.clone()),
            Some(MemoryNode::Dir { .. }) => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("`{path}` is a folder"),
            )),
            None => Err(Self::not_found(path)),
        }
    }

    fn write_atomic_if(
        &self,
        path: &str,
        contents: &[u8],
        expected: Option<&Fingerprint>,
    ) -> io::Result<()> {
        let now = self.tick();
        let mut nodes = locked(&self.nodes);
        let (download, has_conflicts) = match nodes.get(path) {
            Some(MemoryNode::Dir { .. }) => {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("`{path}` is a folder"),
                ));
            }
            Some(MemoryNode::File {
                download: Download::NotDownloaded,
                ..
            }) => {
                return Err(VaultCondition::NotDownloaded {
                    path: path.to_string(),
                }
                .into());
            }
            Some(MemoryNode::File {
                bytes,
                download,
                has_conflicts,
                ..
            }) => {
                if expected.is_some_and(|fp| Fingerprint::of(bytes) != *fp) {
                    return Err(VaultCondition::Changed {
                        path: path.to_string(),
                    }
                    .into());
                }
                let download = match download {
                    Download::Stale => Download::Local,
                    other => *other,
                };
                (download, *has_conflicts)
            }
            None if expected.is_some() => {
                return Err(VaultCondition::Changed {
                    path: path.to_string(),
                }
                .into());
            }
            None => (Download::NotUbiquitous, false),
        };
        Self::ensure_parents(&mut nodes, path, now)?;
        nodes.insert(
            path.to_string(),
            MemoryNode::File {
                bytes: contents.to_vec(),
                modified: now,
                download,
                has_conflicts,
            },
        );
        drop(nodes);
        self.log(path);
        Ok(())
    }

    fn create_dir_all(&self, path: &str) -> io::Result<()> {
        if path.is_empty() {
            return Ok(());
        }
        let now = self.tick();
        let mut nodes = locked(&self.nodes);
        Self::ensure_parents(&mut nodes, path, now)?;
        match nodes.get(path) {
            Some(MemoryNode::Dir { .. }) => Ok(()),
            Some(MemoryNode::File { .. }) => Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("`{path}` is a file"),
            )),
            None => {
                nodes.insert(path.to_string(), MemoryNode::Dir { modified: now });
                Ok(())
            }
        }
    }

    fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
        let nodes = locked(&self.nodes);
        if !dir.is_empty() && !matches!(nodes.get(dir), Some(MemoryNode::Dir { .. })) {
            return Err(Self::not_found(dir));
        }
        Ok(nodes
            .iter()
            .filter_map(|(path, node)| {
                let rest = if dir.is_empty() {
                    path.as_str()
                } else {
                    path.strip_prefix(dir)?.strip_prefix('/')?
                };
                (!rest.contains('/')).then(|| DirEntry {
                    name: rest.to_string(),
                    kind: node.kind(),
                })
            })
            .collect())
    }

    fn stat(&self, path: &str) -> io::Result<Option<FileStat>> {
        if path.is_empty() {
            return Ok(Some(FileStat::dir(None)));
        }
        Ok(locked(&self.nodes).get(path).map(MemoryNode::stat))
    }

    fn walk(&self, dir: &str) -> io::Result<Vec<WalkEntry>> {
        let nodes = locked(&self.nodes);
        if !dir.is_empty() && !matches!(nodes.get(dir), Some(MemoryNode::Dir { .. })) {
            return Err(Self::not_found(dir));
        }
        Ok(nodes
            .iter()
            .filter(|(path, _)| Self::is_under(path, dir))
            .map(|(path, node)| WalkEntry {
                path: path.clone(),
                stat: node.stat(),
            })
            .collect())
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let now = self.tick();
        let mut nodes = locked(&self.nodes);
        Self::move_nodes(&mut nodes, from, to, now)?;
        drop(nodes);
        self.log(to);
        Ok(())
    }

    fn move_to_trash(&self, path: &str) -> io::Result<TrashOutcome> {
        if path.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the vault itself never goes to the trash",
            ));
        }
        if self.trash_refused.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(unsupported("the trash is unavailable"));
        }
        let mut nodes = locked(&self.nodes);
        if !nodes.contains_key(path) {
            return Err(Self::not_found(path));
        }
        let files = Self::detach(&mut nodes, path);
        drop(nodes);
        locked(&self.trashed).push((path.to_string(), files));
        self.log(path);
        Ok(TrashOutcome {
            location: Some(format!("Trash/{path}")),
        })
    }

    fn remove_empty_dir(&self, path: &str) -> io::Result<()> {
        let mut nodes = locked(&self.nodes);
        if !matches!(nodes.get(path), Some(MemoryNode::Dir { .. })) {
            return Err(Self::not_found(path));
        }
        if nodes.keys().any(|p| Self::is_under(p, path) && p != path) {
            return Err(io::Error::new(
                io::ErrorKind::DirectoryNotEmpty,
                format!("`{path}` is not empty"),
            ));
        }
        nodes.remove(path);
        drop(nodes);
        self.log(path);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_copied_in_once_and_never_over_another() {
        let dir = std::env::temp_dir().join(format!("pinkha-copy-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.mov");
        std::fs::write(&source, b"moving").unwrap();
        let on_disk = StdFileSystem::new(dir.join("vault"));
        for fs in [&on_disk as &dyn VaultFileSystem, &MemoryFileSystem::new()] {
            fs.copy_in(&source, "_assets/a.mov").unwrap();
            assert_eq!(fs.read_bytes("_assets/a.mov").unwrap(), b"moving");
            assert_eq!(fs.list("_assets").unwrap().len(), 1);
        }
        let refused = on_disk.copy_in(&source, "_assets/a.mov").unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            Fingerprint::of_file(&source).unwrap(),
            Fingerprint::of(b"moving")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn exercise(fs: &dyn VaultFileSystem) {
        fs.write_atomic("A/b.md", "one").unwrap();
        assert_eq!(fs.read("A/b.md").unwrap(), "one");
        assert_eq!(fs.kind("A").unwrap(), Some(EntryKind::Dir));
        assert_eq!(fs.kind("A/b.md").unwrap(), Some(EntryKind::File));
        assert_eq!(fs.kind("nope").unwrap(), None);
        assert!(fs.modified("A/b.md").unwrap().is_some());
        assert!(fs.modified("nope").unwrap().is_none());
        fs.write_atomic("A/b.md", "two").unwrap();
        assert_eq!(fs.read("A/b.md").unwrap(), "two");

        // A move never overwrites.
        fs.write_atomic("c.md", "three").unwrap();
        let refused = fs.rename("c.md", "A/b.md").unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs.read("A/b.md").unwrap(), "two");

        // Folders move with their contents.
        fs.rename("A", "Z/A").unwrap();
        assert_eq!(fs.read("Z/A/b.md").unwrap(), "two");
        assert_eq!(fs.kind("A").unwrap(), None);
        let mut names: Vec<String> = fs.list("").unwrap().into_iter().map(|e| e.name).collect();
        names.sort();
        assert!(names.contains(&"Z".to_string()) && names.contains(&"c.md".to_string()));
        assert_eq!(
            fs.list("Z").unwrap(),
            vec![DirEntry {
                name: "A".into(),
                kind: EntryKind::Dir
            }]
        );

        fs.create_dir_all("E/F").unwrap();
        assert_eq!(fs.kind("E/F").unwrap(), Some(EntryKind::Dir));
        // Only an empty folder can be removed.
        assert!(fs.remove_empty_dir("E").is_err());
        assert!(fs.remove_empty_dir("Z/A").is_err(), "it holds a file");
        assert!(fs.remove_empty_dir("").is_err());
        fs.remove_empty_dir("E/F").unwrap();
        assert_eq!(fs.kind("E/F").unwrap(), None);
        assert_eq!(fs.kind("E").unwrap(), Some(EntryKind::Dir));

        // A purge hands the folder to the trash, contents included.
        let outcome = fs.move_to_trash("Z").unwrap();
        assert!(outcome.location.is_some());
        assert_eq!(fs.kind("Z/A/b.md").unwrap(), None);
        assert!(fs.move_to_trash("").is_err());
        assert_eq!(
            fs.move_to_trash("missing").unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert!(fs.read("Z/A/b.md").is_err());
        assert!(fs.list("missing").is_err());
    }

    /// The batch methods, bytes and the conditional write (PHASE-2 § 1.2).
    fn exercise_widened(fs: &dyn VaultFileSystem) {
        // Bytes come back exactly, invalid UTF-8 included; text refuses it.
        let bytes = b"\xEF\xBB\xBFhello\r\n\xFF".to_vec();
        fs.write_atomic_if("W/raw.md", &bytes, None).unwrap();
        assert_eq!(fs.read_bytes("W/raw.md").unwrap(), bytes);
        assert_eq!(
            fs.read("W/raw.md").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );

        // stat: kind, size, a plain file.
        let stat = fs.stat("W/raw.md").unwrap().unwrap();
        assert_eq!(stat.kind, EntryKind::File);
        assert_eq!(stat.size, Some(bytes.len() as u64));
        assert!(stat.modified.is_some());
        assert_eq!(stat.download, Download::NotUbiquitous);
        assert!(!stat.has_conflicts);
        let dir = fs.stat("W").unwrap().unwrap();
        assert_eq!((dir.kind, dir.size), (EntryKind::Dir, None));
        assert_eq!(fs.stat("W/none.md").unwrap(), None);
        assert_eq!(fs.stat("").unwrap().map(|s| s.kind), Some(EntryKind::Dir));

        // The conditional write: the expected fingerprint, or nothing written.
        let seen = Fingerprint::of(&bytes);
        fs.write_atomic_if("W/raw.md", b"mine", Some(&seen))
            .unwrap();
        let stale = fs
            .write_atomic_if("W/raw.md", b"lost", Some(&seen))
            .unwrap_err();
        assert_eq!(
            VaultCondition::of(&stale),
            Some(&VaultCondition::Changed {
                path: "W/raw.md".into()
            })
        );
        assert_eq!(fs.read("W/raw.md").unwrap(), "mine");
        let gone = fs
            .write_atomic_if("W/missing.md", b"x", Some(&seen))
            .unwrap_err();
        assert!(matches!(
            VaultCondition::of(&gone),
            Some(VaultCondition::Changed { .. })
        ));
        assert_eq!(fs.kind("W/missing.md").unwrap(), None);

        // walk: every item below, with vault paths, in one call.
        fs.write_atomic("W/X/Y/deep.md", "d").unwrap();
        let mut walked: Vec<(String, EntryKind)> = fs
            .walk("W")
            .unwrap()
            .into_iter()
            .map(|e| (e.path, e.stat.kind))
            .collect();
        walked.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            walked,
            vec![
                ("W/X".to_string(), EntryKind::Dir),
                ("W/X/Y".to_string(), EntryKind::Dir),
                ("W/X/Y/deep.md".to_string(), EntryKind::File),
                ("W/raw.md".to_string(), EntryKind::File),
            ]
        );
        assert!(
            fs.walk("")
                .unwrap()
                .iter()
                .any(|e| e.path == "W/X/Y/deep.md")
        );
        assert_eq!(fs.walk("nope").unwrap_err().kind(), io::ErrorKind::NotFound);

        // read_many: each file alone, in order.
        let read = fs
            .read_many(&["W/raw.md".to_string(), "W/none.md".to_string()])
            .unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].path, "W/raw.md");
        assert_eq!(read[0].contents.as_deref().ok(), Some(&b"mine"[..]));
        assert_eq!(
            read[1].contents.as_ref().map_err(io::Error::kind).err(),
            Some(io::ErrorKind::NotFound)
        );
    }

    /// A backend with nothing but the required methods: the defaults.
    struct Minimal<'a>(&'a MemoryFileSystem);

    impl VaultFileSystem for Minimal<'_> {
        fn read_bytes(&self, path: &str) -> io::Result<Vec<u8>> {
            self.0.read_bytes(path)
        }
        fn write_atomic_if(
            &self,
            path: &str,
            contents: &[u8],
            expected: Option<&Fingerprint>,
        ) -> io::Result<()> {
            self.0.write_atomic_if(path, contents, expected)
        }
        fn create_dir_all(&self, path: &str) -> io::Result<()> {
            self.0.create_dir_all(path)
        }
        fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
            self.0.list(dir)
        }
        fn stat(&self, path: &str) -> io::Result<Option<FileStat>> {
            self.0.stat(path)
        }
        fn rename(&self, from: &str, to: &str) -> io::Result<()> {
            self.0.rename(from, to)
        }
        fn move_to_trash(&self, path: &str) -> io::Result<TrashOutcome> {
            self.0.move_to_trash(path)
        }
        fn remove_empty_dir(&self, path: &str) -> io::Result<()> {
            self.0.remove_empty_dir(path)
        }
    }

    #[test]
    fn the_default_batches_answer_what_one_call_per_item_answers() {
        let memory = MemoryFileSystem::new();
        exercise_widened(&Minimal(&memory));
        let memory = MemoryFileSystem::new();
        for path in [
            "a.md",
            "S/b.md",
            "S/T/c.md",
            ".trash/d.md",
            "S/.pinkha.yaml",
        ] {
            memory.write_atomic(path, path).unwrap();
        }
        memory.set_download("S/b.md", Download::NotDownloaded);
        let sorted = |mut entries: Vec<WalkEntry>| {
            entries.sort_by(|a, b| a.path.cmp(&b.path));
            entries
        };
        for dir in ["", "S", ".trash"] {
            assert_eq!(
                sorted(memory.walk(dir).unwrap()),
                sorted(Minimal(&memory).walk(dir).unwrap()),
                "walk({dir:?})"
            );
        }
        let paths: Vec<String> = ["a.md", "S/b.md", "none"].map(String::from).to_vec();
        let fast = memory.read_many(&paths).unwrap();
        let slow = Minimal(&memory).read_many(&paths).unwrap();
        for (f, s) in fast.iter().zip(&slow) {
            assert_eq!(f.path, s.path);
            assert_eq!(f.contents.as_ref().ok(), s.contents.as_ref().ok());
            assert_eq!(
                f.contents.as_ref().map_err(|e| e.to_string()).err(),
                s.contents.as_ref().map_err(|e| e.to_string()).err()
            );
        }
        assert_eq!(Minimal(&memory).kind("S").unwrap(), Some(EntryKind::Dir));
        assert!(Minimal(&memory).modified("a.md").unwrap().is_some());
    }

    #[test]
    fn a_placeholder_is_never_read_nor_written() {
        let fs = MemoryFileSystem::new();
        fs.write_atomic("a.md", "on the Mac").unwrap();
        assert!(fs.set_download("a.md", Download::NotDownloaded));
        assert!(!fs.set_download("missing.md", Download::Local));
        let stat = fs.stat("a.md").unwrap().unwrap();
        assert_eq!(stat.download, Download::NotDownloaded);
        assert!(!stat.download.is_readable());
        assert_eq!(stat.size, Some(10), "iCloud knows its size");

        let refused = fs.read("a.md").unwrap_err();
        assert_eq!(
            VaultCondition::of(&refused),
            Some(&VaultCondition::NotDownloaded {
                path: "a.md".into()
            })
        );
        assert_eq!(fs.requested_downloads(), vec!["a.md".to_string()]);
        fs.clear_writes();
        let refused = fs.write_atomic("a.md", "would fork it").unwrap_err();
        assert!(matches!(
            VaultCondition::of(&refused),
            Some(VaultCondition::NotDownloaded { .. })
        ));
        assert!(fs.writes().is_empty());
        let batch = fs.read_many(&["a.md".to_string()]).unwrap();
        assert!(VaultCondition::of(batch[0].contents.as_ref().unwrap_err()).is_some());

        // Downloaded again, it reads and writes as before; a stale file is
        // readable, and current once written.
        fs.set_download("a.md", Download::Stale);
        assert_eq!(fs.read("a.md").unwrap(), "on the Mac");
        fs.write_atomic("a.md", "here").unwrap();
        assert_eq!(fs.stat("a.md").unwrap().unwrap().download, Download::Local);
    }

    #[test]
    fn other_apps_change_files_without_entering_the_write_log() {
        let fs = MemoryFileSystem::new();
        fs.write_atomic("a.md", "one").unwrap();
        let before = fs.stat("a.md").unwrap().unwrap();
        fs.clear_writes();
        fs.write_externally("a.md", "two").unwrap();
        let after = fs.stat("a.md").unwrap().unwrap();
        assert!(after.modified > before.modified, "a strictly later date");
        assert_eq!(fs.read("a.md").unwrap(), "two");
        assert!(fs.set_conflicts("a.md", true));
        assert!(fs.stat("a.md").unwrap().unwrap().has_conflicts);
        assert!(!fs.set_conflicts("none.md", true));
        fs.write_externally("N/new.md", "new").unwrap();
        fs.rename_externally("N", "M").unwrap();
        assert_eq!(fs.read("M/new.md").unwrap(), "new");
        let taken = fs.take_externally("M").unwrap();
        assert_eq!(taken.get("M/new.md").map(String::as_str), Some("new"));
        assert_eq!(fs.kind("M").unwrap(), None);
        assert!(fs.take_externally("M").is_err());
        assert!(fs.write_externally("a.md/x", "under a file").is_err());
        fs.create_dir_all("D").unwrap();
        assert!(fs.write_externally("D", "a folder").is_err());
        fs.clear_writes();
        assert!(fs.writes().is_empty());
        // A placeholder changed elsewhere stays one.
        fs.set_download("a.md", Download::NotDownloaded);
        fs.write_externally("a.md", "three").unwrap();
        assert_eq!(
            fs.stat("a.md").unwrap().unwrap().download,
            Download::NotDownloaded
        );
        assert!(fs.writes().is_empty());
    }

    #[test]
    fn fingerprints_and_conditions_have_stable_forms() {
        // The SHA-256 of "abc": what CryptoKit computes on the Swift side.
        let fp = Fingerprint::of(b"abc");
        assert_eq!(
            fp.as_str(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(Fingerprint::from_hex(fp.to_string()), fp);
        assert_eq!(fp.clone().into_string().len(), 64);
        for state in [
            Download::Local,
            Download::Stale,
            Download::NotDownloaded,
            Download::NotUbiquitous,
        ] {
            assert_eq!(Download::parse(state.as_str()), state);
        }
        assert_eq!(Download::parse("?"), Download::NotUbiquitous);
        let changed = VaultCondition::Changed {
            path: "a.md".into(),
        };
        assert_eq!(changed.path(), "a.md");
        assert!(changed.to_string().contains("changed elsewhere"));
        let ghost = VaultCondition::NotDownloaded {
            path: "b.md".into(),
        };
        assert!(ghost.to_string().contains("not downloaded"));
        let io: io::Error = ghost.clone().into();
        assert_eq!(VaultCondition::of(&io), Some(&ghost));
        assert_eq!(VaultCondition::of(&io::Error::other("plain")), None);
        assert_eq!(
            VaultCondition::of(&io::Error::from(io::ErrorKind::NotFound)),
            None
        );
    }

    #[test]
    fn the_memory_filesystem_keeps_the_contract() {
        let fs = MemoryFileSystem::new();
        exercise(&fs);
        exercise_widened(&fs);
        assert_eq!(fs.trash().len(), 1);
        assert_eq!(fs.trash()[0].0, "Z");
        assert_eq!(
            fs.trash()[0].1.get("Z/A/b.md").map(String::as_str),
            Some("two")
        );
        fs.set_trash_available(false);
        let refused = fs.move_to_trash("c.md").unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::Unsupported);
        assert_eq!(fs.read("c.md").unwrap(), "three", "left where it was");
        assert!(fs.remove_empty_dir("missing").is_err());
        assert!(fs.writes().contains(&"Z/A".to_string()));
        assert!(fs.files().contains_key("c.md"));
        fs.clear_writes();
        assert!(fs.writes().is_empty());
        assert!(fs.rename("E", "E/F/G").is_err());
        assert!(fs.read("E").is_err());
        assert!(fs.write_atomic("E", "x").is_err());
        assert!(fs.create_dir_all("c.md").is_err());
    }

    #[test]
    fn the_std_filesystem_keeps_the_contract() {
        let root = std::env::temp_dir().join(format!("pinkha-vault-fs-{}", Uuid::new_v4()));
        let trash = std::env::temp_dir().join(format!("pinkha-vault-trash-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let fs = StdFileSystem::with_trash_folder(&root, &trash);
        assert_eq!(fs.root(), root.as_path());
        assert_eq!(fs.trash(), &TrashTarget::Folder(trash.clone()));
        exercise(&fs);
        exercise_widened(&fs);
        assert_eq!(
            std::fs::read_to_string(trash.join("Z/A/b.md")).unwrap(),
            "two"
        );
        // A second item of the same name does not replace the first.
        fs.write_atomic("Z", "a file this time").unwrap();
        let second = fs.move_to_trash("Z").unwrap();
        assert_ne!(
            second.location,
            Some(trash.join("Z").to_string_lossy().into())
        );
        assert!(trash.join("Z/A/b.md").exists());
        let _ = std::fs::remove_dir_all(&trash);
        // No temp file is left behind by an atomic write.
        let leftovers: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains("pinkha-tmp"))
            .collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_trash_tool_says_where_the_item_went() {
        assert_eq!(
            trashed_location("# Moved \"/v/a.md\" to \"/Users/x/.Trash/a.md\"\n").as_deref(),
            Some("/Users/x/.Trash/a.md")
        );
        assert_eq!(trashed_location("nothing"), None);
        assert_eq!(StdFileSystem::new("/v").trash(), &TrashTarget::System);
    }

    /// Without a system trash (anywhere but macOS 15+, for now) nothing
    /// moves: the item stays in the vault.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn without_a_system_trash_nothing_moves() {
        let root = std::env::temp_dir().join(format!("pinkha-vault-fs-{}", Uuid::new_v4()));
        let fs = StdFileSystem::new(&root);
        fs.write_atomic("a.md", "x").unwrap();
        let refused = fs.move_to_trash("a.md").unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::Unsupported);
        assert_eq!(fs.read("a.md").unwrap(), "x");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The real Trash, on the developer's Mac: run by hand, it leaves one
    /// small file in the user's Trash.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "writes to the user's real Trash"]
    fn the_system_trash_receives_the_item() {
        let root = std::env::temp_dir().join(format!("pinkha-vault-fs-{}", Uuid::new_v4()));
        let fs = StdFileSystem::new(&root);
        fs.write_atomic("pinkha-trash-probe.md", "x").unwrap();
        let outcome = fs.move_to_trash("pinkha-trash-probe.md").unwrap();
        assert!(outcome.location.is_some_and(|l| l.contains(".Trash")));
        assert_eq!(fs.kind("pinkha-trash-probe.md").unwrap(), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn paths_cannot_leave_the_vault() {
        let fs = StdFileSystem::new(std::env::temp_dir());
        assert!(fs.read("../etc/passwd").is_err());
        assert!(fs.write_atomic("/abs.md", "x").is_err());
    }
}
