//! The filesystem as one store operation sees it (PHASE-2-VAULT-APP § 7).
//!
//! Two jobs, both invisible to the code above:
//!
//! - **batches**: a rebuild or a refresh lists the vault with one `walk` and
//!   reads what it needs with one `read_many`, then hands the results here;
//!   the scan code keeps calling `list`, `stat` and `read` one item at a
//!   time, and is answered from memory. Through file coordination this is
//!   the difference between ~3 s and ~0.3 s for 2,500 leaves (§ 7.2).
//! - **what Pinkha wrote**: every write, move and removal is noted, so the
//!   index's `files` table can learn that the next change of date on those
//!   paths is Pinkha's own — the bytes it wrote are known, their date not yet.
//! - **one walk of the vault per operation**: a second `walk("")` before any
//!   write gets the first one's answer. A snapshot refreshes the index and
//!   then lists what to copy; through file coordination in a backgrounded
//!   app each walk is a round trip of 20–300 ms (PHASE-2-VAULT-APP § 7.3).
//!
//! The first write of an operation drops every cached answer: from then on
//! the disk is asked again.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::Mutex;

use super::fs::{
    DirEntry, FileStat, Fingerprint, ReadOutcome, TrashOutcome, VaultFileSystem, WalkEntry,
};

/// A change Pinkha made to the vault during an operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Touch {
    /// A file now holds these bytes.
    Wrote {
        path: String,
        fingerprint: Fingerprint,
        size: u64,
    },
    /// A folder exists (made, or a parent of something written).
    Dir { path: String },
    /// A file or folder moved, with everything in it.
    Moved { from: String, to: String },
    /// A file or folder left the vault (the system trash, an empty folder).
    Gone { path: String },
}

#[derive(Default)]
struct Cache {
    listings: HashMap<String, Vec<DirEntry>>,
    stats: HashMap<String, FileStat>,
    bytes: HashMap<String, Vec<u8>>,
}

pub(crate) struct Lens<'a> {
    inner: &'a dyn VaultFileSystem,
    cache: Mutex<Option<Cache>>,
    /// The last walk of the whole vault, until Pinkha writes or `forget`.
    vault_walk: Mutex<Option<Vec<WalkEntry>>>,
    touches: Mutex<Vec<Touch>>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl<'a> Lens<'a> {
    pub fn new(inner: &'a dyn VaultFileSystem) -> Self {
        Self {
            inner,
            cache: Mutex::new(None),
            vault_walk: Mutex::new(None),
            touches: Mutex::new(Vec::new()),
        }
    }

    /// Answers `read` from `bytes`, and `list` and `stat` from a walk of a
    /// folder (`""`: the vault) when one is given. Folders outside it are
    /// asked again.
    pub fn prefetch(&self, walked: Option<(&str, &[WalkEntry])>, bytes: HashMap<String, Vec<u8>>) {
        let mut cache = Cache {
            bytes,
            ..Cache::default()
        };
        let Some((scope, walk)) = walked else {
            *locked(&self.cache) = Some(cache);
            return;
        };
        let in_scope = |dir: &str| super::paths::is_within(dir, scope);
        cache.listings.insert(scope.to_string(), Vec::new());
        for entry in walk {
            cache.stats.insert(entry.path.clone(), entry.stat.clone());
            if entry.stat.kind == super::EntryKind::Dir {
                cache.listings.entry(entry.path.clone()).or_default();
            }
            let parent = super::paths::parent(&entry.path);
            if in_scope(parent) {
                cache
                    .listings
                    .entry(parent.to_string())
                    .or_default()
                    .push(DirEntry {
                        name: super::paths::file_name(&entry.path).to_string(),
                        kind: entry.stat.kind,
                    });
            }
        }
        *locked(&self.cache) = Some(cache);
    }

    /// Stops answering from memory.
    pub fn forget(&self) {
        self.drop_prefetch();
        *locked(&self.vault_walk) = None;
    }

    /// Drops what `prefetch` was given, but keeps the vault's walk: the end
    /// of a refresh that wrote nothing, which a snapshot follows with a
    /// walk of its own.
    pub fn drop_prefetch(&self) {
        *locked(&self.cache) = None;
    }

    /// What Pinkha changed since the last call.
    pub fn take_touches(&self) -> Vec<Touch> {
        std::mem::take(&mut *locked(&self.touches))
    }

    fn touched(&self, touch: Touch) {
        self.forget();
        locked(&self.touches).push(touch);
    }

    fn parents_of(&self, path: &str) {
        let mut dir = super::paths::parent(path);
        let mut found = Vec::new();
        while !dir.is_empty() {
            found.push(Touch::Dir {
                path: dir.to_string(),
            });
            dir = super::paths::parent(dir);
        }
        locked(&self.touches).extend(found.into_iter().rev());
    }
}

impl VaultFileSystem for Lens<'_> {
    fn read_bytes(&self, path: &str) -> io::Result<Vec<u8>> {
        if let Some(cache) = locked(&self.cache).as_ref() {
            if let Some(bytes) = cache.bytes.get(path) {
                return Ok(bytes.clone());
            }
            // Inside a walked folder, what the walk did not see is not there.
            if !cache.stats.contains_key(path)
                && cache.listings.contains_key(super::paths::parent(path))
            {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("`{path}` does not exist"),
                ));
            }
        }
        self.inner.read_bytes(path)
    }

    fn read_many(&self, paths: &[String]) -> io::Result<Vec<ReadOutcome>> {
        self.inner.read_many(paths)
    }

    fn write_atomic_if(
        &self,
        path: &str,
        contents: &[u8],
        expected: Option<&Fingerprint>,
    ) -> io::Result<()> {
        self.forget();
        self.inner.write_atomic_if(path, contents, expected)?;
        self.parents_of(path);
        self.touched(Touch::Wrote {
            path: path.to_string(),
            fingerprint: Fingerprint::of(contents),
            size: contents.len() as u64,
        });
        Ok(())
    }

    fn copy_in(&self, source: &Path, path: &str) -> io::Result<()> {
        self.forget();
        let fingerprint = Fingerprint::of_file(source)?;
        let size = std::fs::metadata(source)?.len();
        self.inner.copy_in(source, path)?;
        self.parents_of(path);
        self.touched(Touch::Wrote {
            path: path.to_string(),
            fingerprint,
            size,
        });
        Ok(())
    }

    /// A read: nothing in the vault changes, so nothing is forgotten.
    fn copy_out(&self, path: &str, destination: &Path) -> io::Result<()> {
        self.inner.copy_out(path, destination)
    }

    fn create_dir_all(&self, path: &str) -> io::Result<()> {
        self.forget();
        self.inner.create_dir_all(path)?;
        if !path.is_empty() {
            self.parents_of(path);
            self.touched(Touch::Dir {
                path: path.to_string(),
            });
        }
        Ok(())
    }

    fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
        if let Some(cache) = locked(&self.cache).as_ref()
            && let Some(entries) = cache.listings.get(dir)
        {
            return Ok(entries.clone());
        }
        self.inner.list(dir)
    }

    fn stat(&self, path: &str) -> io::Result<Option<FileStat>> {
        if let Some(cache) = locked(&self.cache).as_ref() {
            if let Some(stat) = cache.stats.get(path) {
                return Ok(Some(stat.clone()));
            }
            // Inside a walked folder, what the walk did not see is not there.
            let parent = super::paths::parent(path);
            if !path.is_empty() && cache.listings.contains_key(parent) {
                return Ok(None);
            }
        }
        self.inner.stat(path)
    }

    fn walk(&self, dir: &str) -> io::Result<Vec<WalkEntry>> {
        if !dir.is_empty() {
            return self.inner.walk(dir);
        }
        if let Some(walk) = locked(&self.vault_walk).as_ref() {
            return Ok(walk.clone());
        }
        let walk = self.inner.walk(dir)?;
        *locked(&self.vault_walk) = Some(walk.clone());
        Ok(walk)
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.forget();
        self.inner.rename(from, to)?;
        self.parents_of(to);
        self.touched(Touch::Moved {
            from: from.to_string(),
            to: to.to_string(),
        });
        Ok(())
    }

    fn move_to_trash(&self, path: &str) -> io::Result<TrashOutcome> {
        self.forget();
        let outcome = self.inner.move_to_trash(path)?;
        self.touched(Touch::Gone {
            path: path.to_string(),
        });
        Ok(outcome)
    }

    fn remove_empty_dir(&self, path: &str) -> io::Result<()> {
        self.forget();
        self.inner.remove_empty_dir(path)?;
        self.touched(Touch::Gone {
            path: path.to_string(),
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::vault::store::fs::MemoryFileSystem;
    use crate::infrastructure::vault::store::{EntryKind, VaultCondition};

    #[test]
    fn a_prefetched_walk_answers_until_the_first_write() {
        let memory = MemoryFileSystem::new();
        memory.write_atomic("S/a.md", "a").unwrap();
        memory.write_atomic("b.md", "b").unwrap();
        let lens = Lens::new(&memory);
        let walk = memory.walk("").unwrap();
        lens.prefetch(
            Some(("", &walk)),
            HashMap::from([("S/a.md".to_string(), b"cached".to_vec())]),
        );

        // Answered from memory: the cached bytes, even though the disk differs.
        assert_eq!(lens.read("S/a.md").unwrap(), "cached");
        assert_eq!(lens.read("b.md").unwrap(), "b", "not cached: asked");
        let mut names: Vec<String> = lens.list("").unwrap().into_iter().map(|e| e.name).collect();
        names.sort();
        assert_eq!(names, vec!["S".to_string(), "b.md".to_string()]);
        assert_eq!(lens.list("S").unwrap().len(), 1);
        assert_eq!(lens.kind("S").unwrap(), Some(EntryKind::Dir));
        assert_eq!(lens.stat("S/none.md").unwrap(), None);
        assert!(lens.take_touches().is_empty());

        // A write drops the cache and is noted, with its folders.
        lens.write_atomic("S/T/c.md", "c").unwrap();
        assert_eq!(lens.read("S/a.md").unwrap(), "a", "the disk again");
        assert_eq!(
            lens.take_touches(),
            vec![
                Touch::Dir { path: "S".into() },
                Touch::Dir { path: "S/T".into() },
                Touch::Wrote {
                    path: "S/T/c.md".into(),
                    fingerprint: Fingerprint::of(b"c"),
                    size: 1
                },
            ]
        );
    }

    #[test]
    fn the_vault_is_walked_once_until_pinkha_writes() {
        let memory = MemoryFileSystem::new();
        memory.write_atomic("a.md", "a").unwrap();
        let lens = Lens::new(&memory);
        let paths = |lens: &Lens<'_>| -> Vec<String> {
            lens.walk("").unwrap().into_iter().map(|e| e.path).collect()
        };
        assert_eq!(paths(&lens), ["a.md"]);

        // Another app writes: the operation keeps the walk it started with.
        memory.write_atomic("b.md", "b").unwrap();
        assert_eq!(paths(&lens), ["a.md"]);
        assert_eq!(
            lens.walk("S").unwrap_err().kind(),
            io::ErrorKind::NotFound,
            "a folder is asked"
        );

        // Dropping what a refresh prefetched keeps it; anything else does not.
        lens.drop_prefetch();
        assert_eq!(paths(&lens), ["a.md"]);
        lens.forget();
        assert_eq!(paths(&lens), ["a.md", "b.md"]);
        lens.write_atomic("c.md", "c").unwrap();
        assert_eq!(paths(&lens), ["a.md", "b.md", "c.md"], "a write drops it");
    }

    #[test]
    fn every_change_pinkha_makes_is_noted() {
        let memory = MemoryFileSystem::new();
        memory.write_atomic("a.md", "a").unwrap();
        let lens = Lens::new(&memory);
        lens.create_dir_all("D/E").unwrap();
        lens.rename("a.md", "D/a.md").unwrap();
        lens.remove_empty_dir("D/E").unwrap();
        lens.move_to_trash("D/a.md").unwrap();
        lens.create_dir_all("").unwrap();
        assert_eq!(
            lens.take_touches(),
            vec![
                Touch::Dir { path: "D".into() },
                Touch::Dir { path: "D/E".into() },
                Touch::Dir { path: "D".into() },
                Touch::Moved {
                    from: "a.md".into(),
                    to: "D/a.md".into()
                },
                Touch::Gone { path: "D/E".into() },
                Touch::Gone {
                    path: "D/a.md".into()
                },
            ]
        );
        // A refused write is not noted.
        memory.write_atomic("g.md", "g").unwrap();
        memory.set_download(
            "g.md",
            crate::infrastructure::vault::store::Download::NotDownloaded,
        );
        let refused = lens.write_atomic("g.md", "x").unwrap_err();
        assert!(VaultCondition::of(&refused).is_some());
        assert!(lens.take_touches().is_empty());
        assert_eq!(lens.walk("").unwrap().len(), memory.walk("").unwrap().len());
        assert_eq!(lens.read_many(&["g.md".into()]).unwrap().len(), 1);
    }
}
