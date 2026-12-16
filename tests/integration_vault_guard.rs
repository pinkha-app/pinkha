//! The fingerprint guard (PHASE-2-VAULT-APP § 4.3) on both vault backends,
//! memory and disk: a save after a change made elsewhere is refused and
//! writes nothing. (The SQLite stores hold no file: not concerned.) And
//! the guard at the write itself: a file changed between the read and the
//! write is not overwritten.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::FixedOffset;
use pinkha::application::error::PinkhaError;
use pinkha::application::repository::LeafRepository;
use pinkha::domain::leaf::{Block, BlockContent, InlineText, Leaf};
use pinkha::infrastructure::vault::store::fs::TrashOutcome;
use pinkha::infrastructure::vault::store::{
    DirEntry, FileStat, Fingerprint, MarkdownVaultStore, MemoryFileSystem, StdFileSystem,
    VaultFileSystem,
};
use uuid::Uuid;

fn runs(text: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: text.into(),
        styles: vec![],
    }]
}

fn open(fs: Arc<dyn VaultFileSystem>) -> MarkdownVaultStore {
    MarkdownVaultStore::open(
        fs,
        ":memory:",
        Box::new(FixedOffset::east_opt(3600).expect("offset")),
    )
    .expect("open")
}

/// The scenario, on any vault: load, change elsewhere, save.
fn guard_holds(store: &MarkdownVaultStore, fs: &dyn VaultFileSystem) {
    let mut leaf = Leaf::new(runs("Pain"));
    leaf.blocks
        .push(Block::new(BlockContent::Text(runs("Farine."))));
    LeafRepository::save(store, &leaf).expect("save");
    let mut editing = LeafRepository::load(store, leaf.id).expect("load");
    let path = store.leaf_path(leaf.id).expect("path").expect("indexed");
    let elsewhere = format!("{}\nAjouté ailleurs.\n", fs.read(&path).expect("text"));
    fs.write_atomic(&path, &elsewhere).expect("another app");

    editing.blocks[0].content = BlockContent::Text(runs("Farine, eau, sel."));
    let refused = LeafRepository::save(store, &editing).unwrap_err();
    assert!(
        matches!(refused, PinkhaError::Conflict { .. }),
        "{refused:?}"
    );
    assert_eq!(fs.read(&path).expect("text"), elsewhere);
}

#[test]
fn the_guard_holds_on_a_vault_in_memory() {
    let fs = Arc::new(MemoryFileSystem::new());
    let store = open(fs.clone());
    guard_holds(&store, fs.as_ref());
}

#[test]
fn the_guard_holds_on_a_vault_on_disk() {
    let root = std::env::temp_dir().join(format!("pinkha-guard-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&root).expect("vault");
    let fs = Arc::new(StdFileSystem::with_trash_folder(
        &root,
        root.with_extension("trash"),
    ));
    let store = open(fs.clone());
    guard_holds(&store, fs.as_ref());
    drop(store);
    let _ = std::fs::remove_dir_all(&root);
}

/// A vault where another app writes the file in the instant between
/// Pinkha's read and Pinkha's write — what file coordination closes on
/// the iPhone, and what `write_atomic_if` refuses here.
struct Racing {
    inner: MemoryFileSystem,
    armed: AtomicBool,
}

impl VaultFileSystem for Racing {
    fn read_bytes(&self, path: &str) -> io::Result<Vec<u8>> {
        self.inner.read_bytes(path)
    }
    fn write_atomic_if(
        &self,
        path: &str,
        contents: &[u8],
        expected: Option<&Fingerprint>,
    ) -> io::Result<()> {
        if self.armed.swap(false, Ordering::SeqCst) {
            let now = self.inner.read(path)?;
            self.inner
                .write_externally(path, &format!("{now}\nPile au même moment.\n"))?;
        }
        self.inner.write_atomic_if(path, contents, expected)
    }
    fn create_dir_all(&self, path: &str) -> io::Result<()> {
        self.inner.create_dir_all(path)
    }
    fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
        self.inner.list(dir)
    }
    fn stat(&self, path: &str) -> io::Result<Option<FileStat>> {
        self.inner.stat(path)
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.inner.rename(from, to)
    }
    fn move_to_trash(&self, path: &str) -> io::Result<TrashOutcome> {
        self.inner.move_to_trash(path)
    }
    fn remove_empty_dir(&self, path: &str) -> io::Result<()> {
        self.inner.remove_empty_dir(path)
    }
}

#[test]
fn a_file_changed_between_the_read_and_the_write_is_not_overwritten() {
    let fs = Arc::new(Racing {
        inner: MemoryFileSystem::new(),
        armed: AtomicBool::new(false),
    });
    let store = open(fs.clone());
    let mut leaf = Leaf::new(runs("Pain"));
    leaf.blocks
        .push(Block::new(BlockContent::Text(runs("Farine."))));
    LeafRepository::save(&store, &leaf).expect("save");
    let mut editing = LeafRepository::load(&store, leaf.id).expect("load");
    let path = store.leaf_path(leaf.id).expect("path").expect("indexed");

    fs.armed.store(true, Ordering::SeqCst);
    editing.blocks[0].content = BlockContent::Text(runs("Farine, eau."));
    let refused = LeafRepository::save(&store, &editing).unwrap_err();
    assert!(
        matches!(refused, PinkhaError::Conflict { .. }),
        "{refused:?}"
    );
    assert!(
        fs.inner
            .read(&path)
            .expect("text")
            .contains("Pile au même moment."),
        "the other write survived"
    );
}
