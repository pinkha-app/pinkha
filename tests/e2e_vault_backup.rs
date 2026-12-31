//! End to end (PHASE-2-VAULT-APP § 6.3, § 8.1, step R7): a vault on disk is
//! snapshotted, then wiped — its folder thrown away whole, as the Finder
//! does on another device — and « restore missing leaves » brings every
//! byte back, by id, without overwriting the one file written since at a
//! place it used to hold. The launch census says the vault vanished.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pinkha::ffi::{
    LocalVaultFiles, VaultFiles, VaultIoError, VaultRead, VaultStat, VaultWalkEntry,
};
use pinkha::infrastructure::vault::store::StdFileSystem;
use pinkha::{PinkhaApi, VaultLaunchVerdictFfi, evaluate_vault_launch};
use uuid::Uuid;

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("pinkha-e2e-vault-backup-{}", Uuid::new_v4()));
        for dir in [
            "Library",
            "Vaults/key",
            "Caches/key",
            "Trash",
            "Snapshots/Vault/key",
        ] {
            std::fs::create_dir_all(root.join(dir)).expect("folder");
        }
        Self(root)
    }

    fn library(&self) -> PathBuf {
        self.0.join("Library")
    }

    fn open_vault(&self) -> PinkhaApi {
        let files = Arc::new(LocalVaultFiles::new(StdFileSystem::with_trash_folder(
            self.library(),
            self.0.join("Trash"),
        )));
        PinkhaApi::open_vault(
            files,
            self.0
                .join("Vaults/key/index.db")
                .to_string_lossy()
                .into_owned(),
            self.0.join("Caches/key").to_string_lossy().into_owned(),
        )
        .expect("open_vault")
    }

    fn snapshots(&self) -> String {
        self.0
            .join("Snapshots/Vault/key")
            .to_string_lossy()
            .into_owned()
    }

    /// The whole vault folder goes to a trash folder, and an empty one takes
    /// its place: what a folder thrown away elsewhere looks like here.
    fn wipe(&self) {
        let thrown = self
            .0
            .join("Trash")
            .join(format!("Library {}", Uuid::new_v4()));
        std::fs::rename(self.library(), thrown).expect("thrown away");
        std::fs::create_dir_all(self.library()).expect("an empty vault");
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Every file of a folder, by path relative to it, with its bytes.
fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).expect("dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .expect("inside")
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, std::fs::read(&path).expect("bytes"));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn text_block(text: &str) -> String {
    format!(r#"{{"Text":[{{"content":"{text}","styles":[]}}]}}"#)
}

#[test]
fn a_wiped_vault_comes_back_from_its_snapshot_byte_for_byte() {
    let sandbox = Sandbox::new();
    let api = sandbox.open_vault();

    // A vault worth having: shelves, a book with rows, a leaf in the
    // compost, and a note Obsidian wrote without an id.
    let cuisine = api.create_shelf("Cuisine".into(), None).expect("shelf");
    let pains = api
        .create_shelf("Pains".into(), Some(cuisine.id.clone()))
        .expect("shelf");
    let pain = api.create_leaf("Pain".into()).expect("leaf");
    api.add_block(pain.clone(), text_block("Farine, eau, sel."))
        .expect("block");
    api.move_leaf_to_shelf(pain.clone(), Some(pains.id.clone()))
        .expect("shelve");
    let journal = api.create_leaf("Journal".into()).expect("leaf");
    api.add_block(journal.clone(), text_block("Sept ans d'écrits."))
        .expect("block");
    let book = api.create_book("Lectures".into()).expect("book");
    let rows: Vec<String> = ["Piranesi", "Jonathan Strange"]
        .iter()
        .map(|t| {
            api.create_leaf_in_book(book.clone(), (*t).into(), "{}".into())
                .expect("row")
        })
        .collect();
    let old = api.create_leaf("Brouillon".into()).expect("leaf");
    api.delete_leaf(old.clone()).expect("compost");
    std::fs::write(
        sandbox.library().join("Obsidian.md"),
        "Écrit dans Obsidian.\n",
    )
    .expect("obsidian note");
    // Not part of a snapshot: Obsidian's settings, an image.
    std::fs::create_dir_all(sandbox.library().join(".obsidian")).expect("obsidian");
    std::fs::write(sandbox.library().join(".obsidian/app.json"), "{}").expect("settings");
    api.refresh_vault(None).expect("refresh");

    let before = tree(&sandbox.library());
    let census_before = api.vault_census().expect("census");
    let snapshot_before = api.library_snapshot().expect("library");
    let launch_before = api
        .vault_launch_record("key".into(), true)
        .expect("launch record");
    let snap = api
        .snapshot_vault(sandbox.snapshots(), 7)
        .expect("snapshot");
    assert_eq!(
        api.inspect_vault_snapshot(snap.clone())
            .expect("inspect")
            .census,
        census_before
    );
    drop(api);

    // The loss. Then, at the next launch, the app writes one new note — at
    // the very place the journal used to live.
    sandbox.wipe();
    let api = sandbox.open_vault();
    let launch_after = api
        .vault_launch_record("key".into(), true)
        .expect("launch record");
    let verdict = evaluate_vault_launch(Some(launch_before), launch_after);
    assert_eq!(verdict.verdict, VaultLaunchVerdictFfi::LibraryVanished);
    assert!(verdict.alarming);
    std::fs::write(sandbox.library().join("Journal.md"), "Une autre note.\n").expect("a new note");
    api.refresh_vault(None).expect("refresh");

    let safety = sandbox
        .0
        .join("Snapshots/Vault/key")
        .to_string_lossy()
        .into_owned();
    let out = api
        .restore_vault_missing(snap, safety)
        .expect("restore missing leaves");
    assert_eq!(out.path_taken, vec!["Journal.md".to_string()]);
    assert_eq!((out.damaged, out.without_bytes), (0, 0));

    // Every byte is back, except at the one place now taken — which kept
    // the new note, untouched.
    let after = tree(&sandbox.library());
    for (path, bytes) in &before {
        if path.starts_with(".obsidian/") {
            continue;
        }
        if path == "Journal.md" {
            assert_eq!(
                after.get(path).map(Vec::as_slice),
                Some(&b"Une autre note.\n"[..])
            );
            continue;
        }
        assert_eq!(
            after.get(path),
            Some(bytes),
            "{path} restored byte for byte"
        );
    }
    assert!(
        !after.contains_key(".obsidian/app.json"),
        "not in a snapshot"
    );
    assert!(
        after.keys().all(|p| !p.starts_with(".pinkha/restore/")),
        "no staging file left: {after:?}"
    );

    // And by id: every leaf, book and shelf is the one it was.
    for id in std::iter::once(&pain).chain(rows.iter()) {
        assert!(api.get_leaf_json(id.clone()).is_ok(), "{id}");
    }
    assert!(api.get_book_json(book).is_ok());
    let snapshot_after = api.library_snapshot().expect("library");
    let ids = |s: &pinkha::LibrarySnapshotFfi| {
        let mut ids: Vec<String> = s.all_leaves.iter().map(|l| l.id.clone()).collect();
        ids.sort();
        ids
    };
    let mut expected: Vec<String> = ids(&snapshot_before)
        .into_iter()
        .filter(|id| *id != journal)
        .collect();
    expected.sort();
    let mut found = ids(&snapshot_after);
    found.retain(|id| *id != journal);
    // The new note at Journal.md takes a provisional id of its own.
    assert!(found.len() > expected.len());
    for id in &expected {
        assert!(found.contains(id), "{id} back");
    }
    let shelves: Vec<String> = snapshot_after
        .shelves
        .iter()
        .map(|s| s.id.clone())
        .collect();
    assert!(shelves.contains(&cuisine.id) && shelves.contains(&pains.id));
    let compost = api.list_deleted_leaves().expect("compost");
    assert_eq!(compost.len(), 1);
    assert_eq!(compost[0].id, old, "back in the compost, as it was");
    // The journal could not come back to its place: the snapshot still has
    // it, and exporting the snapshot as a folder gives it back to the user.
    let export = sandbox.0.join("Export");
    let snaps = api.list_vault_snapshots(sandbox.snapshots()).expect("list");
    let original = snaps
        .iter()
        .find(|n| !n.contains("before-restore"))
        .expect("the original snapshot");
    api.export_vault_snapshot(
        sandbox
            .0
            .join("Snapshots/Vault/key")
            .join(original)
            .to_string_lossy()
            .into_owned(),
        export.to_string_lossy().into_owned(),
    )
    .expect("export");
    assert_eq!(
        std::fs::read(export.join("Journal.md")).expect("journal"),
        before["Journal.md"]
    );

    // The restore itself is undoable: the vault as it was just before (the
    // one new note) is a snapshot of its own.
    let kept = api
        .inspect_vault_snapshot(out.safety_copy_path)
        .expect("safety copy");
    assert_eq!(kept.census.live_leaves, 1);

    // Survives a reopen: the restore went to the files, not to the index.
    drop(api);
    let api = sandbox.open_vault();
    assert_eq!(api.vault_census().expect("census").live_books, 1);
    assert!(api.get_leaf_json(pain).expect("pain").contains("Farine"));
}

/// The host on disk, every port call timed: what § 7.3 measures.
#[derive(Debug)]
struct Timed {
    files: LocalVaultFiles<StdFileSystem>,
    calls: std::sync::Mutex<Vec<(&'static str, std::time::Duration)>>,
}

impl Timed {
    fn time<T>(&self, call: &'static str, run: impl FnOnce() -> T) -> T {
        let started = std::time::Instant::now();
        let out = run();
        self.calls
            .lock()
            .expect("calls")
            .push((call, started.elapsed()));
        out
    }
}

impl VaultFiles for Timed {
    fn read(&self, path: String) -> Result<Vec<u8>, VaultIoError> {
        self.time("read", || self.files.read(path))
    }
    fn read_many(&self, paths: Vec<String>) -> Result<Vec<VaultRead>, VaultIoError> {
        self.time("read_many", || self.files.read_many(paths))
    }
    fn write_atomic(
        &self,
        path: String,
        contents: Vec<u8>,
        expected: Option<String>,
    ) -> Result<(), VaultIoError> {
        self.time("write_atomic", || {
            self.files.write_atomic(path, contents, expected)
        })
    }
    fn copy_in(&self, source: String, path: String) -> Result<(), VaultIoError> {
        self.time("copy_in", || self.files.copy_in(source, path))
    }
    fn copy_out(&self, path: String, destination: String) -> Result<(), VaultIoError> {
        self.time("copy_out", || self.files.copy_out(path, destination))
    }
    fn create_dir_all(&self, path: String) -> Result<(), VaultIoError> {
        self.time("create_dir_all", || self.files.create_dir_all(path))
    }
    fn list(&self, dir: String) -> Result<Vec<VaultWalkEntry>, VaultIoError> {
        self.time("list", || self.files.list(dir))
    }
    fn walk(&self, dir: String) -> Result<Vec<VaultWalkEntry>, VaultIoError> {
        self.time("walk", || self.files.walk(dir))
    }
    fn stat(&self, path: String) -> Result<Option<VaultStat>, VaultIoError> {
        self.time("stat", || self.files.stat(path))
    }
    fn rename(&self, from: String, to: String) -> Result<(), VaultIoError> {
        self.time("rename", || self.files.rename(from, to))
    }
    fn move_to_trash(&self, path: String) -> Result<Option<String>, VaultIoError> {
        self.time("move_to_trash", || self.files.move_to_trash(path))
    }
    fn remove_empty_dir(&self, path: String) -> Result<(), VaultIoError> {
        self.time("remove_empty_dir", || self.files.remove_empty_dir(path))
    }
}

/// § 7.3 on disk, 5 leaves then 2,500 in 25 shelves: the automatic
/// snapshot's time and its port calls. Run by hand with
/// `cargo test --release --test e2e_vault_backup -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run by hand, in release"]
fn measure_vault_snapshot() {
    for (shelves, per_shelf) in [(1usize, 5usize), (25, 100)] {
        let sandbox = Sandbox::new();
        for shelf in 0..shelves {
            for leaf in 0..per_shelf {
                let mut body = format!(
                    "---\nid: {}\ncreated: 2026-01-01T10:00:00Z\n---\n\n# Note {leaf}\n\n",
                    Uuid::new_v4()
                );
                for paragraph in 0..12 {
                    body.push_str(&format!(
                        "Paragraphe {paragraph}, avec un lien vers [[Note {shelf}-{}]].\n\n- [ ] une tâche\n\n",
                        (leaf + paragraph) % per_shelf
                    ));
                }
                let path = sandbox
                    .library()
                    .join(format!("Étagère {shelf}/Note {shelf}-{leaf}.md"));
                std::fs::create_dir_all(path.parent().expect("folder")).expect("folder");
                std::fs::write(path, body).expect("note");
            }
        }
        let host = Arc::new(Timed {
            files: LocalVaultFiles::new(StdFileSystem::with_trash_folder(
                sandbox.library(),
                sandbox.0.join("Trash"),
            )),
            calls: std::sync::Mutex::new(Vec::new()),
        });
        let api = PinkhaApi::open_vault(
            host.clone(),
            sandbox
                .0
                .join("Vaults/key/index.db")
                .to_string_lossy()
                .into_owned(),
            sandbox.0.join("Caches/key").to_string_lossy().into_owned(),
        )
        .expect("open_vault");
        for round in 0..9 {
            // One file name per second, and the rotation (keep 7) runs from
            // the eighth on.
            std::thread::sleep(std::time::Duration::from_millis(1050));
            host.calls.lock().expect("calls").clear();
            let started = std::time::Instant::now();
            api.snapshot_vault(sandbox.snapshots(), 7)
                .expect("snapshot");
            let total = started.elapsed();
            eprintln!(
                "{} leaves, round {round}: {total:?}, port {:?}",
                shelves * per_shelf,
                host.calls.lock().expect("calls")
            );
        }
    }
}
