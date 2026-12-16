//! A vault half made of iCloud placeholders (PHASE-2-VAULT-APP § 3.2): the
//! sample vault, every other file evicted from the device. `list` gives
//! every leaf back, under the ids it had, and reading writes nothing.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::FixedOffset;
use pinkha::application::book_repository::BookRepository;
use pinkha::application::repository::LeafRepository;
use pinkha::application::shelf_repository::ShelfRepository;
use pinkha::infrastructure::vault::store::{
    Download, MarkdownVaultStore, MemoryFileSystem, VaultFileSystem,
};
use uuid::Uuid;

fn sample_vault() -> Arc<MemoryFileSystem> {
    fn walk(dir: &std::path::Path, root: &std::path::Path, fs: &MemoryFileSystem) {
        for entry in std::fs::read_dir(dir).expect("samples").flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, fs);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                let relative = path.strip_prefix(root).expect("inside").to_string_lossy();
                fs.write_atomic(&relative, &text).expect("seed");
            }
        }
    }
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("utilities/docs/vault-samples");
    let fs = Arc::new(MemoryFileSystem::new());
    walk(&root, &root, &fs);
    fs.clear_writes();
    fs
}

fn open(fs: &Arc<MemoryFileSystem>) -> MarkdownVaultStore {
    MarkdownVaultStore::open(
        fs.clone(),
        ":memory:",
        Box::new(FixedOffset::east_opt(3600).expect("offset")),
    )
    .expect("open")
}

fn library(store: &MarkdownVaultStore) -> (BTreeMap<Uuid, String>, BTreeMap<Uuid, String>) {
    let leaves = LeafRepository::list(store)
        .expect("leaves")
        .into_iter()
        .map(|m| (m.id, m.title.iter().map(|r| r.content.as_str()).collect()))
        .collect();
    let compost = LeafRepository::list_deleted(store)
        .expect("compost")
        .into_iter()
        .map(|m| (m.id, m.title.iter().map(|r| r.content.as_str()).collect()))
        .collect();
    (leaves, compost)
}

#[test]
fn a_vault_half_in_icloud_lists_every_leaf_under_the_same_id() {
    let fs = sample_vault();
    let store = open(&fs);
    let before = library(&store);
    let books = BookRepository::list_meta(&store).expect("books").len();
    let shelves = ShelfRepository::list(&store).expect("shelves").len();
    assert!(before.0.len() >= 10, "the sample vault has leaves");

    let markdown: Vec<String> = fs
        .files()
        .into_keys()
        .filter(|p| p.ends_with(".md"))
        .collect();
    let evicted: Vec<&String> = markdown.iter().step_by(2).collect();
    for path in &evicted {
        assert!(fs.set_download(path, Download::NotDownloaded));
    }

    store.rebuild_index().expect("rebuild");
    assert_eq!(library(&store), before, "nothing vanished, no id changed");
    assert_eq!(
        BookRepository::list_meta(&store).expect("books").len(),
        books
    );
    assert_eq!(
        ShelfRepository::list(&store).expect("shelves").len(),
        shelves
    );
    let unavailable = store.unavailable_leaves().expect("unavailable");
    assert!(!unavailable.is_empty());
    for id in &unavailable {
        let path = store.leaf_path(*id).expect("path").expect("indexed");
        assert!(
            evicted.contains(&&path),
            "{path} is one of the evicted files"
        );
    }

    // A fresh index meets the placeholders first: still every leaf, the
    // unknown ones under a provisional record.
    let cold = open(&fs);
    assert_eq!(count(&cold), before.0.len() + before.1.len());
    assert!(fs.writes().is_empty(), "reading wrote {:?}", fs.writes());
}

fn count(store: &MarkdownVaultStore) -> usize {
    LeafRepository::list(store).expect("leaves").len()
        + LeafRepository::list_deleted(store).expect("compost").len()
}
