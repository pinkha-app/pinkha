//! The filesystem port of the vault store.
//!
//! Every path is **relative to the vault**, `/`-separated, without a leading
//! slash; `""` is the vault itself. The store never sees an absolute path,
//! so phase 2 can put `NSFileCoordinator` (and a security-scoped bookmark)
//! behind [`StdFileSystem`] without touching anything above this trait.
//!
//! The contract the store relies on:
//!
//! - [`VaultFileSystem::write_atomic`] replaces a file in one step (a temp
//!   file in the same folder, then a rename): a reader sees the old text or
//!   the new one, never half of each;
//! - [`VaultFileSystem::rename`] moves a file or a folder and **refuses** to
//!   replace anything — a move can never overwrite a note;
//! - **nothing here deletes a user file**. A purge hands the item to the
//!   system trash ([`VaultFileSystem::move_to_trash`]: the Finder Trash, or
//!   iCloud Drive's « Recently Deleted »), where the user can still take it
//!   back. When that is impossible the item stays in `.trash/` and the
//!   purge fails (decision of Gloire, 2026-12-16). The one removal left,
//!   [`VaultFileSystem::remove_empty_dir`], refuses any folder that holds
//!   something.

use std::collections::BTreeMap;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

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

/// The files of a vault, behind a port.
pub trait VaultFileSystem: Send + Sync {
    /// The text of a file.
    fn read(&self, path: &str) -> io::Result<String>;

    /// Replaces (or creates) a file in one step; creates missing folders.
    fn write_atomic(&self, path: &str, contents: &str) -> io::Result<()>;

    fn create_dir_all(&self, path: &str) -> io::Result<()>;

    /// The items of a folder, in no particular order.
    fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>>;

    /// What `path` names, `None` when nothing is there.
    fn kind(&self, path: &str) -> io::Result<Option<EntryKind>>;

    /// When the item was last modified, `None` when nothing is there.
    fn modified(&self, path: &str) -> io::Result<Option<SystemTime>>;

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

impl VaultFileSystem for StdFileSystem {
    fn read(&self, path: &str) -> io::Result<String> {
        std::fs::read_to_string(self.resolve(path)?)
    }

    fn write_atomic(&self, path: &str, contents: &str) -> io::Result<()> {
        use std::io::Write;
        let target = self.resolve(path)?;
        let parent = target
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent folder"))?;
        std::fs::create_dir_all(parent)?;
        let name = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // A hidden name in the same folder: same volume, so the rename is atomic.
        let temp = parent.join(format!(".{name}.pinkha-tmp-{}", Uuid::new_v4().simple()));
        let written = (|| {
            let mut file = std::fs::File::create(&temp)?;
            file.write_all(contents.as_bytes())?;
            file.sync_all()?;
            std::fs::rename(&temp, &target)
        })();
        if written.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        written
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

    fn kind(&self, path: &str) -> io::Result<Option<EntryKind>> {
        match std::fs::symlink_metadata(self.resolve(path)?) {
            Ok(meta) if meta.is_dir() => Ok(Some(EntryKind::Dir)),
            Ok(meta) if meta.is_file() => Ok(Some(EntryKind::File)),
            Ok(_) => Ok(None),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn modified(&self, path: &str) -> io::Result<Option<SystemTime>> {
        match std::fs::metadata(self.resolve(path)?) {
            Ok(meta) => meta.modified().map(Some),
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
    File { text: String, modified: SystemTime },
    Dir { modified: SystemTime },
}

/// A vault in memory, for tests: the same contract as [`StdFileSystem`],
/// with a log of every write so a test can prove that reading wrote nothing.
#[derive(Debug, Default)]
pub struct MemoryFileSystem {
    nodes: Mutex<BTreeMap<String, MemoryNode>>,
    writes: Mutex<Vec<String>>,
    /// What went to the trash: original path, and its files by path.
    trashed: Mutex<Vec<(String, BTreeMap<String, String>)>>,
    trash_refused: std::sync::atomic::AtomicBool,
}

impl MemoryFileSystem {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every path written, renamed to or removed, in order.
    pub fn writes(&self) -> Vec<String> {
        self.writes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Everything handed to the trash, in order: its vault path, and the
    /// text of every file it held (by vault path).
    pub fn trash(&self) -> Vec<(String, BTreeMap<String, String>)> {
        self.trashed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Makes the trash unavailable (`false`), as on a platform without one.
    pub fn set_trash_available(&self, available: bool) {
        self.trash_refused
            .store(!available, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn clear_writes(&self) {
        self.writes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    /// Every file, path → text, sorted by path.
    pub fn files(&self) -> BTreeMap<String, String> {
        self.nodes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter_map(|(path, node)| match node {
                MemoryNode::File { text, .. } => Some((path.clone(), text.clone())),
                MemoryNode::Dir { .. } => None,
            })
            .collect()
    }

    fn log(&self, path: &str) {
        self.writes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(path.to_string());
    }

    fn ensure_parents(nodes: &mut BTreeMap<String, MemoryNode>, path: &str) -> io::Result<()> {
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
                    nodes.insert(
                        prefix.clone(),
                        MemoryNode::Dir {
                            modified: SystemTime::now(),
                        },
                    );
                }
            }
        }
        Ok(())
    }

    fn not_found(path: &str) -> io::Error {
        io::Error::new(io::ErrorKind::NotFound, format!("`{path}` does not exist"))
    }

    fn is_under(path: &str, dir: &str) -> bool {
        dir.is_empty() || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
    }
}

impl VaultFileSystem for MemoryFileSystem {
    fn read(&self, path: &str) -> io::Result<String> {
        match self
            .nodes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
        {
            Some(MemoryNode::File { text, .. }) => Ok(text.clone()),
            Some(MemoryNode::Dir { .. }) => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("`{path}` is a folder"),
            )),
            None => Err(Self::not_found(path)),
        }
    }

    fn write_atomic(&self, path: &str, contents: &str) -> io::Result<()> {
        let mut nodes = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(nodes.get(path), Some(MemoryNode::Dir { .. })) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("`{path}` is a folder"),
            ));
        }
        Self::ensure_parents(&mut nodes, path)?;
        nodes.insert(
            path.to_string(),
            MemoryNode::File {
                text: contents.to_string(),
                modified: SystemTime::now(),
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
        let mut nodes = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
        Self::ensure_parents(&mut nodes, path)?;
        match nodes.get(path) {
            Some(MemoryNode::Dir { .. }) => Ok(()),
            Some(MemoryNode::File { .. }) => Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("`{path}` is a file"),
            )),
            None => {
                nodes.insert(
                    path.to_string(),
                    MemoryNode::Dir {
                        modified: SystemTime::now(),
                    },
                );
                Ok(())
            }
        }
    }

    fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
        let nodes = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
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
                    kind: match node {
                        MemoryNode::File { .. } => EntryKind::File,
                        MemoryNode::Dir { .. } => EntryKind::Dir,
                    },
                })
            })
            .collect())
    }

    fn kind(&self, path: &str) -> io::Result<Option<EntryKind>> {
        if path.is_empty() {
            return Ok(Some(EntryKind::Dir));
        }
        Ok(self
            .nodes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
            .map(|node| match node {
                MemoryNode::File { .. } => EntryKind::File,
                MemoryNode::Dir { .. } => EntryKind::Dir,
            }))
    }

    fn modified(&self, path: &str) -> io::Result<Option<SystemTime>> {
        Ok(self
            .nodes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
            .map(|node| match node {
                MemoryNode::File { modified, .. } | MemoryNode::Dir { modified } => *modified,
            }))
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let mut nodes = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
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
        Self::ensure_parents(&mut nodes, to)?;
        let moved: Vec<String> = nodes
            .keys()
            .filter(|p| p.as_str() == from || Self::is_under(p, from))
            .cloned()
            .collect();
        for path in moved {
            if let Some(node) = nodes.remove(&path) {
                let new_path = format!("{to}{}", &path[from.len()..]);
                nodes.insert(new_path, node);
            }
        }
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
        let mut nodes = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
        if !nodes.contains_key(path) {
            return Err(Self::not_found(path));
        }
        let moved: Vec<String> = nodes
            .keys()
            .filter(|p| p.as_str() == path || Self::is_under(p, path))
            .cloned()
            .collect();
        let mut files = BTreeMap::new();
        for p in moved {
            if let Some(MemoryNode::File { text, .. }) = nodes.remove(&p) {
                files.insert(p, text);
            }
        }
        drop(nodes);
        self.trashed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((path.to_string(), files));
        self.log(path);
        Ok(TrashOutcome {
            location: Some(format!("Trash/{path}")),
        })
    }

    fn remove_empty_dir(&self, path: &str) -> io::Result<()> {
        let mut nodes = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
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

    #[test]
    fn the_memory_filesystem_keeps_the_contract() {
        let fs = MemoryFileSystem::new();
        exercise(&fs);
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
