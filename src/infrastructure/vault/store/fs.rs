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
//! - [`VaultFileSystem::remove_permanently`] is the only way to delete, and
//!   the store calls it from a purge and nowhere else.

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

    /// Deletes a file or a whole folder for good. Purge only.
    fn remove_permanently(&self, path: &str) -> io::Result<()>;
}

// ---------------------------------------------------------------------------
// std::fs
// ---------------------------------------------------------------------------

/// A vault on a real disk.
pub struct StdFileSystem {
    root: PathBuf,
}

impl StdFileSystem {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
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

    fn remove_permanently(&self, path: &str) -> io::Result<()> {
        let target = self.resolve(path)?;
        if path.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the vault itself is never deleted",
            ));
        }
        match std::fs::symlink_metadata(&target) {
            Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(target),
            Ok(_) => std::fs::remove_file(target),
            Err(e) => Err(e),
        }
    }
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

    fn remove_permanently(&self, path: &str) -> io::Result<()> {
        if path.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the vault itself is never deleted",
            ));
        }
        let mut nodes = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
        if !nodes.contains_key(path) {
            return Err(Self::not_found(path));
        }
        nodes.retain(|p, _| p != path && !Self::is_under(p, path));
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
        fs.remove_permanently("Z").unwrap();
        assert_eq!(fs.kind("Z/A/b.md").unwrap(), None);
        assert!(fs.remove_permanently("").is_err());
        assert!(fs.read("Z/A/b.md").is_err());
        assert!(fs.list("missing").is_err());
    }

    #[test]
    fn the_memory_filesystem_keeps_the_contract() {
        let fs = MemoryFileSystem::new();
        exercise(&fs);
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
        std::fs::create_dir_all(&root).unwrap();
        let fs = StdFileSystem::new(&root);
        assert_eq!(fs.root(), root.as_path());
        exercise(&fs);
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
    fn paths_cannot_leave_the_vault() {
        let fs = StdFileSystem::new(std::env::temp_dir());
        assert!(fs.read("../etc/passwd").is_err());
        assert!(fs.write_atomic("/abs.md", "x").is_err());
    }
}
