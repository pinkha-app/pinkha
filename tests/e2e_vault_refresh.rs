//! End to end on disk (PHASE-2-VAULT-APP § 7): a vault built by the use
//! cases, then changed by « another app » with plain file operations. The
//! store reopened on its index catches up with `refresh` and ends with the
//! index a full rebuild gives. A load test (ignored by default) measures
//! the times of § 7.2 on 2,500 leaves.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use chrono::FixedOffset;
use pinkha::application::repository::LeafRepository;
use pinkha::application::shelf_repository::ShelfRepository;
use pinkha::application::use_cases;
use pinkha::domain::leaf::{BlockContent, InlineText};
use pinkha::infrastructure::no_op_unit_of_work::NoOpUnitOfWork;
use pinkha::infrastructure::vault::store::{MarkdownVaultStore, StdFileSystem};
use uuid::Uuid;

struct TempVault {
    root: PathBuf,
    index: PathBuf,
}

impl TempVault {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("pinkha-{label}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).expect("vault");
        let index = root.with_extension("db");
        Self { root, index }
    }

    fn open(&self) -> MarkdownVaultStore {
        MarkdownVaultStore::open(
            Arc::new(StdFileSystem::with_trash_folder(
                &self.root,
                self.root.with_extension("trash"),
            )),
            &self.index.to_string_lossy(),
            Box::new(FixedOffset::east_opt(3600).expect("offset")),
        )
        .expect("open")
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }
}

impl Drop for TempVault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
        let _ = std::fs::remove_dir_all(self.root.with_extension("trash"));
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.index.display()));
        }
    }
}

fn text(content: &str) -> BlockContent {
    BlockContent::Text(vec![InlineText {
        content: content.to_string(),
        styles: vec![],
    }])
}

fn write(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("folder");
    }
    std::fs::write(path, content).expect("write");
}

#[test]
fn changes_made_by_another_app_reach_the_index_without_a_rebuild() {
    let vault = TempVault::new("e2e-refresh");
    let store = vault.open();
    let uow = NoOpUnitOfWork::new(&store, &store, &store);
    let shelf = ShelfRepository::create(&store, "Cuisine", None).expect("shelf");
    let mut ids = Vec::new();
    for title in ["Pain", "Levain", "Brioche"] {
        let leaf = use_cases::create_leaf(&uow, title).expect("leaf");
        use_cases::add_block(&uow, leaf.id, text(&format!("{title}, voir [[Focaccia]]")))
            .expect("block");
        store
            .move_to_shelf(leaf.id, Some(shelf.id))
            .expect("shelve");
        ids.push(leaf.id);
    }
    drop(store);

    // Another app, the store closed: a new note, an edit, a move, a delete,
    // a new folder of notes.
    write(&vault.path("Focaccia.md"), "Huile d'olive.\n");
    let brioche = std::fs::read_to_string(vault.path("Cuisine/Brioche.md")).expect("brioche");
    write(
        &vault.path("Cuisine/Brioche.md"),
        &format!("{brioche}\nAvec du beurre.\n"),
    );
    std::fs::rename(vault.path("Cuisine/Levain.md"), vault.path("Levain.md")).expect("move");
    std::fs::remove_file(vault.path("Cuisine/Pain.md")).expect("delete");
    write(&vault.path("Voyages/Rome.md"), "Le Colisée.\n");
    write(&vault.path("Voyages/Naples.md"), "Le Vésuve.\n");

    // Reopened on its index: a refresh, not a rebuild.
    let store = vault.open();
    let titles: Vec<String> = LeafRepository::list(&store)
        .expect("list")
        .into_iter()
        .map(|m| m.title.iter().map(|r| r.content.as_str()).collect())
        .collect();
    let mut sorted = titles.clone();
    sorted.sort();
    assert_eq!(sorted, ["Brioche", "Focaccia", "Levain", "Naples", "Rome"]);
    // The moved note kept its id; the edit is read.
    assert!(
        LeafRepository::load(&store, ids[1]).is_ok(),
        "Levain, moved"
    );
    let brioche = LeafRepository::load(&store, ids[2]).expect("Brioche");
    assert!(
        brioche.blocks.iter().any(
            |b| matches!(&b.content, BlockContent::Text(r) if r[0].content.contains("beurre"))
        )
    );
    let refreshed = store.index_dump().expect("dump");
    store.rebuild_index().expect("rebuild");
    assert_eq!(
        refreshed,
        store.index_dump().expect("dump"),
        "the refresh gave the rebuild's index"
    );

    // Nothing changed since: nothing to do.
    assert!(store.refresh(None).expect("refresh").is_empty());
}

/// § 7.2 on 2,500 leaves in 25 shelves: run by hand with
/// `cargo test --release --test e2e_vault_refresh -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run by hand, in release"]
fn measure_2500_leaves() {
    let vault = TempVault::new("e2e-load");
    for shelf in 0..25 {
        for leaf in 0..100 {
            let mut body = format!(
                "---\nid: {}\ncreated: 2026-01-01T10:00:00Z\n---\n\n# Note {leaf}\n\n",
                Uuid::new_v4()
            );
            for paragraph in 0..12 {
                body.push_str(&format!(
                    "Paragraphe {paragraph} de la note {leaf}, avec un lien vers [[Note {shelf}-{}]] et du texte pour faire le poids.\n\n- [ ] une tâche\n\n",
                    (leaf + paragraph) % 100
                ));
            }
            write(
                &vault.path(&format!("Étagère {shelf}/Note {shelf}-{leaf}.md")),
                &body,
            );
        }
    }
    let started = Instant::now();
    let store = vault.open();
    let first = started.elapsed();
    assert_eq!(LeafRepository::list(&store).expect("list").len(), 2500);
    drop(store);

    let started = Instant::now();
    let store = vault.open();
    let unchanged = started.elapsed();
    drop(store);

    for i in 0..20 {
        let path = vault.path(&format!("Étagère {i}/Note {i}-{i}.md"));
        let body = std::fs::read_to_string(&path).expect("note");
        write(&path, &format!("{body}\nModifiée ailleurs.\n"));
    }
    let started = Instant::now();
    let store = vault.open();
    let twenty = started.elapsed();
    assert_eq!(LeafRepository::list(&store).expect("list").len(), 2500);

    let started = Instant::now();
    store.rebuild_index().expect("rebuild");
    let rebuild = started.elapsed();
    eprintln!(
        "2,500 leaves: first opening {first:?}, reopening unchanged {unchanged:?}, \
         reopening with 20 changed {twenty:?}, full rebuild {rebuild:?}"
    );
}
