//! End to end on disk (PHASE-2-VAULT-APP § 3.2): files of a real vault
//! « become » iCloud placeholders, then come back. The library never loses
//! a leaf, no id changes, and nothing is written while they are away.
//!
//! The disk has no placeholders, so a thin wrapper plays iCloud: it says
//! `NotDownloaded` for the paths it was told were evicted, and refuses to
//! read or write them — what `CoordinatedVaultFiles` does on the iPhone.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use chrono::FixedOffset;
use pinkha::application::error::PinkhaError;
use pinkha::application::repository::LeafRepository;
use pinkha::application::use_cases;
use pinkha::domain::leaf::{BlockContent, InlineText};
use pinkha::infrastructure::no_op_unit_of_work::NoOpUnitOfWork;
use pinkha::infrastructure::vault::store::fs::TrashOutcome;
use pinkha::infrastructure::vault::store::{
    DirEntry, Download, FileStat, Fingerprint, MarkdownVaultStore, StdFileSystem, VaultCondition,
    VaultFileSystem,
};
use uuid::Uuid;

/// A disk vault where some files are in iCloud only.
struct Icloud {
    disk: StdFileSystem,
    evicted: Mutex<HashSet<String>>,
}

impl Icloud {
    fn evict(&self, path: &str) {
        self.evicted.lock().expect("lock").insert(path.to_string());
    }

    fn download_all(&self) {
        self.evicted.lock().expect("lock").clear();
    }

    fn refuse(&self, path: &str) -> io::Result<()> {
        if self.evicted.lock().expect("lock").contains(path) {
            return Err(VaultCondition::NotDownloaded {
                path: path.to_string(),
            }
            .into());
        }
        Ok(())
    }
}

impl VaultFileSystem for Icloud {
    fn read_bytes(&self, path: &str) -> io::Result<Vec<u8>> {
        self.refuse(path)?;
        self.disk.read_bytes(path)
    }
    fn write_atomic_if(
        &self,
        path: &str,
        contents: &[u8],
        expected: Option<&Fingerprint>,
    ) -> io::Result<()> {
        self.refuse(path)?;
        self.disk.write_atomic_if(path, contents, expected)
    }
    fn create_dir_all(&self, path: &str) -> io::Result<()> {
        self.disk.create_dir_all(path)
    }
    fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
        self.disk.list(dir)
    }
    fn stat(&self, path: &str) -> io::Result<Option<FileStat>> {
        let evicted = self.evicted.lock().expect("lock").contains(path);
        Ok(self.disk.stat(path)?.map(|mut stat| {
            if evicted {
                stat.download = Download::NotDownloaded;
            }
            stat
        }))
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.disk.rename(from, to)
    }
    fn move_to_trash(&self, path: &str) -> io::Result<TrashOutcome> {
        self.disk.move_to_trash(path)
    }
    fn remove_empty_dir(&self, path: &str) -> io::Result<()> {
        self.disk.remove_empty_dir(path)
    }
}

struct TempVault(PathBuf);

impl Drop for TempVault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        let _ = std::fs::remove_dir_all(self.0.with_extension("trash"));
    }
}

fn snapshot(root: &std::path::Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &std::path::Path, root: &std::path::Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).expect("dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                let key = path.strip_prefix(root).expect("inside");
                out.insert(
                    key.to_string_lossy().into_owned(),
                    std::fs::read(&path).expect("file"),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn ids(store: &MarkdownVaultStore) -> BTreeMap<Uuid, String> {
    LeafRepository::list(store)
        .expect("list")
        .into_iter()
        .map(|m| (m.id, m.title.iter().map(|r| r.content.as_str()).collect()))
        .collect()
}

#[test]
fn files_that_go_to_icloud_and_come_back_keep_every_leaf_and_every_id() {
    let root = std::env::temp_dir().join(format!("pinkha-e2e-icloud-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&root).expect("vault");
    let _cleanup = TempVault(root.clone());
    let fs = Arc::new(Icloud {
        disk: StdFileSystem::with_trash_folder(&root, root.with_extension("trash")),
        evicted: Mutex::new(HashSet::new()),
    });
    let index = root.with_extension("db");
    let store = MarkdownVaultStore::open(
        fs.clone(),
        &index.to_string_lossy(),
        Box::new(FixedOffset::east_opt(3600).expect("offset")),
    )
    .expect("open");
    let uow = NoOpUnitOfWork::new(&store, &store, &store);
    for title in ["Pain", "Levain", "Brioche", "Focaccia"] {
        let leaf = use_cases::create_leaf(&uow, title).expect("leaf");
        use_cases::add_block(
            &uow,
            leaf.id,
            BlockContent::Text(vec![InlineText {
                content: format!("{title} : farine, eau."),
                styles: vec![],
            }]),
        )
        .expect("block");
    }
    // A note written by another app, without an id: provisional, by path.
    std::fs::write(root.join("Notes d'Obsidian.md"), "Écrite ailleurs.\n").expect("note");
    store.rebuild_index().expect("rebuild");
    let before = ids(&store);
    assert_eq!(before.len(), 5);

    // Evict two leaves, the note among them.
    let evicted: Vec<String> = ["Brioche.md", "Notes d'Obsidian.md"]
        .map(String::from)
        .to_vec();
    for path in &evicted {
        fs.evict(path);
    }
    let on_disk = snapshot(&root);
    store.rebuild_index().expect("rebuild with placeholders");
    assert_eq!(ids(&store), before);
    assert_eq!(store.unavailable_leaves().expect("unavailable").len(), 2);

    // A fresh store (a new index), as after a reinstall: still five leaves.
    let cold_index = root.with_extension("cold.db");
    let cold = MarkdownVaultStore::open(
        fs.clone(),
        &cold_index.to_string_lossy(),
        Box::new(FixedOffset::east_opt(3600).expect("offset")),
    )
    .expect("open cold");
    assert_eq!(cold.unavailable_leaves().expect("unavailable").len(), 2);
    let cold_ids = ids(&cold);
    assert_eq!(cold_ids.len(), 5);
    // The note has no stored id: its provisional id is the same everywhere.
    let note = before
        .iter()
        .find(|(_, t)| t.as_str() == "Notes d'Obsidian")
        .map(|(id, _)| *id)
        .expect("note");
    assert!(cold_ids.contains_key(&note));

    // Writing to one is refused, and not a byte moved on disk.
    let brioche = before
        .iter()
        .find(|(_, t)| t.as_str() == "Brioche")
        .map(|(id, _)| *id)
        .expect("brioche");
    let refused = use_cases::update_leaf_title(&uow, brioche, "Brioche tressée").unwrap_err();
    assert!(
        matches!(refused, PinkhaError::NotDownloaded { .. }),
        "{refused:?}"
    );
    assert_eq!(snapshot(&root), on_disk);

    // They come back: same ids, readable, and the edit now goes through.
    fs.download_all();
    store.rebuild_index().expect("rebuild");
    assert_eq!(ids(&store), before);
    assert!(store.unavailable_leaves().expect("none").is_empty());
    use_cases::update_leaf_title(&uow, brioche, "Brioche tressée").expect("edit");
    assert_eq!(
        LeafRepository::load_meta(&store, brioche)
            .expect("meta")
            .title[0]
            .content,
        "Brioche tressée"
    );
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", index.display()));
        let _ = std::fs::remove_file(format!("{}{suffix}", cold_index.display()));
    }
}
