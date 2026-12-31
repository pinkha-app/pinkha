//! A vault's safety net through the FFI (PHASE-2-VAULT-APP § 6.3, § 6.4,
//! step R7): snapshots outside the vault, their rotation, « restore missing
//! leaves » and the per-vault launch census. The host is played by
//! `LocalVaultFiles`, over a vault in memory or on disk, so every call
//! crosses the foreign trait as on the iPhone.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use pinkha::ffi::{
    LocalVaultFiles, VaultFiles, VaultIoError, VaultRead, VaultStat, VaultWalkEntry,
};
use pinkha::infrastructure::vault::store::{
    Download, Fingerprint, MemoryFileSystem, StdFileSystem, VaultFileSystem,
};
use pinkha::{
    LibraryCensusFfi, PinkhaApi, PinkhaError, VaultLaunchRecordFfi, VaultLaunchVerdictFfi,
    evaluate_vault_launch,
};
use uuid::Uuid;

/// A host whose reads can be cancelled, as file coordination is when the
/// app is suspended while it waits.
#[derive(Debug)]
struct Host {
    files: LocalVaultFiles<MemoryFileSystem>,
    cancel_reads: AtomicBool,
}

impl Host {
    fn memory(&self) -> &MemoryFileSystem {
        self.files.inner()
    }
}

impl VaultFiles for Host {
    fn read(&self, path: String) -> Result<Vec<u8>, VaultIoError> {
        self.files.read(path)
    }
    fn read_many(&self, paths: Vec<String>) -> Result<Vec<VaultRead>, VaultIoError> {
        if self.cancel_reads.load(Ordering::SeqCst) {
            // One file of the batch: the coordination gave up on it.
            let mut reads = self.files.read_many(paths)?;
            if let Some(last) = reads.last_mut() {
                last.contents = None;
                last.failure = Some(VaultIoError::Cancelled {
                    detail: "suspended".into(),
                });
            }
            return Ok(reads);
        }
        self.files.read_many(paths)
    }
    fn write_atomic(
        &self,
        path: String,
        contents: Vec<u8>,
        expected: Option<String>,
    ) -> Result<(), VaultIoError> {
        self.files.write_atomic(path, contents, expected)
    }
    fn copy_in(&self, source: String, path: String) -> Result<(), VaultIoError> {
        self.files.copy_in(source, path)
    }
    fn copy_out(&self, path: String, destination: String) -> Result<(), VaultIoError> {
        self.files.copy_out(path, destination)
    }
    fn create_dir_all(&self, path: String) -> Result<(), VaultIoError> {
        self.files.create_dir_all(path)
    }
    fn list(&self, dir: String) -> Result<Vec<VaultWalkEntry>, VaultIoError> {
        self.files.list(dir)
    }
    fn walk(&self, dir: String) -> Result<Vec<VaultWalkEntry>, VaultIoError> {
        self.files.walk(dir)
    }
    fn stat(&self, path: String) -> Result<Option<VaultStat>, VaultIoError> {
        self.files.stat(path)
    }
    fn rename(&self, from: String, to: String) -> Result<(), VaultIoError> {
        self.files.rename(from, to)
    }
    fn move_to_trash(&self, path: String) -> Result<Option<String>, VaultIoError> {
        self.files.move_to_trash(path)
    }
    fn remove_empty_dir(&self, path: String) -> Result<(), VaultIoError> {
        self.files.remove_empty_dir(path)
    }
}

struct Vault {
    api: PinkhaApi,
    host: Arc<Host>,
    dir: PathBuf,
}

impl Vault {
    fn open() -> Self {
        let host = Arc::new(Host {
            files: LocalVaultFiles::new(MemoryFileSystem::new()),
            cancel_reads: AtomicBool::new(false),
        });
        let dir = std::env::temp_dir().join(format!("pinkha-vault-backup-{}", Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("Caches")).expect("dir");
        let api = PinkhaApi::open_vault(
            host.clone(),
            ":memory:".to_string(),
            dir.join("Caches").to_string_lossy().into_owned(),
        )
        .expect("open_vault");
        Self { api, host, dir }
    }

    fn files(&self) -> &MemoryFileSystem {
        self.host.memory()
    }

    /// `Snapshots/Vault/<key>/`, as the host passes it.
    fn snapshots(&self) -> String {
        self.dir
            .join("Snapshots/Vault/key")
            .to_string_lossy()
            .into_owned()
    }

    /// Another app takes every file out of the vault.
    fn wipe(&self) {
        for path in self.files().files().into_keys() {
            let _ = self.files().take_externally(&path);
        }
        self.api.refresh_vault(None).expect("refresh");
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn text_block(text: &str) -> String {
    format!(r#"{{"Text":[{{"content":"{text}","styles":[]}}]}}"#)
}

#[test]
fn a_snapshot_holds_what_the_vault_census_counts() {
    let vault = Vault::open();
    let api = &vault.api;
    let shelf = api.create_shelf("Cuisine".into(), None).expect("shelf");
    let pain = api.create_leaf("Pain".into()).expect("leaf");
    api.add_block(pain.clone(), text_block("Farine, eau, sel."))
        .expect("block");
    api.move_leaf_to_shelf(pain, Some(shelf.id))
        .expect("shelve");
    let gone = api.create_leaf("Old".into()).expect("leaf");
    api.delete_leaf(gone).expect("compost");
    api.create_book("Lectures".into()).expect("book");

    let path = api.snapshot_vault(vault.snapshots(), 7).expect("snapshot");
    assert!(path.starts_with(&vault.snapshots()), "outside the vault");
    let name = std::path::Path::new(&path)
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned();
    assert!(
        name.starts_with("vault-") && name.ends_with(".db"),
        "{name}"
    );

    let inspected = api.inspect_vault_snapshot(path.clone()).expect("inspect");
    assert_eq!(inspected.census, api.vault_census().expect("census"));
    assert_eq!(inspected.without_bytes, 0);
    assert!(inspected.files >= 4, "two leaves, a shelf file, a .base");
    assert!(!inspected.created_at.is_empty());
    assert_eq!(
        api.list_vault_snapshots(vault.snapshots()).expect("list"),
        vec![name]
    );
    // Nothing was written in the vault for it.
    assert!(
        vault
            .files()
            .files()
            .keys()
            .all(|p| !p.starts_with(".pinkha/"))
    );
}

#[test]
fn a_placeholder_counts_as_present_but_has_no_bytes() {
    let vault = Vault::open();
    let api = &vault.api;
    api.create_leaf("Cloud".into()).expect("leaf");
    api.create_leaf("Here".into()).expect("leaf");
    vault
        .files()
        .set_download("Cloud.md", Download::NotDownloaded);
    api.refresh_vault(None).expect("refresh");

    let path = api.snapshot_vault(vault.snapshots(), 7).expect("snapshot");
    let inspected = api.inspect_vault_snapshot(path).expect("inspect");
    assert_eq!(inspected.census.live_leaves, 2);
    assert_eq!((inspected.files, inspected.without_bytes), (1, 1));

    let record = api.vault_launch_record("key".into(), true).expect("record");
    assert_eq!(record.census.live_leaves, 2);
    assert_eq!(record.placeholders, 1);
    assert!(record.reachable);
}

/// After a wipe, automatic snapshots keep coming — valid, recent and empty.
/// The rotation must never push the last snapshot with content out: the
/// rule of `snapshot_rotation_never_drops_the_last_snapshot_with_content`,
/// for a vault.
#[test]
fn vault_snapshot_rotation_never_drops_the_last_snapshot_with_content() {
    let vault = Vault::open();
    let api = &vault.api;
    api.create_leaf("The only copy".into()).expect("leaf");
    let healthy = api.snapshot_vault(vault.snapshots(), 2).expect("healthy");

    vault.wipe();
    assert_eq!(api.vault_census().expect("census").live_leaves, 0);
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(1100));
        api.snapshot_vault(vault.snapshots(), 2)
            .expect("empty snapshot");
    }

    let remaining = api.list_vault_snapshots(vault.snapshots()).expect("list");
    let healthy_name = std::path::Path::new(&healthy)
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned();
    assert!(
        remaining.contains(&healthy_name),
        "the last snapshot with content must survive: {remaining:?}"
    );
    assert_eq!(remaining.len(), 3, "the two newest plus the spared one");
}

#[test]
fn the_rotation_leaves_other_files_alone() {
    let vault = Vault::open();
    let api = &vault.api;
    api.create_leaf("Note".into()).expect("leaf");
    let dir = PathBuf::from(vault.snapshots());
    std::fs::create_dir_all(&dir).expect("dir");
    // Someone else's files, and a classic snapshot, in the same folder.
    for name in ["notes.txt", "pinkha-20200101-000000.db", "vault-notes.txt"] {
        std::fs::write(dir.join(name), b"x").expect("file");
    }
    for _ in 0..2 {
        api.snapshot_vault(vault.snapshots(), 1).expect("snapshot");
        std::thread::sleep(std::time::Duration::from_millis(1100));
    }
    for name in ["notes.txt", "pinkha-20200101-000000.db", "vault-notes.txt"] {
        assert!(dir.join(name).exists(), "{name} kept");
    }
    assert_eq!(
        api.list_vault_snapshots(vault.snapshots())
            .expect("list")
            .len(),
        1
    );
}

#[test]
fn a_cancelled_read_abandons_the_snapshot() {
    let vault = Vault::open();
    let api = &vault.api;
    api.create_leaf("A".into()).expect("leaf");
    api.create_leaf("B".into()).expect("leaf");
    let first = api.snapshot_vault(vault.snapshots(), 7).expect("snapshot");

    vault.host.cancel_reads.store(true, Ordering::SeqCst);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let refused = api.snapshot_vault(vault.snapshots(), 1);
    assert!(
        matches!(refused, Err(PinkhaError::Storage { .. })),
        "{refused:?}"
    );
    // No file, and no rotation: the earlier snapshot is still there.
    let listed = api.list_vault_snapshots(vault.snapshots()).expect("list");
    assert_eq!(listed.len(), 1);
    assert!(first.ends_with(&listed[0]));

    // Not even a folder for a snapshot that never was.
    let elsewhere = vault.dir.join("Never").to_string_lossy().into_owned();
    assert!(api.snapshot_vault(elsewhere.clone(), 1).is_err());
    assert!(!std::path::Path::new(&elsewhere).exists());
}

#[test]
fn restore_brings_back_discarded_and_purged_leaves_only() {
    let vault = Vault::open();
    let api = &vault.api;
    let kept = api.create_leaf("Kept".into()).expect("leaf");
    let first = api.create_leaf("First".into()).expect("leaf");
    let second = api.create_leaf("Second".into()).expect("leaf");
    api.add_block(first.clone(), text_block("One."))
        .expect("block");
    let snap = api.snapshot_vault(vault.snapshots(), 7).expect("snapshot");
    let bytes_before = vault.files().files();

    // D9 of § 8.3: two leaves discarded and purged; one edited since.
    for id in [&first, &second] {
        api.delete_leaf(id.clone()).expect("discard");
        api.purge_leaf(id.clone()).expect("purge");
    }
    api.update_leaf_title(kept.clone(), "Kept, renamed".into())
        .expect("edit");
    let edited = vault.files().files();

    let safety = vault.dir.join("Safety").to_string_lossy().into_owned();
    let out = api
        .restore_vault_missing(snap, safety.clone())
        .expect("restore");
    assert_eq!(
        out.restored,
        vec!["First.md".to_string(), "Second.md".to_string()]
    );
    assert!(out.path_taken.is_empty());
    assert_eq!(out.already_present, 1, "Kept, by its id");
    assert_eq!((out.without_bytes, out.damaged), (0, 0));
    assert_eq!(out.census.live_leaves, 3);

    // Every byte of the two is back; the edited leaf is as it was edited.
    let now = vault.files().files();
    for name in ["First.md", "Second.md"] {
        assert_eq!(now.get(name), bytes_before.get(name), "{name}");
    }
    for (path, text) in &edited {
        assert_eq!(now.get(path), Some(text), "{path} untouched");
    }
    // They open again under their own ids.
    assert!(
        api.get_leaf_json(first.clone())
            .expect("first")
            .contains("One.")
    );
    assert!(api.get_leaf_json(second).is_ok());

    // The vault as it was just before was kept, and holds one leaf.
    assert!(out.safety_copy_path.contains("-before-restore"));
    let kept_copy = api
        .inspect_vault_snapshot(out.safety_copy_path.clone())
        .expect("safety copy");
    assert_eq!(kept_copy.census.live_leaves, 1);
    // A second restore from it changes nothing: all three are present.
    let again = api
        .restore_vault_missing(out.safety_copy_path, safety)
        .expect("again");
    assert!(again.restored.is_empty());
    assert_eq!(again.census.live_leaves, 3);
}

#[test]
fn restore_refuses_a_bad_file_and_writes_nothing() {
    let vault = Vault::open();
    let api = &vault.api;
    api.create_leaf("Untouched".into()).expect("leaf");
    let before = vault.files().files();
    let bad = vault.dir.join("bad.db");
    std::fs::write(&bad, b"not a database").expect("write");
    let safety = vault.dir.join("Safety");

    let refused = api.restore_vault_missing(
        bad.to_string_lossy().into_owned(),
        safety.to_string_lossy().into_owned(),
    );
    assert!(matches!(refused, Err(PinkhaError::InvalidOperation { .. })));
    assert!(!safety.exists(), "vetting comes first: no safety copy");
    assert_eq!(vault.files().files(), before);

    // A classic snapshot is not a vault snapshot either.
    let classic = PinkhaApi::new(":memory:".into()).expect("classic");
    classic.create_leaf("x".into()).expect("leaf");
    let classic_snap = classic
        .snapshot_library(vault.dir.join("Classic").to_string_lossy().into_owned(), 1)
        .expect("classic snapshot");
    assert!(api.inspect_vault_snapshot(classic_snap.clone()).is_err());
    assert!(
        api.restore_vault_missing(classic_snap, safety.to_string_lossy().into_owned())
            .is_err()
    );
}

#[test]
fn each_backend_refuses_the_other_ones_safety_net() {
    let vault = Vault::open();
    let snap = vault
        .api
        .snapshot_vault(vault.snapshots(), 1)
        .expect("snapshot");
    let classic = PinkhaApi::new(":memory:".into()).expect("classic");
    let refused = |r: Result<(), PinkhaError>| {
        assert!(
            matches!(r, Err(PinkhaError::InvalidOperation { .. })),
            "{r:?}"
        )
    };
    refused(classic.snapshot_vault(vault.snapshots(), 1).map(|_| ()));
    refused(
        classic
            .restore_vault_missing(snap.clone(), vault.snapshots())
            .map(|_| ()),
    );
    refused(classic.export_vault(vault.snapshots()).map(|_| ()));
    refused(classic.vault_launch_record("k".into(), true).map(|_| ()));
    refused(vault.api.snapshot_library(vault.snapshots(), 1).map(|_| ()));
    refused(vault.api.library_census().map(|_| ()));
    refused(vault.api.snapshot_vault(vault.snapshots(), 0).map(|_| ()));
    // Reading a snapshot file works whatever the backend.
    assert!(classic.inspect_vault_snapshot(snap.clone()).is_ok());
    assert_eq!(
        classic
            .list_vault_snapshots(vault.snapshots())
            .expect("list")
            .len(),
        1
    );
}

#[test]
fn a_snapshot_exports_as_a_folder_and_as_one_file() {
    let vault = Vault::open();
    let api = &vault.api;
    let shelf = api.create_shelf("Cuisine".into(), None).expect("shelf");
    let pain = api.create_leaf("Pain".into()).expect("leaf");
    api.move_leaf_to_shelf(pain, Some(shelf.id))
        .expect("shelve");
    let snap = api.snapshot_vault(vault.snapshots(), 7).expect("snapshot");

    let out = vault.dir.join("Export");
    let written = api
        .export_vault_snapshot(snap, out.to_string_lossy().into_owned())
        .expect("export");
    assert_eq!(written, 2, "the leaf and the shelf file");
    let pain_text = vault.files().read("Cuisine/Pain.md").expect("text");
    assert_eq!(
        std::fs::read_to_string(out.join("Cuisine/Pain.md")).expect("exported"),
        pain_text
    );

    let single = vault.dir.join("share/Library.db");
    std::fs::create_dir_all(single.parent().expect("parent")).expect("dir");
    let size = api
        .export_vault(single.to_string_lossy().into_owned())
        .expect("export one file");
    assert!(size > 0);
    assert_eq!(
        api.inspect_vault_snapshot(single.to_string_lossy().into_owned())
            .expect("inspect")
            .census
            .live_leaves,
        1
    );
}

fn launch(key: &str, leaves: u32, reachable: bool, marker: bool) -> VaultLaunchRecordFfi {
    VaultLaunchRecordFfi {
        vault_key: key.into(),
        reachable,
        container_marker_found: marker,
        census: LibraryCensusFfi {
            live_leaves: leaves,
            composted_leaves: 0,
            live_books: 0,
            live_shelves: 0,
        },
        placeholders: 0,
    }
}

#[test]
fn the_launch_census_is_judged_per_vault() {
    let vault = Vault::open();
    let api = &vault.api;
    api.create_leaf("One".into()).expect("leaf");
    let first = api.vault_launch_record("key".into(), true).expect("record");
    let a = evaluate_vault_launch(None, first.clone());
    assert_eq!(a.verdict, VaultLaunchVerdictFfi::FirstLaunch);
    assert!(a.remember && !a.alarming);

    // The vault wiped from another device.
    vault.wipe();
    let after = api.vault_launch_record("key".into(), true).expect("record");
    let a = evaluate_vault_launch(Some(first.clone()), after);
    assert_eq!(a.verdict, VaultLaunchVerdictFfi::LibraryVanished);
    assert!(a.alarming);

    let reset = evaluate_vault_launch(
        Some(launch("key", 0, true, true)),
        launch("key", 0, true, false),
    );
    assert_eq!(reset.verdict, VaultLaunchVerdictFfi::ContainerReset);
    let lost = evaluate_vault_launch(Some(first.clone()), launch("key", 0, false, true));
    assert_eq!(lost.verdict, VaultLaunchVerdictFfi::VaultUnreachable);
    assert!(!lost.remember);
    let other = evaluate_vault_launch(Some(first), launch("other", 0, true, true));
    assert_eq!(other.verdict, VaultLaunchVerdictFfi::FirstLaunch);
}

/// A snapshot taken while another app rewrites a file holds, for that file,
/// one whole version or the other — never a mix — and its fingerprint is
/// that of the bytes it holds (§ 8.1, R7, integration).
#[test]
fn a_snapshot_taken_during_writes_is_whole_file_by_file() {
    let root = std::env::temp_dir().join(format!("pinkha-vault-race-{}", Uuid::new_v4()));
    let vault_dir = root.join("Library");
    std::fs::create_dir_all(&vault_dir).expect("vault");
    let api = PinkhaApi::open_vault(
        Arc::new(LocalVaultFiles::new(StdFileSystem::with_trash_folder(
            &vault_dir,
            root.join("Trash"),
        ))),
        root.join("index.db").to_string_lossy().into_owned(),
        root.join("Caches").to_string_lossy().into_owned(),
    )
    .expect("open");
    let note = api.create_leaf("Busy".into()).expect("leaf");
    for i in 0..20 {
        api.create_leaf(format!("Still {i}")).expect("leaf");
    }
    api.get_leaf_json(note).expect("load");
    let busy = vault_dir.join("Busy.md");
    let base = std::fs::read_to_string(&busy).expect("text");
    let versions = [
        format!("{base}\n{}\n", "a".repeat(200_000)),
        format!("{base}\n{}\n", "b".repeat(300_000)),
    ];

    let stop = Arc::new(AtomicBool::new(false));
    let writer = {
        let stop = stop.clone();
        let versions = versions.clone();
        let other = StdFileSystem::new(&vault_dir);
        std::thread::spawn(move || {
            let mut i = 0usize;
            while !stop.load(Ordering::SeqCst) {
                let _ = other.write_atomic("Busy.md", &versions[i % 2]);
                i += 1;
            }
        })
    };
    let snaps = root.join("Snapshots").to_string_lossy().into_owned();
    let mut seen = 0;
    for _ in 0..5 {
        let path = api.snapshot_vault(snaps.clone(), 10).expect("snapshot");
        let conn = rusqlite::Connection::open(&path).expect("open snapshot");
        let (bytes, fingerprint): (Vec<u8>, String) = conn
            .query_row(
                "SELECT bytes, fingerprint FROM files WHERE path = 'Busy.md'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("row");
        let text = String::from_utf8(bytes.clone()).expect("utf8");
        assert!(versions.contains(&text) || text == base, "a whole version");
        assert_eq!(fingerprint, Fingerprint::of(&bytes).into_string());
        seen += 1;
        std::thread::sleep(std::time::Duration::from_millis(1050));
    }
    stop.store(true, Ordering::SeqCst);
    writer.join().expect("writer");
    assert_eq!(seen, 5);
    drop(api);
    let _ = std::fs::remove_dir_all(&root);
}

/// The host as file coordination makes it: every port call counted. Each
/// one is a coordinated round trip on iOS, worth 20–300 ms in a backgrounded
/// app whatever the number of files (PHASE-2-VAULT-APP § 7.3).
#[derive(Debug)]
struct Counted {
    files: LocalVaultFiles<MemoryFileSystem>,
    calls: std::sync::Mutex<Vec<&'static str>>,
}

impl Counted {
    fn new() -> Self {
        Self {
            files: LocalVaultFiles::new(MemoryFileSystem::new()),
            calls: std::sync::Mutex::new(Vec::new()),
        }
    }

    fn note(&self, call: &'static str) {
        self.calls.lock().expect("calls").push(call);
    }

    /// The calls since the last `take`, sorted.
    fn take(&self) -> Vec<&'static str> {
        let mut calls = std::mem::take(&mut *self.calls.lock().expect("calls"));
        calls.sort_unstable();
        calls
    }
}

impl VaultFiles for Counted {
    fn read(&self, path: String) -> Result<Vec<u8>, VaultIoError> {
        self.note("read");
        self.files.read(path)
    }
    fn read_many(&self, paths: Vec<String>) -> Result<Vec<VaultRead>, VaultIoError> {
        self.note("read_many");
        self.files.read_many(paths)
    }
    fn write_atomic(
        &self,
        path: String,
        contents: Vec<u8>,
        expected: Option<String>,
    ) -> Result<(), VaultIoError> {
        self.note("write_atomic");
        self.files.write_atomic(path, contents, expected)
    }
    fn copy_in(&self, source: String, path: String) -> Result<(), VaultIoError> {
        self.note("copy_in");
        self.files.copy_in(source, path)
    }
    fn copy_out(&self, path: String, destination: String) -> Result<(), VaultIoError> {
        self.note("copy_out");
        self.files.copy_out(path, destination)
    }
    fn create_dir_all(&self, path: String) -> Result<(), VaultIoError> {
        self.note("create_dir_all");
        self.files.create_dir_all(path)
    }
    fn list(&self, dir: String) -> Result<Vec<VaultWalkEntry>, VaultIoError> {
        self.note("list");
        self.files.list(dir)
    }
    fn walk(&self, dir: String) -> Result<Vec<VaultWalkEntry>, VaultIoError> {
        self.note("walk");
        self.files.walk(dir)
    }
    fn stat(&self, path: String) -> Result<Option<VaultStat>, VaultIoError> {
        self.note("stat");
        self.files.stat(path)
    }
    fn rename(&self, from: String, to: String) -> Result<(), VaultIoError> {
        self.note("rename");
        self.files.rename(from, to)
    }
    fn move_to_trash(&self, path: String) -> Result<Option<String>, VaultIoError> {
        self.note("move_to_trash");
        self.files.move_to_trash(path)
    }
    fn remove_empty_dir(&self, path: String) -> Result<(), VaultIoError> {
        self.note("remove_empty_dir");
        self.files.remove_empty_dir(path)
    }
}

/// The performance guard of the automatic snapshot, without a clock (#467):
/// what it costs is counted in port calls, and the count does not grow with
/// the vault. One walk and one batch read; what changed elsewhere since the
/// index last looked adds the refresh's own batches — never a call per file.
#[test]
fn a_snapshot_crosses_to_the_host_a_fixed_number_of_times() {
    let mut after_changes = Vec::new();
    for leaves in [3usize, 60] {
        let host = Arc::new(Counted::new());
        let dir = std::env::temp_dir().join(format!("pinkha-vault-calls-{}", Uuid::new_v4()));
        let api = PinkhaApi::open_vault(
            host.clone(),
            ":memory:".to_string(),
            dir.join("Caches").to_string_lossy().into_owned(),
        )
        .expect("open_vault");
        let shelf = api.create_shelf("Shelf".into(), None).expect("shelf");
        for i in 0..leaves {
            let leaf = api.create_leaf(format!("Leaf {i}")).expect("leaf");
            api.add_block(leaf.clone(), text_block("Some text."))
                .expect("block");
            if i % 2 == 0 {
                api.move_leaf_to_shelf(leaf, Some(shelf.id.clone()))
                    .expect("shelve");
            }
        }
        api.refresh_vault(None).expect("caught up");
        let snapshots = dir.join("Snapshots").to_string_lossy().into_owned();

        host.take();
        api.snapshot_vault(snapshots.clone(), 7).expect("snapshot");
        assert_eq!(
            host.take(),
            ["read_many", "walk"],
            "{leaves} leaves, nothing changed"
        );

        // Another app edits a few files: the refresh reads them in
        // batches, within the same walk.
        for i in 0..3 {
            let path = if i % 2 == 0 {
                format!("Shelf/Leaf {i}.md")
            } else {
                format!("Leaf {i}.md")
            };
            host.files
                .inner()
                .write_externally(&path, &format!("Changed elsewhere {i}.\n"))
                .expect("edit");
        }
        std::thread::sleep(std::time::Duration::from_millis(1050));
        api.snapshot_vault(snapshots, 7).expect("snapshot");
        let calls = host.take();
        assert_eq!(
            calls
                .iter()
                .filter(|c| **c != "read_many")
                .collect::<Vec<_>>(),
            [&"walk"],
            "{leaves} leaves, three changed elsewhere: {calls:?}"
        );
        after_changes.push(calls);
        drop(api);
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert_eq!(
        after_changes[0], after_changes[1],
        "as many calls for 60 leaves as for 3"
    );
}
