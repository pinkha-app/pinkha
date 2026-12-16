//! A vault that can only be read.
//!
//! Read-only is enforced at the filesystem port, not only by which tools
//! exist: whatever path a use case takes, a write reaches this adapter and
//! stops here. Without `--allow-writes` the server cannot change, move or
//! trash a single file of the vault.

use std::io;

use pinkha::infrastructure::vault::store::fs::TrashOutcome;
use pinkha::infrastructure::vault::store::{
    DirEntry, EntryKind, FileStat, Fingerprint, ReadOutcome, VaultFileSystem, WalkEntry,
};

/// Forwards every read to `inner` and refuses every write.
#[derive(Debug)]
pub struct ReadOnlyFileSystem<F> {
    inner: F,
}

impl<F> ReadOnlyFileSystem<F> {
    pub fn new(inner: F) -> Self {
        Self { inner }
    }
}

fn refused(path: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("`{path}`: pinkha-mcp is read-only (start it with --allow-writes to write)"),
    )
}

impl<F: VaultFileSystem> VaultFileSystem for ReadOnlyFileSystem<F> {
    fn read_bytes(&self, path: &str) -> io::Result<Vec<u8>> {
        self.inner.read_bytes(path)
    }

    fn read(&self, path: &str) -> io::Result<String> {
        self.inner.read(path)
    }

    fn read_many(&self, paths: &[String]) -> io::Result<Vec<ReadOutcome>> {
        self.inner.read_many(paths)
    }

    fn write_atomic_if(
        &self,
        path: &str,
        _contents: &[u8],
        _expected: Option<&Fingerprint>,
    ) -> io::Result<()> {
        Err(refused(path))
    }

    fn create_dir_all(&self, path: &str) -> io::Result<()> {
        Err(refused(path))
    }

    fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
        self.inner.list(dir)
    }

    fn stat(&self, path: &str) -> io::Result<Option<FileStat>> {
        self.inner.stat(path)
    }

    fn kind(&self, path: &str) -> io::Result<Option<EntryKind>> {
        self.inner.kind(path)
    }

    fn modified(&self, path: &str) -> io::Result<Option<std::time::SystemTime>> {
        self.inner.modified(path)
    }

    fn walk(&self, dir: &str) -> io::Result<Vec<WalkEntry>> {
        self.inner.walk(dir)
    }

    fn rename(&self, from: &str, _to: &str) -> io::Result<()> {
        Err(refused(from))
    }

    fn move_to_trash(&self, path: &str) -> io::Result<TrashOutcome> {
        Err(refused(path))
    }

    fn remove_empty_dir(&self, path: &str) -> io::Result<()> {
        Err(refused(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pinkha::infrastructure::vault::store::MemoryFileSystem;

    fn vault() -> ReadOnlyFileSystem<MemoryFileSystem> {
        let inner = MemoryFileSystem::new();
        inner.write_atomic("Shelf/Note.md", "hello").expect("seed");
        ReadOnlyFileSystem::new(inner)
    }

    #[test]
    fn reads_pass_through() {
        let fs = vault();
        assert_eq!(fs.read("Shelf/Note.md").expect("read"), "hello");
        assert_eq!(fs.read_bytes("Shelf/Note.md").expect("bytes"), b"hello");
        assert_eq!(
            fs.read_many(&["Shelf/Note.md".to_string()])
                .expect("many")
                .len(),
            1
        );
        assert_eq!(fs.list("Shelf").expect("list").len(), 1);
        assert_eq!(fs.kind("Shelf").expect("kind"), Some(EntryKind::Dir));
        assert!(fs.stat("Shelf/Note.md").expect("stat").is_some());
        assert!(fs.modified("Nowhere.md").expect("modified").is_none());
        assert_eq!(fs.walk("").expect("walk").len(), 2);
    }

    #[test]
    fn every_write_is_refused_and_changes_nothing() {
        let fs = vault();
        let denied = |r: io::Result<()>| {
            let e = r.expect_err("refused");
            assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
            assert!(e.to_string().contains("--allow-writes"));
        };
        denied(fs.write_atomic("Shelf/Note.md", "changed"));
        denied(fs.create_dir_all("New"));
        denied(fs.rename("Shelf/Note.md", "Moved.md"));
        denied(fs.remove_empty_dir("Shelf"));
        denied(fs.move_to_trash("Shelf/Note.md").map(|_| ()));
        assert_eq!(fs.read("Shelf/Note.md").expect("read"), "hello");
        assert_eq!(fs.walk("").expect("walk").len(), 2);
    }
}
