//! The vault's files across the FFI (PHASE-2-VAULT-APP § 1).
//!
//! ```text
//!  MarkdownVaultStore ─► VaultFileSystem (Rust port: &str, io::Result)
//!                              │
//!                    ForeignFileSystem (this adapter)
//!                              │  UniFFI foreign trait `VaultFiles`
//!                              ▼
//!                    CoordinatedVaultFiles (Swift: NSFileCoordinator…)
//! ```
//!
//! The port does not become the UniFFI trait: a foreign trait takes every
//! argument by value and throws an FFI error, and the store's port keeps
//! `&str` and `io::Result` so that `infrastructure/` never knows UniFFI.
//! Errors cross three times, each at its own border:
//!
//! ```text
//! NSError ─► VaultIoError ─► io::Error (+ VaultCondition) ─► PinkhaError
//! ```
//!
//! Calls run on the Rust thread that makes them, synchronously: the host
//! implementation must never wait on its main thread, nor call back into
//! `PinkhaApi` (§ 1.5).

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::infrastructure::vault::store::fs::TrashOutcome;
use crate::infrastructure::vault::store::paths;
use crate::infrastructure::vault::store::{
    DirEntry, Download, EntryKind, FileStat, Fingerprint, ReadOutcome, VaultCondition,
    VaultFileSystem, WalkEntry,
};

// ── The FFI types (declared in `pinkha.udl`) ────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultEntryKind {
    File,
    Dir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultDownload {
    Local,
    Stale,
    NotDownloaded,
    NotUbiquitous,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultStat {
    pub kind: VaultEntryKind,
    pub modified_ms: Option<i64>,
    pub size: Option<u64>,
    pub download: VaultDownload,
    pub has_conflicts: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultWalkEntry {
    pub path: String,
    pub stat: VaultStat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultRead {
    pub path: String,
    pub contents: Option<Vec<u8>>,
    pub failure: Option<VaultIoError>,
}

/// What the host's file operations answer, besides success.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultIoError {
    NotFound { path: String },
    AlreadyExists { path: String },
    PermissionDenied { path: String, detail: String },
    NotDownloaded { path: String },
    Changed { path: String },
    Unsupported { detail: String },
    Cancelled { detail: String },
    Other { detail: String },
}

impl std::fmt::Display for VaultIoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound { path } => write!(f, "`{path}` does not exist"),
            Self::AlreadyExists { path } => write!(f, "`{path}` already exists"),
            Self::PermissionDenied { path, detail } => {
                write!(f, "no permission for `{path}`: {detail}")
            }
            Self::NotDownloaded { path } => write!(f, "`{path}` is not downloaded yet"),
            Self::Changed { path } => write!(f, "`{path}` changed elsewhere"),
            Self::Unsupported { detail } => write!(f, "unsupported: {detail}"),
            Self::Cancelled { detail } => write!(f, "cancelled: {detail}"),
            Self::Other { detail } => f.write_str(detail),
        }
    }
}

impl std::error::Error for VaultIoError {}

/// A host error that is not a `VaultIoError` (an Objective-C exception, a
/// stray `throw`): without this, UniFFI panics (§ 1.4).
impl From<uniffi::UnexpectedUniFFICallbackError> for VaultIoError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Other {
            detail: format!("unexpected host error: {}", error.reason),
        }
    }
}

/// The files of one vault, implemented by the host. See `pinkha.udl`.
#[uniffi::trait_interface]
pub trait VaultFiles: Send + Sync + std::fmt::Debug {
    fn read(&self, path: String) -> Result<Vec<u8>, VaultIoError>;
    fn read_many(&self, paths: Vec<String>) -> Result<Vec<VaultRead>, VaultIoError>;
    fn write_atomic(
        &self,
        path: String,
        contents: Vec<u8>,
        expected_fingerprint: Option<String>,
    ) -> Result<(), VaultIoError>;
    fn copy_in(&self, source: String, path: String) -> Result<(), VaultIoError>;
    fn copy_out(&self, path: String, destination: String) -> Result<(), VaultIoError>;
    fn create_dir_all(&self, path: String) -> Result<(), VaultIoError>;
    fn list(&self, dir: String) -> Result<Vec<VaultWalkEntry>, VaultIoError>;
    fn walk(&self, dir: String) -> Result<Vec<VaultWalkEntry>, VaultIoError>;
    fn stat(&self, path: String) -> Result<Option<VaultStat>, VaultIoError>;
    fn rename(&self, from: String, to: String) -> Result<(), VaultIoError>;
    fn move_to_trash(&self, path: String) -> Result<Option<String>, VaultIoError>;
    fn remove_empty_dir(&self, path: String) -> Result<(), VaultIoError>;
}

// ── Conversions ─────────────────────────────────────────────────────────────

impl From<VaultIoError> for io::Error {
    /// The table of § 1.4: the store relies on `AlreadyExists` (a move
    /// never replaces), `Unsupported` (no trash: the item stays) and
    /// `Interrupted` (retried); `NotDownloaded` and `Changed` become the
    /// typed [`VaultCondition`] it recognises.
    fn from(error: VaultIoError) -> Self {
        let kind = match &error {
            VaultIoError::NotDownloaded { path } => {
                return VaultCondition::NotDownloaded { path: path.clone() }.into();
            }
            VaultIoError::Changed { path } => {
                return VaultCondition::Changed { path: path.clone() }.into();
            }
            VaultIoError::NotFound { .. } => io::ErrorKind::NotFound,
            VaultIoError::AlreadyExists { .. } => io::ErrorKind::AlreadyExists,
            VaultIoError::PermissionDenied { .. } => io::ErrorKind::PermissionDenied,
            VaultIoError::Unsupported { .. } => io::ErrorKind::Unsupported,
            VaultIoError::Cancelled { .. } => io::ErrorKind::Interrupted,
            VaultIoError::Other { .. } => io::ErrorKind::Other,
        };
        io::Error::new(kind, error.to_string())
    }
}

impl VaultIoError {
    /// The other way, for an implementation written in Rust (tests, tools):
    /// what the host would have thrown for this `io::Error` on `path`.
    pub fn from_io(error: &io::Error, path: &str) -> Self {
        match VaultCondition::of(error) {
            Some(VaultCondition::NotDownloaded { path }) => {
                return Self::NotDownloaded { path: path.clone() };
            }
            Some(VaultCondition::Changed { path }) => {
                return Self::Changed { path: path.clone() };
            }
            None => {}
        }
        let path = path.to_string();
        match error.kind() {
            io::ErrorKind::NotFound => Self::NotFound { path },
            io::ErrorKind::AlreadyExists => Self::AlreadyExists { path },
            io::ErrorKind::PermissionDenied => Self::PermissionDenied {
                path,
                detail: error.to_string(),
            },
            io::ErrorKind::Unsupported => Self::Unsupported {
                detail: error.to_string(),
            },
            io::ErrorKind::Interrupted => Self::Cancelled {
                detail: error.to_string(),
            },
            _ => Self::Other {
                detail: error.to_string(),
            },
        }
    }
}

impl From<EntryKind> for VaultEntryKind {
    fn from(kind: EntryKind) -> Self {
        match kind {
            EntryKind::File => Self::File,
            EntryKind::Dir => Self::Dir,
        }
    }
}

impl From<VaultEntryKind> for EntryKind {
    fn from(kind: VaultEntryKind) -> Self {
        match kind {
            VaultEntryKind::File => Self::File,
            VaultEntryKind::Dir => Self::Dir,
        }
    }
}

impl From<Download> for VaultDownload {
    fn from(state: Download) -> Self {
        match state {
            Download::Local => Self::Local,
            Download::Stale => Self::Stale,
            Download::NotDownloaded => Self::NotDownloaded,
            Download::NotUbiquitous => Self::NotUbiquitous,
        }
    }
}

impl From<VaultDownload> for Download {
    fn from(state: VaultDownload) -> Self {
        match state {
            VaultDownload::Local => Self::Local,
            VaultDownload::Stale => Self::Stale,
            VaultDownload::NotDownloaded => Self::NotDownloaded,
            VaultDownload::NotUbiquitous => Self::NotUbiquitous,
        }
    }
}

fn to_millis(time: Option<SystemTime>) -> Option<i64> {
    let since = time?.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

fn from_millis(ms: Option<i64>) -> Option<SystemTime> {
    let ms = u64::try_from(ms?).ok()?;
    Some(UNIX_EPOCH + Duration::from_millis(ms))
}

impl From<&FileStat> for VaultStat {
    fn from(stat: &FileStat) -> Self {
        Self {
            kind: stat.kind.into(),
            modified_ms: to_millis(stat.modified),
            size: stat.size,
            download: stat.download.into(),
            has_conflicts: stat.has_conflicts,
        }
    }
}

impl From<VaultStat> for FileStat {
    fn from(stat: VaultStat) -> Self {
        Self {
            kind: stat.kind.into(),
            modified: from_millis(stat.modified_ms),
            size: stat.size,
            download: stat.download.into(),
            has_conflicts: stat.has_conflicts,
        }
    }
}

// ── The adapter: the host's files behind the store's port ───────────────────

/// [`VaultFileSystem`] on the host's [`VaultFiles`].
#[derive(Debug)]
pub struct ForeignFileSystem {
    files: Arc<dyn VaultFiles>,
}

impl ForeignFileSystem {
    pub fn new(files: Arc<dyn VaultFiles>) -> Self {
        Self { files }
    }
}

impl VaultFileSystem for ForeignFileSystem {
    fn read_bytes(&self, path: &str) -> io::Result<Vec<u8>> {
        Ok(self.files.read(path.to_string())?)
    }

    fn read_many(&self, paths: &[String]) -> io::Result<Vec<ReadOutcome>> {
        Ok(self
            .files
            .read_many(paths.to_vec())?
            .into_iter()
            .map(|read| ReadOutcome {
                contents: match (read.contents, read.failure) {
                    (Some(bytes), _) => Ok(bytes),
                    (None, Some(failure)) => Err(failure.into()),
                    (None, None) => Err(io::Error::other(format!(
                        "`{}`: the host gave neither bytes nor a failure",
                        read.path
                    ))),
                },
                path: paths::composed(&read.path),
            })
            .collect())
    }

    fn write_atomic_if(
        &self,
        path: &str,
        contents: &[u8],
        expected: Option<&Fingerprint>,
    ) -> io::Result<()> {
        Ok(self.files.write_atomic(
            path.to_string(),
            contents.to_vec(),
            expected.map(|f| f.as_str().to_string()),
        )?)
    }

    fn copy_in(&self, source: &Path, path: &str) -> io::Result<()> {
        let source = source.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
        Ok(self.files.copy_in(source.to_string(), path.to_string())?)
    }

    fn copy_out(&self, path: &str, destination: &Path) -> io::Result<()> {
        let destination = destination.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
        Ok(self
            .files
            .copy_out(path.to_string(), destination.to_string())?)
    }

    fn create_dir_all(&self, path: &str) -> io::Result<()> {
        Ok(self.files.create_dir_all(path.to_string())?)
    }

    fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
        Ok(self
            .files
            .list(dir.to_string())?
            .into_iter()
            .map(|entry| DirEntry {
                name: paths::composed(paths::file_name(&entry.path)),
                kind: entry.stat.kind.into(),
            })
            .collect())
    }

    fn stat(&self, path: &str) -> io::Result<Option<FileStat>> {
        Ok(self.files.stat(path.to_string())?.map(FileStat::from))
    }

    fn walk(&self, dir: &str) -> io::Result<Vec<WalkEntry>> {
        Ok(self
            .files
            .walk(dir.to_string())?
            .into_iter()
            .map(|entry| WalkEntry {
                path: paths::composed(&entry.path),
                stat: entry.stat.into(),
            })
            .collect())
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        Ok(self.files.rename(from.to_string(), to.to_string())?)
    }

    fn move_to_trash(&self, path: &str) -> io::Result<TrashOutcome> {
        Ok(TrashOutcome {
            location: self.files.move_to_trash(path.to_string())?,
        })
    }

    fn remove_empty_dir(&self, path: &str) -> io::Result<()> {
        Ok(self.files.remove_empty_dir(path.to_string())?)
    }
}

// ── The other way: a Rust filesystem as `VaultFiles` ────────────────────────

/// Any [`VaultFileSystem`] as a [`VaultFiles`]: what `WithForeign` allows,
/// for tests and tools that open a vault through the FFI without a host.
#[derive(Debug)]
pub struct LocalVaultFiles<F> {
    inner: F,
}

impl<F: VaultFileSystem + std::fmt::Debug> LocalVaultFiles<F> {
    pub fn new(inner: F) -> Self {
        Self { inner }
    }

    pub fn inner(&self) -> &F {
        &self.inner
    }
}

fn walked(entries: Vec<WalkEntry>) -> Vec<VaultWalkEntry> {
    entries
        .into_iter()
        .map(|e| VaultWalkEntry {
            stat: (&e.stat).into(),
            path: e.path,
        })
        .collect()
}

impl<F: VaultFileSystem + std::fmt::Debug> VaultFiles for LocalVaultFiles<F> {
    fn read(&self, path: String) -> Result<Vec<u8>, VaultIoError> {
        self.inner
            .read_bytes(&path)
            .map_err(|e| VaultIoError::from_io(&e, &path))
    }

    fn read_many(&self, paths: Vec<String>) -> Result<Vec<VaultRead>, VaultIoError> {
        let outcomes = self
            .inner
            .read_many(&paths)
            .map_err(|e| VaultIoError::from_io(&e, ""))?;
        Ok(outcomes
            .into_iter()
            .map(|outcome| match outcome.contents {
                Ok(bytes) => VaultRead {
                    path: outcome.path,
                    contents: Some(bytes),
                    failure: None,
                },
                Err(e) => VaultRead {
                    failure: Some(VaultIoError::from_io(&e, &outcome.path)),
                    path: outcome.path,
                    contents: None,
                },
            })
            .collect())
    }

    fn write_atomic(
        &self,
        path: String,
        contents: Vec<u8>,
        expected_fingerprint: Option<String>,
    ) -> Result<(), VaultIoError> {
        let expected = expected_fingerprint.map(Fingerprint::from_hex);
        self.inner
            .write_atomic_if(&path, &contents, expected.as_ref())
            .map_err(|e| VaultIoError::from_io(&e, &path))
    }

    fn copy_in(&self, source: String, path: String) -> Result<(), VaultIoError> {
        self.inner
            .copy_in(Path::new(&source), &path)
            .map_err(|e| VaultIoError::from_io(&e, &path))
    }

    fn copy_out(&self, path: String, destination: String) -> Result<(), VaultIoError> {
        self.inner
            .copy_out(&path, Path::new(&destination))
            .map_err(|e| VaultIoError::from_io(&e, &path))
    }

    fn create_dir_all(&self, path: String) -> Result<(), VaultIoError> {
        self.inner
            .create_dir_all(&path)
            .map_err(|e| VaultIoError::from_io(&e, &path))
    }

    fn list(&self, dir: String) -> Result<Vec<VaultWalkEntry>, VaultIoError> {
        let mut out = Vec::new();
        for entry in self
            .inner
            .list(&dir)
            .map_err(|e| VaultIoError::from_io(&e, &dir))?
        {
            let path = paths::join(&dir, &entry.name);
            if let Some(stat) = self
                .inner
                .stat(&path)
                .map_err(|e| VaultIoError::from_io(&e, &path))?
            {
                out.push(WalkEntry { path, stat });
            }
        }
        Ok(walked(out))
    }

    fn walk(&self, dir: String) -> Result<Vec<VaultWalkEntry>, VaultIoError> {
        self.inner
            .walk(&dir)
            .map(walked)
            .map_err(|e| VaultIoError::from_io(&e, &dir))
    }

    fn stat(&self, path: String) -> Result<Option<VaultStat>, VaultIoError> {
        self.inner
            .stat(&path)
            .map(|s| s.as_ref().map(VaultStat::from))
            .map_err(|e| VaultIoError::from_io(&e, &path))
    }

    fn rename(&self, from: String, to: String) -> Result<(), VaultIoError> {
        self.inner
            .rename(&from, &to)
            .map_err(|e| VaultIoError::from_io(&e, &to))
    }

    fn move_to_trash(&self, path: String) -> Result<Option<String>, VaultIoError> {
        self.inner
            .move_to_trash(&path)
            .map(|outcome| outcome.location)
            .map_err(|e| VaultIoError::from_io(&e, &path))
    }

    fn remove_empty_dir(&self, path: String) -> Result<(), VaultIoError> {
        self.inner
            .remove_empty_dir(&path)
            .map_err(|e| VaultIoError::from_io(&e, &path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::vault::store::MemoryFileSystem;

    #[test]
    fn every_host_error_reaches_the_store_as_the_table_says() {
        let cases = [
            (
                VaultIoError::NotFound { path: "a".into() },
                io::ErrorKind::NotFound,
            ),
            (
                VaultIoError::AlreadyExists { path: "a".into() },
                io::ErrorKind::AlreadyExists,
            ),
            (
                VaultIoError::PermissionDenied {
                    path: "a".into(),
                    detail: "revoked".into(),
                },
                io::ErrorKind::PermissionDenied,
            ),
            (
                VaultIoError::Unsupported {
                    detail: "no trash".into(),
                },
                io::ErrorKind::Unsupported,
            ),
            (
                VaultIoError::Cancelled {
                    detail: "suspended".into(),
                },
                io::ErrorKind::Interrupted,
            ),
            (
                VaultIoError::Other {
                    detail: "disk".into(),
                },
                io::ErrorKind::Other,
            ),
        ];
        for (error, kind) in cases {
            let io: io::Error = error.clone().into();
            assert_eq!(io.kind(), kind, "{error}");
            assert_eq!(VaultCondition::of(&io), None);
            // And back, as a Rust implementation would throw it.
            // And back, as a Rust implementation would throw it: same kind.
            let back: io::Error = VaultIoError::from_io(&io, "a").into();
            assert_eq!(back.kind(), kind);
        }
        let ghost: io::Error = VaultIoError::NotDownloaded { path: "g".into() }.into();
        assert_eq!(
            VaultCondition::of(&ghost),
            Some(&VaultCondition::NotDownloaded { path: "g".into() })
        );
        assert_eq!(
            VaultIoError::from_io(&ghost, "x"),
            VaultIoError::NotDownloaded { path: "g".into() }
        );
        let changed: io::Error = VaultIoError::Changed { path: "c".into() }.into();
        assert_eq!(
            VaultIoError::from_io(&changed, "x"),
            VaultIoError::Changed { path: "c".into() }
        );
        // A cancelled coordination is retried by the store's backoff.
        let cancelled: io::Error = VaultIoError::Cancelled { detail: "x".into() }.into();
        assert!(crate::application::resilience::is_transient(
            &crate::application::error::PinkhaError::Io(cancelled)
        ));
        assert_eq!(
            VaultIoError::from_io(&io::Error::from(io::ErrorKind::NotFound), "p"),
            VaultIoError::NotFound { path: "p".into() }
        );
    }

    #[test]
    fn an_unexpected_host_error_is_an_error_not_a_panic() {
        let error: VaultIoError = uniffi::UnexpectedUniFFICallbackError::new("NSException").into();
        assert!(matches!(&error, VaultIoError::Other { detail } if detail.contains("NSException")));
    }

    #[test]
    fn stats_and_kinds_cross_both_ways() {
        let stat = FileStat {
            kind: EntryKind::File,
            modified: Some(UNIX_EPOCH + Duration::from_millis(1_797_000_000_123)),
            size: Some(42),
            download: Download::NotDownloaded,
            has_conflicts: true,
        };
        let ffi = VaultStat::from(&stat);
        assert_eq!(ffi.modified_ms, Some(1_797_000_000_123));
        assert_eq!(FileStat::from(ffi), stat);
        for state in [
            Download::Local,
            Download::Stale,
            Download::NotDownloaded,
            Download::NotUbiquitous,
        ] {
            assert_eq!(Download::from(VaultDownload::from(state)), state);
        }
        assert_eq!(from_millis(Some(-5)), None);
        assert_eq!(to_millis(None), None);
    }

    #[test]
    fn a_host_that_gives_neither_bytes_nor_a_failure_is_a_failure() {
        #[derive(Debug)]
        struct Mute;
        impl VaultFiles for Mute {
            fn read(&self, path: String) -> Result<Vec<u8>, VaultIoError> {
                Err(VaultIoError::NotFound { path })
            }
            fn read_many(&self, paths: Vec<String>) -> Result<Vec<VaultRead>, VaultIoError> {
                Ok(paths
                    .into_iter()
                    .map(|path| VaultRead {
                        path,
                        contents: None,
                        failure: None,
                    })
                    .collect())
            }
            fn write_atomic(
                &self,
                _: String,
                _: Vec<u8>,
                _: Option<String>,
            ) -> Result<(), VaultIoError> {
                Ok(())
            }
            fn copy_in(&self, _: String, _: String) -> Result<(), VaultIoError> {
                Ok(())
            }
            fn copy_out(&self, _: String, _: String) -> Result<(), VaultIoError> {
                Ok(())
            }
            fn create_dir_all(&self, _: String) -> Result<(), VaultIoError> {
                Ok(())
            }
            fn list(&self, _: String) -> Result<Vec<VaultWalkEntry>, VaultIoError> {
                Ok(vec![])
            }
            fn walk(&self, _: String) -> Result<Vec<VaultWalkEntry>, VaultIoError> {
                Ok(vec![])
            }
            fn stat(&self, _: String) -> Result<Option<VaultStat>, VaultIoError> {
                Ok(None)
            }
            fn rename(&self, _: String, _: String) -> Result<(), VaultIoError> {
                Ok(())
            }
            fn move_to_trash(&self, _: String) -> Result<Option<String>, VaultIoError> {
                Err(VaultIoError::Unsupported {
                    detail: "none".into(),
                })
            }
            fn remove_empty_dir(&self, _: String) -> Result<(), VaultIoError> {
                Ok(())
            }
        }
        let fs = ForeignFileSystem::new(Arc::new(Mute));
        let read = fs.read_many(&["a.md".to_string()]).expect("call");
        assert!(read[0].contents.is_err());
        assert_eq!(
            fs.move_to_trash("a.md").unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }

    #[test]
    fn a_rust_filesystem_keeps_the_contract_through_the_ffi_types() {
        let memory = MemoryFileSystem::new();
        memory.write_atomic("S/a.md", "a").expect("seed");
        let fs = ForeignFileSystem::new(Arc::new(LocalVaultFiles::new(memory)));
        let mut names: Vec<String> = fs
            .list("")
            .expect("list")
            .into_iter()
            .map(|e| e.name)
            .collect();
        names.sort();
        assert_eq!(names, ["S"]);
        assert_eq!(fs.list("S").expect("list")[0].name, "a.md");
        assert_eq!(fs.walk("").expect("walk").len(), 2);
        assert_eq!(fs.read("S/a.md").expect("read"), "a");
        let stale = Fingerprint::of(b"other");
        let refused = fs
            .write_atomic_if("S/a.md", b"b", Some(&stale))
            .unwrap_err();
        assert!(matches!(
            VaultCondition::of(&refused),
            Some(VaultCondition::Changed { .. })
        ));
        fs.write_atomic_if("S/a.md", b"b", Some(&Fingerprint::of(b"a")))
            .expect("expected bytes");
        fs.create_dir_all("T").expect("dir");
        fs.rename("S/a.md", "T/a.md").expect("move");
        assert_eq!(
            fs.rename("T/a.md", "T").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(fs.stat("T/a.md").expect("stat").is_some());
        assert!(fs.stat("S/a.md").expect("stat").is_none());
        fs.remove_empty_dir("S").expect("empty");
        assert!(
            fs.move_to_trash("T/a.md")
                .expect("trash")
                .location
                .is_some()
        );
        assert_eq!(
            fs.read("T/a.md").unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert!(fs.list("nope").is_err());
        assert!(fs.walk("nope").is_err());
        assert!(fs.remove_empty_dir("nope").is_err());
    }
}
