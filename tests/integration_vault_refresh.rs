//! The incremental index (PHASE-2-VAULT-APP § 7.1, step R3): for any
//! sequence of changes made by other apps — notes written, edited, moved,
//! deleted, folders made shelves or books, files sent to iCloud, notes
//! trashed by Obsidian — `refresh` gives **the index a full rebuild gives**.
//!
//! Each case builds a small vault, then runs batches of changes. After each
//! batch the store refreshes, the index is dumped, the same store rebuilds
//! from scratch, and the two dumps must be equal, byte for byte.

mod vault_support;

use std::collections::HashMap;
use std::sync::Arc;

use chrono::FixedOffset;
use pinkha::application::book_repository::BookRepository;
use pinkha::application::shelf_repository::ShelfRepository;
use pinkha::domain::book::{Book, Property, PropertyType};
use pinkha::domain::leaf::InlineText;
use pinkha::infrastructure::vault::store::{
    Download, MarkdownVaultStore, MemoryFileSystem, VaultFileSystem,
};
use proptest::prelude::*;

const IDS: [&str; 3] = [
    "11111111-1111-4111-8111-111111111111",
    "22222222-2222-4222-8222-222222222222",
    "33333333-3333-4333-8333-333333333333",
];
const DIRS: [&str; 6] = ["", "S", "S/T", "A", "Livres", ".trash"];
const NAMES: [&str; 5] = ["A", "B", "C", "Été", "Livres"];

/// A `.base` and a `.pinkha.yaml` as Pinkha writes them.
fn templates() -> (String, String) {
    let (scratch, fs) = MarkdownVaultStore::in_memory().expect("scratch");
    let book = Book::new(
        vec![InlineText {
            content: "Livres".into(),
            styles: vec![],
        }],
        vec![
            Property::new("Titre", PropertyType::Title),
            Property::new("Pages", PropertyType::Number),
        ],
    );
    BookRepository::save(&scratch, &book).expect("book");
    ShelfRepository::create(&scratch, "Cuisine", None).expect("shelf");
    let files = fs.files();
    let base = files
        .iter()
        .find(|(p, _)| p.ends_with(".base"))
        .map(|(_, t)| t.clone())
        .expect("a .base");
    let shelf = files
        .iter()
        .find(|(p, _)| p.ends_with(".pinkha.yaml"))
        .map(|(_, t)| t.clone())
        .expect("a .pinkha.yaml");
    (base, shelf)
}

#[derive(Debug, Clone)]
enum Change {
    /// A note in a folder: an optional stored id, links to names.
    Write {
        dir: usize,
        name: usize,
        id: Option<usize>,
        links: Vec<usize>,
        pages: Option<u8>,
    },
    /// The same bytes again: only the date moves.
    Touch {
        pick: usize,
    },
    Delete {
        pick: usize,
    },
    Move {
        pick: usize,
        dir: usize,
    },
    Shelf {
        dir: usize,
    },
    Base {
        dir: usize,
    },
    Evict {
        pick: usize,
        back: bool,
    },
}

fn change() -> impl Strategy<Value = Change> {
    prop_oneof![
        4 => (0..DIRS.len(), 0..NAMES.len(), proptest::option::of(0..IDS.len()),
              proptest::collection::vec(0..NAMES.len() + 1, 0..3), proptest::option::of(any::<u8>()))
            .prop_map(|(dir, name, id, links, pages)| Change::Write { dir, name, id, links, pages }),
        1 => any::<usize>().prop_map(|pick| Change::Touch { pick }),
        2 => any::<usize>().prop_map(|pick| Change::Delete { pick }),
        2 => (any::<usize>(), 0..DIRS.len()).prop_map(|(pick, dir)| Change::Move { pick, dir }),
        1 => (1..DIRS.len() - 1).prop_map(|dir| Change::Shelf { dir }),
        1 => (1..DIRS.len() - 1).prop_map(|dir| Change::Base { dir }),
        1 => (any::<usize>(), any::<bool>()).prop_map(|(pick, back)| Change::Evict { pick, back }),
    ]
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

fn note(id: Option<usize>, links: &[usize], pages: Option<u8>) -> String {
    let mut text = String::new();
    if id.is_some() || pages.is_some() {
        text.push_str("---\n");
        if let Some(id) = id {
            text.push_str(&format!("id: {}\n", IDS[id]));
        }
        if let Some(pages) = pages {
            text.push_str(&format!("Pages: {pages}\n"));
        }
        text.push_str("---\n\n");
    }
    text.push_str("Une note.\n");
    for link in links {
        let target = NAMES.get(*link).copied().unwrap_or("Nulle part");
        text.push_str(&format!("\nVoir [[{target}]].\n"));
    }
    text
}

fn apply(fs: &MemoryFileSystem, change: &Change, base: &str, shelf: &str) {
    let all: Vec<String> = fs.files().into_keys().collect();
    let pick = |n: usize| (!all.is_empty()).then(|| all[n % all.len()].clone());
    // Errors are part of the game (a move onto an existing name…): skipped.
    match change {
        Change::Write {
            dir,
            name,
            id,
            links,
            pages,
        } => {
            let path = join(DIRS[*dir], &format!("{}.md", NAMES[*name]));
            let _ = fs.write_externally(&path, &note(*id, links, *pages));
        }
        Change::Touch { pick: n } => {
            if let Some(path) = pick(*n)
                && let Some(text) = fs.files().get(&path)
            {
                let _ = fs.write_externally(&path, text);
            }
        }
        Change::Delete { pick: n } => {
            if let Some(path) = pick(*n) {
                // A file, or now and then the folder holding it.
                let target = if n % 3 == 0 {
                    path.rsplit_once('/')
                        .map(|(dir, _)| dir.to_string())
                        .unwrap_or(path)
                } else {
                    path
                };
                let _ = fs.take_externally(&target);
            }
        }
        Change::Move { pick: n, dir } => {
            if let Some(path) = pick(*n) {
                let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                let _ = fs.rename_externally(&path, &join(DIRS[*dir], &name));
            }
        }
        Change::Shelf { dir } => {
            let _ = fs.write_externally(&join(DIRS[*dir], ".pinkha.yaml"), shelf);
        }
        Change::Base { dir } => {
            let folder = DIRS[*dir];
            let name = folder.rsplit('/').next().unwrap_or(folder);
            let _ = fs.write_externally(&join(folder, &format!("{name}.base")), base);
        }
        Change::Evict { pick: n, back } => {
            if let Some(path) = pick(*n) {
                let state = if *back {
                    Download::Local
                } else {
                    Download::NotDownloaded
                };
                fs.set_download(&path, state);
            }
        }
    }
}

/// The lines only one side has.
fn difference(incremental: &str, full: &str) -> String {
    let a: Vec<&str> = incremental.lines().collect();
    let b: Vec<&str> = full.lines().collect();
    let mut out = String::new();
    for line in a.iter().filter(|l| !b.contains(l)) {
        out.push_str(&format!("incremental only: {line}\n"));
    }
    for line in b.iter().filter(|l| !a.contains(l)) {
        out.push_str(&format!("rebuild only:     {line}\n"));
    }
    out
}

fn open(fs: &Arc<MemoryFileSystem>) -> MarkdownVaultStore {
    MarkdownVaultStore::open(
        fs.clone(),
        ":memory:",
        Box::new(FixedOffset::east_opt(3600).expect("offset")),
    )
    .expect("open")
}

proptest! {
    #![proptest_config(vault_support::proptest_ci::config(96))]

    #[test]
    fn an_incremental_refresh_gives_the_index_a_full_rebuild_gives(
        seed in proptest::collection::vec(change(), 0..8),
        batches in proptest::collection::vec(proptest::collection::vec(change(), 1..5), 1..6),
        partial in any::<bool>(),
    ) {
        let (base, shelf) = templates();
        let fs = Arc::new(MemoryFileSystem::new());
        for change in &seed {
            apply(&fs, change, &base, &shelf);
        }
        let store = open(&fs);
        for (round, batch) in batches.iter().enumerate() {
            for change in batch {
                apply(&fs, change, &base, &shelf);
            }
            // Now and then the host names a folder rather than the vault.
            if partial && round % 2 == 1 {
                store.refresh(Some(&["S".to_string()])).expect("refresh S");
            }
            store.refresh(None).expect("refresh");
            let incremental = store.index_dump().expect("dump");
            store.rebuild_index().expect("rebuild");
            let full = store.index_dump().expect("dump");
            store.rebuild_index().expect("rebuild again");
            let again = store.index_dump().expect("dump");
            prop_assert!(full == again, "a rebuild is idempotent\n{}", difference(&full, &again));
            prop_assert!(
                incremental == full,
                "after batch {round}: {batch:?}\n{}",
                difference(&incremental, &full)
            );
        }
    }
}

/// The cheap case the design counts on (§ 7.2): nothing changed, nothing read.
#[test]
fn a_refresh_with_nothing_changed_reads_no_file() {
    let fs = Arc::new(CountingFs::default());
    for i in 0..40 {
        fs.inner
            .write_externally(&format!("S/Note {i}.md"), &format!("Note {i}.\n"))
            .expect("seed");
    }
    let store = MarkdownVaultStore::open(
        fs.clone(),
        ":memory:",
        Box::new(FixedOffset::east_opt(3600).expect("offset")),
    )
    .expect("open");
    let first = fs.counts();
    assert_eq!(first.get("walk"), Some(&1), "{first:?}");
    assert_eq!(first.get("read_many"), Some(&1), "one batch: {first:?}");
    assert_eq!(first.get("read"), None, "no file read alone: {first:?}");

    fs.reset();
    assert!(store.refresh(None).expect("refresh").is_empty());
    assert_eq!(fs.counts(), HashMap::from([("walk", 1)]));

    // One note edited elsewhere: one batch of one file.
    fs.inner
        .write_externally("S/Note 7.md", "Note 7, edited.\n")
        .expect("edit");
    fs.reset();
    let touched = store.refresh(None).expect("refresh");
    assert_eq!(touched.len(), 1);
    let counts = fs.counts();
    assert_eq!(counts.get("walk"), Some(&1), "{counts:?}");
    assert_eq!(counts.get("read_many"), Some(&1), "{counts:?}");
    assert_eq!(counts.get("read"), None, "{counts:?}");
}

/// A filesystem that counts the calls the store makes.
#[derive(Default)]
struct CountingFs {
    inner: MemoryFileSystem,
    calls: std::sync::Mutex<HashMap<&'static str, usize>>,
}

impl CountingFs {
    fn count(&self, name: &'static str) {
        *self.calls.lock().expect("lock").entry(name).or_default() += 1;
    }
    fn counts(&self) -> HashMap<&'static str, usize> {
        self.calls.lock().expect("lock").clone()
    }
    fn reset(&self) {
        self.calls.lock().expect("lock").clear();
    }
}

impl VaultFileSystem for CountingFs {
    fn read_bytes(&self, path: &str) -> std::io::Result<Vec<u8>> {
        self.count("read");
        self.inner.read_bytes(path)
    }
    fn read_many(
        &self,
        paths: &[String],
    ) -> std::io::Result<Vec<pinkha::infrastructure::vault::store::ReadOutcome>> {
        self.count("read_many");
        self.inner.read_many(paths)
    }
    fn write_atomic_if(
        &self,
        path: &str,
        contents: &[u8],
        expected: Option<&pinkha::infrastructure::vault::store::Fingerprint>,
    ) -> std::io::Result<()> {
        self.count("write");
        self.inner.write_atomic_if(path, contents, expected)
    }
    fn create_dir_all(&self, path: &str) -> std::io::Result<()> {
        self.count("create_dir_all");
        self.inner.create_dir_all(path)
    }
    fn list(
        &self,
        dir: &str,
    ) -> std::io::Result<Vec<pinkha::infrastructure::vault::store::DirEntry>> {
        self.count("list");
        self.inner.list(dir)
    }
    fn stat(
        &self,
        path: &str,
    ) -> std::io::Result<Option<pinkha::infrastructure::vault::store::FileStat>> {
        self.count("stat");
        self.inner.stat(path)
    }
    fn walk(
        &self,
        dir: &str,
    ) -> std::io::Result<Vec<pinkha::infrastructure::vault::store::WalkEntry>> {
        self.count("walk");
        self.inner.walk(dir)
    }
    fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
        self.count("rename");
        self.inner.rename(from, to)
    }
    fn move_to_trash(
        &self,
        path: &str,
    ) -> std::io::Result<pinkha::infrastructure::vault::store::fs::TrashOutcome> {
        self.count("move_to_trash");
        self.inner.move_to_trash(path)
    }
    fn remove_empty_dir(&self, path: &str) -> std::io::Result<()> {
        self.count("remove_empty_dir");
        self.inner.remove_empty_dir(path)
    }
}
