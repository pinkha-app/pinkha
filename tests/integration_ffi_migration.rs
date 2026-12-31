//! The migration to a vault through the FFI (PINKHA-CLOUD § 4), as the app
//! calls it: a classic `PinkhaApi`, the destination behind the foreign
//! trait, a synthetic library with every block kind, every property type,
//! nesting, the compost, covers, images and a verse.

mod vault_support;

use std::sync::Arc;

use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::{StdFileSystem, VaultFileSystem};
use pinkha::{
    MigrationDestinationFfi, MigrationSourcesFfi, PinkhaApi, VaultFiles, VaultIoError, VaultRead,
    VaultStat, VaultWalkEntry,
};
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;
use vault_support::migration_library::{self, COVER, IMAGE, SyntheticLibrary};

struct Run {
    library: SyntheticLibrary,
    api: PinkhaApi,
    vault: std::path::PathBuf,
    host: Arc<LocalVaultFiles<StdFileSystem>>,
}

impl Run {
    fn new() -> Self {
        let library = migration_library::build();
        let api = PinkhaApi::new(library.db.to_string_lossy().into_owned()).expect("classic api");
        let vault = library.dir.join("Vault");
        std::fs::create_dir_all(&vault).expect("vault folder");
        let host = Arc::new(LocalVaultFiles::new(StdFileSystem::new(&vault)));
        Self {
            library,
            api,
            vault,
            host,
        }
    }

    fn sources(&self) -> MigrationSourcesFfi {
        MigrationSourcesFfi {
            snapshot_dir: self.dir("Snapshots"),
            covers_dir: self.library.covers.to_string_lossy().into_owned(),
            images_dir: self.library.images.to_string_lossy().into_owned(),
        }
    }

    fn dir(&self, name: &str) -> String {
        self.library.dir.join(name).to_string_lossy().into_owned()
    }

    fn migrate(&self) -> Result<pinkha::MigrationReportFfi, pinkha::PinkhaError> {
        self.api.migrate_library_to_vault(
            self.host.clone(),
            self.dir("index.sqlite"),
            self.dir("Caches"),
            self.sources(),
            None,
        )
    }
}

fn sha(path: &std::path::Path) -> String {
    let bytes = std::fs::read(path).expect("read");
    pinkha::infrastructure::vault::store::Fingerprint::of(&bytes).into_string()
}

#[test]
fn a_synthetic_library_migrates_clean_through_the_ffi() {
    let run = Run::new();
    assert_eq!(
        run.api
            .migration_destination_state(run.host.clone())
            .expect("state"),
        MigrationDestinationFfi::Empty
    );
    let before = sha(&run.library.db);
    let report = run.migrate().expect("migration");
    assert!(report.clean, "{}", report.text);
    assert!(!report.resumed);

    // The classic library is read, never written.
    assert_eq!(sha(&run.library.db), before);

    // Counts: what the library held, what the vault holds.
    assert_eq!(report.source.live_shelves, 2);
    assert_eq!(report.source.composted_shelves, 1);
    assert_eq!(report.source.live_books, 2);
    assert_eq!(report.source.composted_books, 1);
    assert_eq!(report.source.composted_leaves, 1);
    assert_eq!(report.vault.live_shelves, report.source.live_shelves);
    assert_eq!(report.vault.composted_shelves, 1);
    assert_eq!(report.vault.live_books, 2);
    assert_eq!(report.vault.composted_books, 1);
    // The tabular row became a leaf; the live leaf of the discarded book's
    // row stays live, and a row leaf links to it from inside that book.
    assert_eq!(report.vault.live_leaves, report.source.live_leaves + 1);
    assert_eq!(report.vault.composted_leaves, 2);
    assert_eq!(report.assets.copied, 2);
    assert_eq!(report.assets.missing, 0);

    let codes: Vec<&str> = report
        .normalisations
        .iter()
        .map(|n| n.code.as_str())
        .collect();
    for code in [
        "N1",
        "N4",
        "N9",
        "N11",
        "M-page-link-column",
        "M-reserved-column",
        "M-tabular-row",
        "M-entry-id",
        "M-shelf-cleared",
    ] {
        assert!(codes.contains(&code), "{code} missing from {codes:?}");
    }

    // The snapshot came first, beside the other snapshots, and is whole.
    let snapshots: Vec<String> = std::fs::read_dir(run.dir("Snapshots"))
        .expect("snapshots")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(snapshots.len(), 1, "{snapshots:?}");
    assert!(snapshots[0].starts_with("pinkha-") && snapshots[0].ends_with("-before-vault.db"));
    let census = run
        .api
        .inspect_snapshot(report.snapshot_path.clone())
        .expect("census");
    assert_eq!(census.live_books, 2);

    // Pictures copied, not moved.
    assert!(run.vault.join("_assets").join(COVER).is_file());
    assert!(run.vault.join("_assets").join(IMAGE).is_file());
    assert!(run.library.covers.join(COVER).is_file());

    // The report says nothing of the content.
    for title in [
        "Every block",
        "Dune",
        "Sourdough",
        "Frank Herbert",
        "Kitchen",
    ] {
        assert!(!report.text.contains(title), "{title} in the report");
    }

    // Done: the folder now says so, and a second run refuses.
    assert_eq!(
        run.api
            .migration_destination_state(run.host.clone())
            .expect("state"),
        MigrationDestinationFfi::Migrated
    );
    assert!(run.migrate().is_err());
}

#[test]
fn the_vault_opens_with_the_library_it_was_given() {
    let run = Run::new();
    let classic = run.api.library_snapshot().expect("classic snapshot");
    let report = run.migrate().expect("migration");
    assert!(report.clean, "{}", report.text);
    let vault = PinkhaApi::open_vault(run.host.clone(), run.dir("index.sqlite"), run.dir("Caches"))
        .expect("open vault");
    let opened = vault.library_snapshot().expect("vault snapshot");
    // The tabular row is one more leaf; nothing else changes.
    assert_eq!(opened.all_leaves.len(), classic.all_leaves.len() + 1);
    assert_eq!(opened.books.len(), classic.books.len());
    // The discarded shelf's leaf was at the root, and stays there.
    assert_eq!(opened.shelves.len(), classic.shelves.len());
    let ids = |metas: &[pinkha::LeafMetaFfi]| {
        let mut ids: Vec<String> = metas.iter().map(|m| m.id.clone()).collect();
        ids.sort();
        ids
    };
    let classic_roots = ids(&classic.root_leaves);
    let vault_roots = ids(&opened.root_leaves);
    for id in &classic_roots {
        assert!(vault_roots.contains(id), "root leaf {id} left the root");
    }
    // The page with every block reads back with all of them.
    let page = classic
        .all_leaves
        .iter()
        .find(|m| m.title_plain.starts_with("Every block"))
        .expect("page");
    let json = vault.get_leaf_json(page.id.clone()).expect("page json");
    let leaf: pinkha::domain::leaf::Leaf = serde_json::from_str(&json).expect("leaf");
    assert_eq!(leaf.blocks.len(), 23);
    assert!(leaf.blocks.iter().any(|b| matches!(
        &b.content,
        pinkha::domain::leaf::BlockContent::Verse {
            passage: Some(_),
            ..
        }
    )));
}

#[test]
fn a_video_is_copied_beside_the_pictures() {
    let run = Run::new();
    let name = "River walk-1f3a9c02.mov";
    let bytes: Vec<u8> = (0..3_000_000_u32).map(|n| (n % 251) as u8).collect();
    std::fs::write(run.library.images.join(name), &bytes).expect("video");
    let id = run.api.create_leaf("Walk".into()).expect("leaf");
    let block = format!(r#"{{"Video":{{"file":"{name}","width":"Medium"}}}}"#);
    run.api.add_block(id.clone(), block).expect("block");

    let report = run.migrate().expect("migration");
    assert!(report.clean, "{}", report.text);
    let copy = run.vault.join("_assets").join(name);
    assert_eq!(std::fs::read(copy).expect("copied"), bytes);
    let folder = std::fs::read_dir(run.vault.join("_assets")).expect("assets");
    assert_eq!(
        folder.count() as u32,
        report.assets.copied,
        "nothing left over"
    );
    let written = std::fs::read_to_string(run.vault.join("Walk.md")).expect("leaf file");
    assert!(
        written.contains(&format!("![[_assets/{name}|480]]")),
        "{written}"
    );
}

#[test]
fn a_folder_with_other_files_is_refused_before_any_snapshot() {
    let run = Run::new();
    StdFileSystem::new(&run.vault)
        .write_atomic("Mine.md", "# mine\n")
        .expect("write");
    assert_eq!(
        run.api
            .migration_destination_state(run.host.clone())
            .expect("state"),
        MigrationDestinationFfi::NotEmpty
    );
    assert!(run.migrate().is_err());
    assert!(!std::path::Path::new(&run.dir("Snapshots")).exists());
    let files: Vec<_> = std::fs::read_dir(&run.vault)
        .expect("vault")
        .filter_map(|e| e.ok())
        .collect();
    assert_eq!(files.len(), 1, "nothing written");
}

#[test]
fn an_obsidian_vault_is_accepted_and_its_settings_left_alone() {
    let run = Run::new();
    let fs = StdFileSystem::new(&run.vault);
    fs.write_atomic(
        ".obsidian/app.json",
        "{\"attachmentFolderPath\":\"_assets\"}",
    )
    .expect("obsidian");
    assert_eq!(
        run.api
            .migration_destination_state(run.host.clone())
            .expect("state"),
        MigrationDestinationFfi::ObsidianOnly
    );
    let report = run.migrate().expect("migration");
    assert!(report.clean, "{}", report.text);
    assert_eq!(
        fs.read(".obsidian/app.json").expect("kept"),
        "{\"attachmentFolderPath\":\"_assets\"}"
    );
}

#[test]
fn a_vault_api_refuses_to_migrate() {
    let run = Run::new();
    let vault = PinkhaApi::open_vault(
        Arc::new(LocalVaultFiles::new(
            pinkha::infrastructure::vault::store::MemoryFileSystem::new(),
        )),
        ":memory:".into(),
        run.dir(&format!("cache-{}", Uuid::new_v4())),
    )
    .expect("vault api");
    let refused = vault.migrate_library_to_vault(
        run.host.clone(),
        run.dir("index.sqlite"),
        run.dir("Caches"),
        run.sources(),
        None,
    );
    assert!(refused.is_err());
}

/// An iPhone's file listing: names come back decomposed (NFD).
#[derive(Debug)]
struct Decomposing(Arc<LocalVaultFiles<StdFileSystem>>);

fn decomposed(mut entries: Vec<VaultWalkEntry>) -> Vec<VaultWalkEntry> {
    for entry in &mut entries {
        entry.path = entry.path.nfd().collect();
    }
    entries
}

#[rustfmt::skip]
impl VaultFiles for Decomposing {
    fn read(&self, p: String) -> Result<Vec<u8>, VaultIoError> { self.0.read(p) }
    fn read_many(&self, p: Vec<String>) -> Result<Vec<VaultRead>, VaultIoError> { self.0.read_many(p) }
    fn write_atomic(&self, p: String, c: Vec<u8>, f: Option<String>) -> Result<(), VaultIoError> { self.0.write_atomic(p, c, f) }
    fn copy_in(&self, s: String, p: String) -> Result<(), VaultIoError> { self.0.copy_in(s, p) }
    fn copy_out(&self, p: String, d: String) -> Result<(), VaultIoError> { self.0.copy_out(p, d) }
    fn create_dir_all(&self, p: String) -> Result<(), VaultIoError> { self.0.create_dir_all(p) }
    fn list(&self, d: String) -> Result<Vec<VaultWalkEntry>, VaultIoError> { self.0.list(d).map(decomposed) }
    fn walk(&self, d: String) -> Result<Vec<VaultWalkEntry>, VaultIoError> { self.0.walk(d).map(decomposed) }
    fn stat(&self, p: String) -> Result<Option<VaultStat>, VaultIoError> { self.0.stat(p) }
    fn rename(&self, a: String, b: String) -> Result<(), VaultIoError> { self.0.rename(a, b) }
    fn move_to_trash(&self, p: String) -> Result<Option<String>, VaultIoError> { self.0.move_to_trash(p) }
    fn remove_empty_dir(&self, p: String) -> Result<(), VaultIoError> { self.0.remove_empty_dir(p) }
}

/// Found on a real iPhone (2026-12-31): 93 names « did not read back
/// identical », all accented — file, folder and `.base` names came back
/// decomposed and became titles as they were.
#[test]
fn accented_names_listed_decomposed_migrate_clean() {
    let run = Run::new();
    run.api.create_leaf("Genèse élevée".into()).expect("leaf");
    run.api.create_shelf("Étagère".into(), None).expect("shelf");
    let book = run.api.create_book("Été".into()).expect("book");
    run.api
        .create_leaf_in_book(book, "Première année".into(), "{}".into())
        .expect("row");

    let report = run
        .api
        .migrate_library_to_vault(
            Arc::new(Decomposing(run.host.clone())),
            run.dir("index.sqlite"),
            run.dir("Caches"),
            run.sources(),
            None,
        )
        .expect("migration");
    assert!(report.clean, "{}", report.text);
}
