//! End to end on a vault on disk: the use cases build a library, and a
//! second store opened on the same folder with a **new, empty index** reads
//! the same library back — the index is only a cache of the files
//! (PINKHA-CLOUD § 2).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::FixedOffset;
use pinkha::application::book_repository::BookRepository;
use pinkha::application::book_use_cases;
use pinkha::application::repository::LeafRepository;
use pinkha::application::shelf_repository::ShelfRepository;
use pinkha::application::use_cases;
use pinkha::domain::book::{Property, PropertyType, PropertyValue};
use pinkha::domain::leaf::{BlockContent, InlineText};
use pinkha::infrastructure::no_op_unit_of_work::NoOpUnitOfWork;
use pinkha::infrastructure::vault::store::{MarkdownVaultStore, StdFileSystem};
use uuid::Uuid;

struct TempVault(PathBuf);

impl TempVault {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("pinkha-e2e-vault-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).expect("vault folder");
        Self(root)
    }

    fn open(&self, index: &Path) -> MarkdownVaultStore {
        MarkdownVaultStore::open(
            Arc::new(StdFileSystem::with_trash_folder(
                &self.0,
                self.0.with_extension("trash"),
            )),
            &index.to_string_lossy(),
            Box::new(FixedOffset::east_opt(3600).expect("offset")),
        )
        .expect("open")
    }

    /// Every file under the vault, path → bytes.
    fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).expect("dir").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, root, out);
                } else {
                    let key = path
                        .strip_prefix(root)
                        .expect("inside")
                        .to_string_lossy()
                        .into_owned();
                    out.insert(key, std::fs::read(&path).expect("file"));
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.0, &self.0, &mut out);
        out
    }
}

impl Drop for TempVault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn runs(text: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: text.to_string(),
        styles: vec![],
    }]
}

fn plain(runs: &[InlineText]) -> String {
    runs.iter().map(|r| r.content.as_str()).collect()
}

#[test]
fn a_library_built_by_the_use_cases_reads_back_from_its_files_alone() {
    let vault = TempVault::new();
    let index = std::env::temp_dir().join(format!("pinkha-e2e-index-{}.db", Uuid::new_v4()));
    let store = vault.open(&index);
    let uow = NoOpUnitOfWork::new(&store, &store, &store);

    // A shelf with a leaf and its sub-page.
    let shelf = use_cases_shelf(&uow);
    let pain = use_cases::create_leaf(&uow, "Pain").expect("leaf");
    use_cases::add_block(&uow, pain.id, BlockContent::Text(runs("Farine, eau, sel.")))
        .expect("block");
    store.move_to_shelf(pain.id, Some(shelf)).expect("file");
    let mut levain = LeafRepository::load(&store, pain.id).expect("load");
    levain.id = Uuid::new_v4();
    levain.title = runs("Levain");
    levain.blocks.clear();
    levain.parent_leaf_id = Some(pain.id);
    LeafRepository::save(&store, &levain).expect("sub-page");

    // A book with two rows, one renamed through its Title, then a column renamed.
    let book = book_use_cases::create_book(
        &uow,
        runs("Lectures"),
        vec![
            Property::new("Titre", PropertyType::Title),
            Property::new("Pages", PropertyType::Number),
        ],
    )
    .expect("book");
    let pages = book.properties[1].id;
    let (dune, dune_row) = use_cases::create_leaf_in_book(
        &uow,
        book.id,
        "Dune",
        HashMap::from([(pages, PropertyValue::Number(412.0))]),
    )
    .expect("row");
    let title = book.properties[0].id;
    use_cases::update_entry_propagating_title(
        &uow,
        book.id,
        dune_row,
        HashMap::from([
            (title, PropertyValue::Title(runs("Dune (1965)"))),
            (pages, PropertyValue::Number(412.0)),
        ]),
    )
    .expect("rename row");
    book_use_cases::rename_property(&uow, book.id, pages, "Nombre de pages")
        .expect("rename column");

    // A leaf discarded to the compost.
    let gone = use_cases::create_leaf(&uow, "Brouillon").expect("leaf");
    use_cases::delete_leaf(&uow, gone.id).expect("discard");

    let files = vault.snapshot();
    assert!(
        files.contains_key("Recettes/.pinkha.yaml"),
        "{:?}",
        files.keys()
    );
    assert!(files.contains_key("Recettes/Pain.md"));
    assert!(files.contains_key("Recettes/Pain/Levain.md"));
    assert!(files.contains_key("Lectures/Lectures.base"));
    assert!(files.contains_key("Lectures/Dune (1965).md"));
    assert!(files.contains_key(".trash/Brouillon.md"));
    let row = String::from_utf8(files["Lectures/Dune (1965).md"].clone()).expect("utf8");
    assert!(row.contains("Nombre de pages: 412"), "{row}");

    let leaves_before = sorted(
        LeafRepository::list(&store)
            .expect("list")
            .into_iter()
            .map(|m| (m.id, plain(&m.title), m.shelf_id, m.parent_leaf_id)),
    );
    drop(store);
    let _ = std::fs::remove_file(&index);

    // A new index, built from the files only.
    let fresh_index = std::env::temp_dir().join(format!("pinkha-e2e-index-{}.db", Uuid::new_v4()));
    let again = vault.open(&fresh_index);
    let leaves_after = sorted(
        LeafRepository::list(&again)
            .expect("list")
            .into_iter()
            .map(|m| (m.id, plain(&m.title), m.shelf_id, m.parent_leaf_id)),
    );
    assert_eq!(leaves_before, leaves_after);
    let reread = BookRepository::load(&again, book.id).expect("book");
    assert!(
        reread
            .properties
            .iter()
            .any(|p| p.name == "Nombre de pages")
    );
    let row = reread
        .entries
        .iter()
        .find(|e| e.leaf_id == Some(dune))
        .expect("row");
    assert_eq!(row.values.get(&pages), Some(&PropertyValue::Number(412.0)));
    assert_eq!(
        row.values.get(&title),
        Some(&PropertyValue::Title(runs("Dune (1965)")))
    );
    assert_eq!(
        LeafRepository::list_deleted(&again).expect("compost").len(),
        1
    );
    assert_eq!(
        ShelfRepository::get(&again, shelf).expect("shelf").name,
        "Recettes"
    );
    let pain_again = LeafRepository::load(&again, pain.id).expect("pain");
    assert_eq!(
        pain_again.blocks[0].content,
        BlockContent::Text(runs("Farine, eau, sel."))
    );

    // Reading everything wrote nothing.
    for meta in LeafRepository::list(&again).expect("list") {
        LeafRepository::load(&again, meta.id).expect("load");
    }
    assert_eq!(vault.snapshot(), files);
    drop(again);
    let _ = std::fs::remove_file(&fresh_index);
}

fn use_cases_shelf(uow: &NoOpUnitOfWork<'_>) -> Uuid {
    pinkha::application::shelf_use_cases::create_shelf(uow, "Recettes", None)
        .expect("shelf")
        .id
}

fn sorted<T: Ord>(items: impl Iterator<Item = T>) -> Vec<T> {
    let mut out: Vec<T> = items.collect();
    out.sort();
    out
}

#[test]
fn opening_a_copy_of_the_sample_vault_changes_no_byte() {
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).expect("dir");
        for entry in std::fs::read_dir(from).expect("dir").flatten() {
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).expect("copy");
            }
        }
    }
    let vault = TempVault::new();
    copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("utilities/docs/vault-samples"),
        &vault.0,
    );
    let before = vault.snapshot();
    let store = vault.open(Path::new(":memory:"));
    for meta in LeafRepository::list(&store).expect("list") {
        LeafRepository::load(&store, meta.id).expect("load");
    }
    for meta in BookRepository::list_meta(&store).expect("books") {
        BookRepository::load(&store, meta.id).expect("book");
    }
    assert_eq!(vault.snapshot(), before);
}

/// The widened port (PHASE-2-VAULT-APP § 1.2) on the files the store wrote:
/// one `walk` sees every file with its real size, and one `read_many` gives
/// back the bytes on disk.
#[test]
fn the_files_the_store_wrote_walk_and_read_back_in_one_batch() {
    use pinkha::infrastructure::vault::store::{EntryKind, Fingerprint, VaultFileSystem};

    let vault = TempVault::new();
    let index = std::env::temp_dir().join(format!("pinkha-e2e-index-{}.db", Uuid::new_v4()));
    let store = vault.open(&index);
    let uow = NoOpUnitOfWork::new(&store, &store, &store);
    let shelf = use_cases_shelf(&uow);
    for title in ["Pain", "Levain", "Été"] {
        let leaf = use_cases::create_leaf(&uow, title).expect("leaf");
        use_cases::add_block(&uow, leaf.id, BlockContent::Text(runs(title))).expect("block");
        store.move_to_shelf(leaf.id, Some(shelf)).expect("file");
    }
    drop(store);

    let fs = StdFileSystem::new(&vault.0);
    let on_disk = vault.snapshot();
    let walked = fs.walk("").expect("walk");
    let files: Vec<_> = walked
        .iter()
        .filter(|e| e.stat.kind == EntryKind::File)
        .collect();
    assert_eq!(files.len(), on_disk.len());
    for entry in &files {
        let bytes = on_disk.get(&entry.path).expect("walked file is on disk");
        assert_eq!(entry.stat.size, Some(bytes.len() as u64), "{}", entry.path);
    }
    let paths: Vec<String> = files.iter().map(|e| e.path.clone()).collect();
    for outcome in fs.read_many(&paths).expect("read_many") {
        let bytes = outcome.contents.expect("readable");
        assert_eq!(Some(&bytes), on_disk.get(&outcome.path));
        // The conditional write accepts what was just read.
        fs.write_atomic_if(&outcome.path, &bytes, Some(&Fingerprint::of(&bytes)))
            .expect("an unchanged file accepts its own fingerprint");
    }
    assert_eq!(
        vault.snapshot(),
        on_disk,
        "rewriting the same bytes changes nothing"
    );
    let _ = std::fs::remove_file(&index);
}
