//! The repository contract, run against every backend (Liskov, CLAUDE.md
//! « SOLID »): the SQLite stores the app runs on today, and the Markdown
//! vault store (`MarkdownVaultStore`, VAULT-FORMAT phase 1C) on a vault in
//! memory and on a real folder.
//!
//! Each check is written once, against the ports, and generated per backend
//! by `contract!`. Where the vault behaves differently **on purpose**, the
//! check says so with `lib.is_vault()` and the reason, and the difference is
//! listed in VAULT-FORMAT § 20.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::FixedOffset;
use pinkha::application::book_repository::BookRepository;
use pinkha::application::book_use_cases;
use pinkha::application::error::PinkhaError;
use pinkha::application::repository::LeafRepository;
use pinkha::application::shelf_repository::ShelfRepository;
use pinkha::application::use_cases;
use pinkha::domain::book::{Book, Property, PropertyType, PropertyValue};
use pinkha::domain::leaf::{BlockContent, InlineText, Leaf, ReaderSettings};
use pinkha::infrastructure::no_op_unit_of_work::NoOpUnitOfWork;
use pinkha::infrastructure::sqlite_book_store::SqliteBookStore;
use pinkha::infrastructure::sqlite_leaf_store::SqliteLeafStore;
use pinkha::infrastructure::sqlite_shelf_store::SqliteShelfStore;
use pinkha::infrastructure::vault::store::{MarkdownVaultStore, MemoryFileSystem, StdFileSystem};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Backends
// ---------------------------------------------------------------------------

trait Library {
    fn leaves(&self) -> &dyn LeafRepository;
    fn books(&self) -> &dyn BookRepository;
    fn shelves(&self) -> &dyn ShelfRepository;
    fn is_vault(&self) -> bool;

    /// After a purge: true when the item's files went to the system trash.
    /// SQLite holds no user file, so its answer is always true. The vault
    /// never deletes a file (decision of 2026-12-16): a purge hands it to
    /// the trash, where the user can still take it back.
    fn in_trash(&self, id: Uuid) -> bool;

    fn uow(&self) -> NoOpUnitOfWork<'_> {
        NoOpUnitOfWork::new(self.leaves(), self.books(), self.shelves())
    }
}

/// The three SQLite stores share one file, as in `PinkhaApi`: the root-ness
/// predicate of the leaf store reads the shelf table.
struct Sqlite {
    leaves: SqliteLeafStore,
    books: SqliteBookStore,
    shelves: SqliteShelfStore,
    path: std::path::PathBuf,
}

impl Sqlite {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("pinkha-contract-{}.db", Uuid::new_v4()));
        let p = path.to_string_lossy().into_owned();
        Self {
            leaves: SqliteLeafStore::new(&p).expect("leaf store"),
            books: SqliteBookStore::new(&p).expect("book store"),
            shelves: SqliteShelfStore::new(&p).expect("shelf store"),
            path,
        }
    }
}

impl Drop for Sqlite {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.path.display()));
        }
    }
}

impl Library for Sqlite {
    fn leaves(&self) -> &dyn LeafRepository {
        &self.leaves
    }
    fn books(&self) -> &dyn BookRepository {
        &self.books
    }
    fn shelves(&self) -> &dyn ShelfRepository {
        &self.shelves
    }
    fn is_vault(&self) -> bool {
        false
    }
    fn in_trash(&self, _id: Uuid) -> bool {
        true
    }
}

struct Vault {
    store: MarkdownVaultStore,
    memory: Option<Arc<MemoryFileSystem>>,
    /// On disk: the vault, and the folder standing in for the system trash
    /// (a test never fills the user's real Trash).
    disk: Option<(std::path::PathBuf, std::path::PathBuf)>,
}

fn paris() -> Box<FixedOffset> {
    Box::new(FixedOffset::east_opt(3600).expect("offset"))
}

impl Vault {
    fn memory() -> Self {
        let fs = Arc::new(MemoryFileSystem::new());
        Self {
            store: MarkdownVaultStore::open(fs.clone(), ":memory:", paris()).expect("vault"),
            memory: Some(fs),
            disk: None,
        }
    }

    fn disk() -> Self {
        let root = std::env::temp_dir().join(format!("pinkha-contract-vault-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).expect("vault folder");
        let trash = std::env::temp_dir().join(format!("pinkha-contract-trash-{}", Uuid::new_v4()));
        let fs = Arc::new(StdFileSystem::with_trash_folder(&root, &trash));
        Self {
            store: MarkdownVaultStore::open(fs, ":memory:", paris()).expect("vault"),
            memory: None,
            disk: Some((root, trash)),
        }
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        if let Some((root, trash)) = &self.disk {
            let _ = std::fs::remove_dir_all(root);
            let _ = std::fs::remove_dir_all(trash);
        }
    }
}

impl Library for Vault {
    fn leaves(&self) -> &dyn LeafRepository {
        &self.store
    }
    fn books(&self) -> &dyn BookRepository {
        &self.store
    }
    fn shelves(&self) -> &dyn ShelfRepository {
        &self.store
    }
    fn is_vault(&self) -> bool {
        true
    }
    fn in_trash(&self, id: Uuid) -> bool {
        let id = id.to_string();
        if let Some(fs) = &self.memory {
            return fs
                .trash()
                .iter()
                .any(|(_, files)| files.values().any(|text| text.contains(&id)));
        }
        fn holds(dir: &std::path::Path, id: &str) -> bool {
            std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .any(|e| {
                    let path = e.path();
                    if path.is_dir() {
                        holds(&path, id)
                    } else {
                        std::fs::read_to_string(&path).is_ok_and(|t| t.contains(id))
                    }
                })
        }
        self.disk
            .as_ref()
            .is_some_and(|(_, trash)| holds(trash, &id))
    }
}

macro_rules! contract {
    ($($check:ident),* $(,)?) => {
        mod sqlite {
            $( #[test] fn $check() { super::$check(&super::Sqlite::new()); } )*
        }
        mod vault_in_memory {
            $( #[test] fn $check() { super::$check(&super::Vault::memory()); } )*
        }
        mod vault_on_disk {
            $( #[test] fn $check() { super::$check(&super::Vault::disk()); } )*
        }
    };
}

contract!(
    leaf_save_then_load,
    leaf_load_missing_is_not_found,
    leaf_list_returns_live_leaves,
    leaf_delete_hides_it_and_composts_it,
    leaf_delete_missing_is_not_found,
    leaf_save_replaces_the_previous_version,
    leaf_save_brings_a_discarded_leaf_back,
    leaf_meta_carries_creation_and_update_dates,
    leaf_created_at_survives_saves,
    leaf_load_meta_agrees_with_list,
    leaf_load_meta_of_a_missing_leaf_is_not_found,
    leaf_restore_and_purge,
    leaf_purge_refuses_a_live_leaf,
    leaf_found_by_notion_id_unless_composted,
    leaf_shelf_survives_a_save_after_rename,
    leaf_move_out_of_shelf_survives_a_save,
    leaf_pin_survives_a_save_after_rename,
    leaf_manual_order_survives_a_save_after_rename,
    leaf_reader_settings_are_cleared,
    leaf_rendering_overrides_are_cleared_by_apply_to_all,
    leaf_listing_by_shelf,
    leaf_blocks_keep_their_ids_through_use_cases,
    leaf_rich_content_round_trips,
    leaf_titles_that_collide_get_distinct_files,
    leaf_subpages_round_trip,
    shelf_create_root_and_nested,
    shelf_get_and_get_missing,
    shelf_list_is_sorted_by_name_and_hides_discarded,
    shelf_rename,
    shelf_rename_missing_or_discarded_fails,
    shelf_delete_twice_fails,
    shelf_restore_and_purge,
    shelf_move,
    shelf_move_missing_or_discarded_fails,
    shelf_icon_and_manual_order,
    shelf_discard_and_its_leaves,
    the_two_root_listings_agree,
    book_save_then_load,
    book_load_missing_is_not_found,
    book_delete_hides_it,
    book_delete_missing_is_not_found,
    book_save_replaces_the_previous_version,
    book_save_brings_a_discarded_book_back,
    book_meta_carries_dates,
    book_restore_and_purge,
    book_found_by_notion_id_unless_composted,
    book_entries_round_trip_through_use_cases,
    book_entry_lifecycle,
    book_row_leaf_follows_its_title,
    book_column_rename_keeps_every_value,
    book_cascade_delete_and_restore,
    book_manual_order_survives_a_save_after_rename,
    book_meta_carries_its_publication_date,
    book_link_survives_renames_and_the_compost,
);

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn runs(text: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: text.to_string(),
        styles: vec![],
    }]
}

fn leaf(title: &str) -> Leaf {
    Leaf::new(runs(title))
}

fn title_of(leaf: &Leaf) -> String {
    leaf.title.iter().map(|r| r.content.as_str()).collect()
}

fn not_found<T: std::fmt::Debug>(result: Result<T, PinkhaError>) -> bool {
    matches!(result, Err(PinkhaError::NotFound(_)))
}

fn ids(metas: impl IntoIterator<Item = Uuid>) -> Vec<Uuid> {
    let mut out: Vec<Uuid> = metas.into_iter().collect();
    out.sort();
    out
}

// ---------------------------------------------------------------------------
// Leaves
// ---------------------------------------------------------------------------

fn leaf_save_then_load(lib: &dyn Library) {
    let mut doc = leaf("Test");
    doc.add_block(BlockContent::Text(runs("Un paragraphe")));
    lib.leaves().save(&doc).expect("save");
    let loaded = lib.leaves().load(doc.id).expect("load");
    assert_eq!(loaded.id, doc.id);
    assert_eq!(loaded.title, doc.title);
    assert_eq!(loaded.blocks.len(), 1);
    assert_eq!(loaded.blocks[0].content, doc.blocks[0].content);
    assert_eq!(loaded.blocks[0].id, doc.blocks[0].id);
}

fn leaf_load_missing_is_not_found(lib: &dyn Library) {
    assert!(not_found(lib.leaves().load(Uuid::new_v4())));
}

fn leaf_list_returns_live_leaves(lib: &dyn Library) {
    lib.leaves().save(&leaf("Doc 1")).expect("save");
    lib.leaves().save(&leaf("Doc 2")).expect("save");
    assert_eq!(lib.leaves().list().expect("list").len(), 2);
}

fn leaf_delete_hides_it_and_composts_it(lib: &dyn Library) {
    let doc = leaf("À supprimer");
    lib.leaves().save(&doc).expect("save");
    lib.leaves().delete(doc.id).expect("delete");
    assert!(lib.leaves().list().expect("list").is_empty());
    assert!(not_found(lib.leaves().load(doc.id)));
    let deleted = lib.leaves().list_deleted().expect("deleted");
    assert_eq!(ids(deleted.iter().map(|m| m.id)), vec![doc.id]);
}

fn leaf_delete_missing_is_not_found(lib: &dyn Library) {
    assert!(not_found(lib.leaves().delete(Uuid::new_v4())));
}

fn leaf_save_replaces_the_previous_version(lib: &dyn Library) {
    let mut doc = leaf("Ancien");
    lib.leaves().save(&doc).expect("save");
    doc.title = runs("Nouveau");
    lib.leaves().save(&doc).expect("save again");
    assert_eq!(
        title_of(&lib.leaves().load(doc.id).expect("load")),
        "Nouveau"
    );
    assert_eq!(lib.leaves().list().expect("list").len(), 1);
}

fn leaf_save_brings_a_discarded_leaf_back(lib: &dyn Library) {
    let doc = leaf("Restauré");
    lib.leaves().save(&doc).expect("save");
    lib.leaves().delete(doc.id).expect("delete");
    lib.leaves().save(&doc).expect("save after delete");
    assert!(lib.leaves().load(doc.id).is_ok());
    assert_eq!(lib.leaves().list().expect("list").len(), 1);
    assert!(lib.leaves().list_deleted().expect("deleted").is_empty());
}

fn leaf_meta_carries_creation_and_update_dates(lib: &dyn Library) {
    lib.leaves().save(&leaf("Test")).expect("save");
    let metas = lib.leaves().list().expect("list");
    assert!(
        metas[0].created_at.starts_with("20"),
        "{}",
        metas[0].created_at
    );
    assert!(
        metas[0].updated_at.starts_with("20"),
        "{}",
        metas[0].updated_at
    );
    assert!(!metas[0].published_at.is_empty());
}

fn leaf_created_at_survives_saves(lib: &dyn Library) {
    let mut doc = leaf("Test");
    lib.leaves().save(&doc).expect("save");
    let first = lib.leaves().list().expect("list")[0].created_at.clone();
    doc.title = runs("Renommé");
    lib.leaves().save(&doc).expect("save again");
    let again = lib.leaves().list().expect("list")[0].created_at.clone();
    assert!(
        pinkha::infrastructure::vault::dates::same_date(&first, &again),
        "{first} vs {again}"
    );
}

fn leaf_load_meta_agrees_with_list(lib: &dyn Library) {
    let mut doc = leaf("Meta");
    doc.icon = Some("📕".into());
    lib.leaves().save(&doc).expect("save");
    let from_list = lib.leaves().list().expect("list").remove(0);
    let single = lib.leaves().load_meta(doc.id).expect("meta");
    assert_eq!(single.id, from_list.id);
    assert_eq!(single.title, from_list.title);
    assert_eq!(single.icon, from_list.icon);
    assert_eq!(single.created_at, from_list.created_at);
    assert_eq!(single.updated_at, from_list.updated_at);
    assert_eq!(single.published_at, from_list.published_at);
}

fn leaf_load_meta_of_a_missing_leaf_is_not_found(lib: &dyn Library) {
    assert!(not_found(lib.leaves().load_meta(Uuid::new_v4())));
}

fn leaf_restore_and_purge(lib: &dyn Library) {
    let doc = leaf("Cycle");
    lib.leaves().save(&doc).expect("save");
    lib.leaves().delete(doc.id).expect("delete");
    lib.leaves().restore(doc.id).expect("restore");
    assert_eq!(lib.leaves().list().expect("list").len(), 1);
    assert!(lib.leaves().list_deleted().expect("deleted").is_empty());
    assert!(
        not_found(lib.leaves().restore(doc.id)),
        "nothing to restore"
    );
    lib.leaves().delete(doc.id).expect("delete again");
    lib.leaves().purge(doc.id).expect("purge");
    assert!(lib.leaves().list().expect("list").is_empty());
    assert!(lib.leaves().list_deleted().expect("deleted").is_empty());
    assert!(
        lib.in_trash(doc.id),
        "purged into the system trash, not deleted"
    );
}

fn leaf_purge_refuses_a_live_leaf(lib: &dyn Library) {
    let doc = leaf("Vivant");
    lib.leaves().save(&doc).expect("save");
    assert!(matches!(
        lib.leaves().purge(doc.id),
        Err(PinkhaError::InvalidOperation(_))
    ));
    assert!(lib.leaves().load(doc.id).is_ok());
}

fn leaf_found_by_notion_id_unless_composted(lib: &dyn Library) {
    let mut doc = leaf("De Notion");
    doc.notion_id = Some("abc123".into());
    lib.leaves().save(&doc).expect("save");
    lib.leaves().save(&leaf("Native")).expect("save");
    assert_eq!(
        lib.leaves().find_by_notion_id("abc123").expect("find"),
        Some(doc.id)
    );
    assert_eq!(
        lib.leaves()
            .load(doc.id)
            .expect("load")
            .notion_id
            .as_deref(),
        Some("abc123")
    );
    assert_eq!(
        lib.leaves().find_by_notion_id("inconnu").expect("find"),
        None
    );
    lib.leaves().delete(doc.id).expect("delete");
    assert_eq!(
        lib.leaves().find_by_notion_id("abc123").expect("find"),
        None
    );
}

fn leaf_shelf_survives_a_save_after_rename(lib: &dyn Library) {
    let shelf = lib.shelves().create("Rayon", None).expect("shelf");
    let doc = leaf("À déplacer");
    lib.leaves().save(&doc).expect("save");
    lib.leaves()
        .move_to_shelf(doc.id, Some(shelf.id))
        .expect("move");
    let mut loaded = lib.leaves().load(doc.id).expect("load");
    assert_eq!(loaded.shelf_id, Some(shelf.id));
    loaded.title = runs("Renommé");
    lib.leaves().save(&loaded).expect("save after rename");
    assert_eq!(
        lib.leaves().load(doc.id).expect("load").shelf_id,
        Some(shelf.id)
    );
}

fn leaf_move_out_of_shelf_survives_a_save(lib: &dyn Library) {
    let shelf = lib.shelves().create("Rayon", None).expect("shelf");
    let doc = leaf("Va-et-vient");
    lib.leaves().save(&doc).expect("save");
    lib.leaves()
        .move_to_shelf(doc.id, Some(shelf.id))
        .expect("in");
    lib.leaves().move_to_shelf(doc.id, None).expect("out");
    let mut loaded = lib.leaves().load(doc.id).expect("load");
    assert_eq!(loaded.shelf_id, None);
    loaded.title = runs("Encore");
    lib.leaves().save(&loaded).expect("save");
    assert_eq!(lib.leaves().load(doc.id).expect("load").shelf_id, None);
    assert!(not_found(lib.leaves().move_to_shelf(Uuid::new_v4(), None)));
}

fn leaf_pin_survives_a_save_after_rename(lib: &dyn Library) {
    let doc = leaf("Épinglée");
    lib.leaves().save(&doc).expect("save");
    lib.leaves().set_pinned(doc.id, true).expect("pin");
    let mut loaded = lib.leaves().load(doc.id).expect("load");
    assert!(loaded.pinned_at.is_some());
    loaded.title = runs("Toujours épinglée");
    lib.leaves().save(&loaded).expect("save");
    let meta = lib.leaves().load_meta(doc.id).expect("meta");
    assert!(meta.pinned_at.is_some());
    lib.leaves().set_pinned(doc.id, false).expect("unpin");
    assert!(lib.leaves().load(doc.id).expect("load").pinned_at.is_none());
    assert!(not_found(lib.leaves().set_pinned(Uuid::new_v4(), true)));
}

fn leaf_manual_order_survives_a_save_after_rename(lib: &dyn Library) {
    let a = leaf("A");
    let b = leaf("B");
    lib.leaves().save(&a).expect("save");
    lib.leaves().save(&b).expect("save");
    lib.leaves().set_manual_order(&[b.id, a.id]).expect("order");
    let mut loaded = lib.leaves().load(a.id).expect("load");
    assert_eq!(loaded.manual_order, Some(1));
    loaded.title = runs("A renommée");
    lib.leaves().save(&loaded).expect("save");
    assert_eq!(
        lib.leaves().load_meta(a.id).expect("meta").manual_order,
        Some(1)
    );
    assert_eq!(
        lib.leaves().load_meta(b.id).expect("meta").manual_order,
        Some(0)
    );
}

fn leaf_reader_settings_are_cleared(lib: &dyn Library) {
    let mut doc = leaf("Réglée");
    doc.reader_settings = Some(ReaderSettings {
        font_scale: 1.2,
        line_spacing: 1.4,
        paragraph_spacing: 0.6,
        theme_appearance: "settings".into(),
        ..ReaderSettings::default()
    });
    lib.leaves().save(&doc).expect("save");
    lib.leaves().save(&leaf("Sans réglages")).expect("save");
    assert_eq!(
        lib.leaves().load(doc.id).expect("load").reader_settings,
        doc.reader_settings
    );
    assert_eq!(lib.leaves().clear_all_reader_settings().expect("clear"), 1);
    assert!(
        lib.leaves()
            .load(doc.id)
            .expect("load")
            .reader_settings
            .is_none()
    );
}

/// « Apply to all leaves »: every live leaf drops its own theme and reader
/// settings — whichever it had — and keeps everything else; a composted
/// leaf is not touched, like the rest of the live-only bulk operations.
fn leaf_rendering_overrides_are_cleared_by_apply_to_all(lib: &dyn Library) {
    let custom = ReaderSettings {
        font_scale: 1.3,
        line_spacing: 2.0,
        paragraph_spacing: 0.6,
        theme_appearance: "dark".into(),
        custom_layout_enabled: true,
        ..ReaderSettings::default()
    };
    let mut themed = leaf("Thème seul");
    themed.theme = Some("calme".into());
    themed.blocks = vec![pinkha::domain::leaf::Block::new(BlockContent::Text(runs(
        "Le corps reste.",
    )))];
    let mut tuned = leaf("Réglages seuls");
    tuned.reader_settings = Some(custom.clone());
    let mut both = leaf("Les deux");
    both.theme = Some("tranquille".into());
    both.reader_settings = Some(custom.clone());
    let plain = leaf("Rien");
    let mut composted = leaf("Au compost");
    composted.theme = Some("papier".into());
    for doc in [&themed, &tuned, &both, &plain, &composted] {
        lib.leaves().save(doc).expect("save");
    }
    lib.leaves().delete(composted.id).expect("compost");

    assert_eq!(
        use_cases::reset_all_leaf_rendering(&lib.uow()).expect("reset"),
        3,
        "only the live leaves with an override count"
    );

    for doc in [&themed, &tuned, &both, &plain] {
        let loaded = lib.leaves().load(doc.id).expect("load");
        assert_eq!(loaded.theme, None, "{} kept its theme", title_of(doc));
        assert_eq!(
            loaded.reader_settings,
            None,
            "{} kept its settings",
            title_of(doc)
        );
        assert_eq!(title_of(&loaded), title_of(doc), "the title is untouched");
    }
    let body = lib.leaves().load(themed.id).expect("load").blocks;
    assert_eq!(body.len(), 1);
    assert_eq!(
        body[0].content, themed.blocks[0].content,
        "the body is untouched"
    );

    // A later save writes from what was loaded: the overrides stay gone.
    let mut renamed = lib.leaves().load(both.id).expect("load");
    renamed.title = runs("Les deux, renommée");
    lib.leaves().save(&renamed).expect("save");
    let reloaded = lib.leaves().load(both.id).expect("load");
    assert!(reloaded.theme.is_none() && reloaded.reader_settings.is_none());

    assert_eq!(
        use_cases::reset_all_leaf_rendering(&lib.uow()).expect("again"),
        0,
        "nothing left to reset"
    );
}

fn leaf_listing_by_shelf(lib: &dyn Library) {
    let shelf = lib.shelves().create("Rayon", None).expect("shelf");
    let filed = leaf("Rangée");
    let loose = leaf("Volante");
    lib.leaves().save(&filed).expect("save");
    lib.leaves().save(&loose).expect("save");
    lib.leaves()
        .move_to_shelf(filed.id, Some(shelf.id))
        .expect("file");
    let in_shelf = lib
        .leaves()
        .list_by_shelf(Some(shelf.id))
        .expect("in shelf");
    assert_eq!(ids(in_shelf.iter().map(|m| m.id)), vec![filed.id]);
    let root = lib.leaves().list_by_shelf(None).expect("root");
    assert_eq!(ids(root.iter().map(|m| m.id)), vec![loose.id]);
}

/// The use cases hold block ids between calls: an id returned by
/// `add_block` must still name the block after a save and a reload.
fn leaf_blocks_keep_their_ids_through_use_cases(lib: &dyn Library) {
    let uow = lib.uow();
    let doc = use_cases::create_leaf(&uow, "Blocs").expect("leaf");
    let first = use_cases::add_block(&uow, doc.id, BlockContent::Text(runs("un")))
        .expect("add")
        .blocks
        .last()
        .map(|b| b.id)
        .expect("block");
    // A block inserted before it moves it: its position-derived id would change.
    let second = use_cases::add_block(&uow, doc.id, BlockContent::Text(runs("deux")))
        .expect("add")
        .blocks
        .last()
        .map(|b| b.id)
        .expect("block");
    use_cases::reorder_blocks(&uow, doc.id, vec![second, first]).expect("reorder");
    use_cases::update_block(&uow, doc.id, first, BlockContent::Text(runs("UN")))
        .expect("the id from add_block still names the block");
    let loaded = lib.leaves().load(doc.id).expect("load");
    let contents: Vec<_> = loaded
        .blocks
        .iter()
        .map(|b| (b.id, b.content.clone()))
        .collect();
    assert_eq!(
        contents,
        vec![
            (second, BlockContent::Text(runs("deux"))),
            (first, BlockContent::Text(runs("UN"))),
        ]
    );
}

fn leaf_rich_content_round_trips(lib: &dyn Library) {
    let mut doc = leaf("Riche");
    doc.icon = Some("📕".into());
    doc.cover = Some("cover.aurora".into());
    doc.theme = Some("tranquille".into());
    doc.locked = true;
    doc.add_block(BlockContent::Heading {
        text: runs("Titre"),
        level: 2,
    });
    doc.add_block(BlockContent::Todo {
        text: runs("à faire"),
        done: true,
    });
    doc.add_block(BlockContent::BulletedListItem(runs("puce")));
    doc.add_block(BlockContent::Code {
        language: "rust".into(),
        text: "fn main() {}".into(),
    });
    doc.add_block(BlockContent::Quote {
        icon: Some("💡".into()),
        text: runs("encadré"),
    });
    lib.leaves().save(&doc).expect("save");
    let loaded = lib.leaves().load(doc.id).expect("load");
    assert_eq!(loaded.icon, doc.icon);
    assert_eq!(loaded.cover, doc.cover);
    assert_eq!(loaded.theme, doc.theme);
    assert!(loaded.locked);
    let contents: Vec<_> = loaded.blocks.iter().map(|b| b.content.clone()).collect();
    let wanted: Vec<_> = doc.blocks.iter().map(|b| b.content.clone()).collect();
    assert_eq!(contents, wanted);
}

fn leaf_titles_that_collide_get_distinct_files(lib: &dyn Library) {
    let a = leaf("Note");
    let b = leaf("Note");
    let c = leaf("note");
    for doc in [&a, &b, &c] {
        lib.leaves().save(doc).expect("save");
    }
    for doc in [&a, &b, &c] {
        assert_eq!(lib.leaves().load(doc.id).expect("load").title, doc.title);
    }
    assert_eq!(lib.leaves().list().expect("list").len(), 3);
}

fn leaf_subpages_round_trip(lib: &dyn Library) {
    let parent = leaf("Parent");
    lib.leaves().save(&parent).expect("save");
    let mut child = leaf("Enfant");
    child.parent_leaf_id = Some(parent.id);
    lib.leaves().save(&child).expect("save");
    assert_eq!(
        lib.leaves().load(child.id).expect("load").parent_leaf_id,
        Some(parent.id)
    );
    let children = use_cases::list_child_leaves(&lib.uow(), parent.id).expect("children");
    assert_eq!(ids(children.iter().map(|m| m.id)), vec![child.id]);
    let roots = use_cases::list_root_leaves(&lib.uow()).expect("roots");
    assert_eq!(ids(roots.iter().map(|m| m.id)), vec![parent.id]);
    // Renaming the parent keeps the child under it.
    let mut renamed = lib.leaves().load(parent.id).expect("load");
    renamed.title = runs("Parent renommé");
    lib.leaves().save(&renamed).expect("save");
    assert_eq!(
        lib.leaves().load(child.id).expect("load").parent_leaf_id,
        Some(parent.id)
    );
}

// ---------------------------------------------------------------------------
// Shelves
// ---------------------------------------------------------------------------

fn shelf_create_root_and_nested(lib: &dyn Library) {
    let parent = lib.shelves().create("Parent", None).expect("parent");
    assert_eq!(parent.name, "Parent");
    assert!(parent.parent_id.is_none());
    let child = lib
        .shelves()
        .create("Child", Some(parent.id))
        .expect("child");
    assert_eq!(child.parent_id, Some(parent.id));
    assert_eq!(
        lib.shelves().get(child.id).expect("get").parent_id,
        Some(parent.id)
    );
}

fn shelf_get_and_get_missing(lib: &dyn Library) {
    let shelf = lib.shelves().create("X", None).expect("create");
    let loaded = lib.shelves().get(shelf.id).expect("get");
    assert_eq!(loaded.id, shelf.id);
    assert_eq!(loaded.name, "X");
    assert!(not_found(lib.shelves().get(Uuid::new_v4())));
}

fn shelf_list_is_sorted_by_name_and_hides_discarded(lib: &dyn Library) {
    lib.shelves().create("Zebra", None).expect("z");
    lib.shelves().create("Alpha", None).expect("a");
    let doomed = lib.shelves().create("Mike", None).expect("m");
    let names: Vec<String> = lib
        .shelves()
        .list()
        .expect("list")
        .into_iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(names, vec!["Alpha", "Mike", "Zebra"]);
    lib.shelves().delete(doomed.id).expect("delete");
    let names: Vec<String> = lib
        .shelves()
        .list()
        .expect("list")
        .into_iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(names, vec!["Alpha", "Zebra"]);
    let deleted = lib.shelves().list_deleted().expect("deleted");
    assert_eq!(ids(deleted.iter().map(|m| m.id)), vec![doomed.id]);
}

fn shelf_rename(lib: &dyn Library) {
    let shelf = lib.shelves().create("Old", None).expect("create");
    lib.shelves()
        .rename(shelf.id, "Recettes : hiver")
        .expect("rename");
    let loaded = lib.shelves().get(shelf.id).expect("get");
    assert_eq!(loaded.name, "Recettes : hiver");
    assert!(loaded.updated_at >= shelf.updated_at);
}

fn shelf_rename_missing_or_discarded_fails(lib: &dyn Library) {
    assert!(not_found(lib.shelves().rename(Uuid::new_v4(), "x")));
    let shelf = lib.shelves().create("X", None).expect("create");
    lib.shelves().delete(shelf.id).expect("delete");
    assert!(not_found(lib.shelves().rename(shelf.id, "y")));
}

fn shelf_delete_twice_fails(lib: &dyn Library) {
    let shelf = lib.shelves().create("X", None).expect("create");
    lib.shelves().delete(shelf.id).expect("delete");
    assert!(not_found(lib.shelves().delete(shelf.id)));
    assert!(not_found(lib.shelves().delete(Uuid::new_v4())));
}

fn shelf_restore_and_purge(lib: &dyn Library) {
    let shelf = lib.shelves().create("Cycle", None).expect("create");
    assert!(matches!(
        lib.shelves().purge(shelf.id),
        Err(PinkhaError::InvalidOperation(_))
    ));
    lib.shelves().delete(shelf.id).expect("delete");
    lib.shelves().restore(shelf.id).expect("restore");
    assert_eq!(lib.shelves().get(shelf.id).expect("get").name, "Cycle");
    assert!(not_found(lib.shelves().restore(shelf.id)));
    lib.shelves().delete(shelf.id).expect("delete");
    lib.shelves().purge(shelf.id).expect("purge");
    assert!(lib.shelves().list_deleted().expect("deleted").is_empty());
    assert!(lib.in_trash(shelf.id));
    assert!(not_found(lib.shelves().get(shelf.id)));
}

fn shelf_move(lib: &dyn Library) {
    let a = lib.shelves().create("A", None).expect("a");
    let b = lib.shelves().create("B", None).expect("b");
    let doc = leaf("Dedans");
    lib.leaves().save(&doc).expect("save");
    lib.leaves()
        .move_to_shelf(doc.id, Some(b.id))
        .expect("file");
    lib.shelves().move_shelf(b.id, Some(a.id)).expect("move");
    assert_eq!(lib.shelves().get(b.id).expect("get").parent_id, Some(a.id));
    assert_eq!(
        lib.leaves().load(doc.id).expect("leaf").shelf_id,
        Some(b.id)
    );
    lib.shelves().move_shelf(b.id, None).expect("to root");
    assert_eq!(lib.shelves().get(b.id).expect("get").parent_id, None);
    assert_eq!(
        lib.leaves().load(doc.id).expect("leaf").shelf_id,
        Some(b.id)
    );
}

fn shelf_move_missing_or_discarded_fails(lib: &dyn Library) {
    assert!(not_found(lib.shelves().move_shelf(Uuid::new_v4(), None)));
    let shelf = lib.shelves().create("X", None).expect("create");
    lib.shelves().delete(shelf.id).expect("delete");
    assert!(not_found(lib.shelves().move_shelf(shelf.id, None)));
}

fn shelf_icon_and_manual_order(lib: &dyn Library) {
    let a = lib.shelves().create("A", None).expect("a");
    let b = lib.shelves().create("B", None).expect("b");
    lib.shelves().update_icon(a.id, Some("📚")).expect("icon");
    assert_eq!(
        lib.shelves().get(a.id).expect("get").icon.as_deref(),
        Some("📚")
    );
    lib.shelves().update_icon(a.id, None).expect("no icon");
    assert_eq!(lib.shelves().get(a.id).expect("get").icon, None);
    assert!(not_found(lib.shelves().update_icon(Uuid::new_v4(), None)));
    lib.shelves()
        .set_manual_order(&[b.id, a.id])
        .expect("order");
    assert_eq!(lib.shelves().get(b.id).expect("get").manual_order, Some(0));
    assert_eq!(lib.shelves().get(a.id).expect("get").manual_order, Some(1));
}

/// Deliberate difference (O13, VAULT-FORMAT § 2.5 and § 20): discarding a
/// shelf in the vault moves its folder — leaves and sub-shelves with it —
/// to the compost. In SQLite the shelf alone goes, and its leaves surface at
/// the root. Restoring brings everything back in both.
fn shelf_discard_and_its_leaves(lib: &dyn Library) {
    let shelf = lib.shelves().create("Travail", None).expect("shelf");
    let sub = lib.shelves().create("Sous", Some(shelf.id)).expect("sub");
    let doc = leaf("Rangée");
    lib.leaves().save(&doc).expect("save");
    lib.leaves()
        .move_to_shelf(doc.id, Some(shelf.id))
        .expect("file");
    lib.shelves().delete(shelf.id).expect("discard");
    if lib.is_vault() {
        assert!(
            not_found(lib.leaves().load(doc.id)),
            "the leaf went with its folder"
        );
        assert!(not_found(lib.shelves().get(sub.id)), "the sub-shelf too");
        assert!(
            lib.leaves().list_deleted().expect("deleted").is_empty(),
            "one item in the compost: the shelf"
        );
    } else {
        assert!(lib.leaves().load(doc.id).is_ok());
    }
    lib.shelves().restore(shelf.id).expect("restore");
    assert_eq!(
        lib.leaves().load(doc.id).expect("leaf").shelf_id,
        Some(shelf.id)
    );
    assert_eq!(
        lib.shelves().get(sub.id).expect("sub").parent_id,
        Some(shelf.id)
    );
    let in_shelf = lib
        .leaves()
        .list_by_shelf(Some(shelf.id))
        .expect("in shelf");
    assert_eq!(ids(in_shelf.iter().map(|m| m.id)), vec![doc.id]);
}

/// `list_root_leaves` and `list_by_shelf(None)` are two spellings of one
/// question (CLAUDE.md, « Root-ness a deux orthographes »): they agree on
/// every backend, before and after a shelf is discarded.
fn the_two_root_listings_agree(lib: &dyn Library) {
    let uow = lib.uow();
    let shelf = lib.shelves().create("S", None).expect("shelf");
    let filed = leaf("Filed");
    let loose = leaf("Loose");
    lib.leaves().save(&filed).expect("save");
    lib.leaves().save(&loose).expect("save");
    lib.leaves()
        .move_to_shelf(filed.id, Some(shelf.id))
        .expect("file");
    lib.shelves().delete(shelf.id).expect("discard");
    let a = ids(use_cases::list_root_leaves(&uow)
        .expect("roots")
        .iter()
        .map(|m| m.id));
    let b = ids(lib
        .leaves()
        .list_by_shelf(None)
        .expect("shelfless")
        .iter()
        .map(|m| m.id));
    assert_eq!(a, b);
    assert!(a.contains(&loose.id));
    // O13: in the vault the filed leaf is in the compost with its shelf.
    assert_eq!(a.contains(&filed.id), !lib.is_vault());
}

// ---------------------------------------------------------------------------
// Books
// ---------------------------------------------------------------------------

fn book(name: &str) -> Book {
    Book::new(
        runs(name),
        vec![
            Property::new("Name", PropertyType::Title),
            Property::new("Statut", PropertyType::Selection(vec!["Lu".into()])),
        ],
    )
}

fn book_save_then_load(lib: &dyn Library) {
    let db = book("Lectures");
    lib.books().save(&db).expect("save");
    let loaded = lib.books().load(db.id).expect("load");
    assert_eq!(loaded.id, db.id);
    assert_eq!(loaded.title, db.title);
    assert_eq!(loaded.properties, db.properties);
    assert_eq!(loaded.views.len(), db.views.len());
    assert_eq!(loaded.views[0].id, db.views[0].id);
}

fn book_load_missing_is_not_found(lib: &dyn Library) {
    assert!(not_found(lib.books().load(Uuid::new_v4())));
}

fn book_delete_hides_it(lib: &dyn Library) {
    let db = book("Doomed");
    lib.books().save(&db).expect("save");
    lib.books().save(&book("Keep")).expect("save");
    lib.books().delete(db.id).expect("delete");
    assert_eq!(lib.books().list_meta().expect("list").len(), 1);
    assert!(not_found(lib.books().load(db.id)));
    assert_eq!(
        ids(lib
            .books()
            .list_deleted()
            .expect("deleted")
            .iter()
            .map(|m| m.id)),
        vec![db.id]
    );
}

fn book_delete_missing_is_not_found(lib: &dyn Library) {
    assert!(not_found(lib.books().delete(Uuid::new_v4())));
}

fn book_save_replaces_the_previous_version(lib: &dyn Library) {
    let mut db = book("Ancien");
    lib.books().save(&db).expect("save");
    db.title = runs("Nouveau");
    db.icon = Some("📚".into());
    lib.books().save(&db).expect("save again");
    let loaded = lib.books().load(db.id).expect("load");
    assert_eq!(loaded.title, runs("Nouveau"));
    assert_eq!(loaded.icon.as_deref(), Some("📚"));
    assert_eq!(lib.books().list_meta().expect("list").len(), 1);
}

fn book_save_brings_a_discarded_book_back(lib: &dyn Library) {
    let db = book("Revenant");
    lib.books().save(&db).expect("save");
    lib.books().delete(db.id).expect("delete");
    lib.books().save(&db).expect("save after delete");
    assert!(lib.books().load(db.id).is_ok());
    assert!(lib.books().list_deleted().expect("deleted").is_empty());
}

fn book_meta_carries_dates(lib: &dyn Library) {
    let mut db = book("Daté");
    lib.books().save(&db).expect("save");
    let first = lib.books().list_meta().expect("list").remove(0);
    assert!(first.created_at.starts_with("20"));
    assert!(first.updated_at.starts_with("20"));
    db.title = runs("Daté encore");
    lib.books().save(&db).expect("save again");
    let again = lib.books().list_meta().expect("list").remove(0);
    assert_eq!(first.created_at, again.created_at);
}

fn book_restore_and_purge(lib: &dyn Library) {
    let db = book("Cycle");
    lib.books().save(&db).expect("save");
    assert!(matches!(
        lib.books().purge(db.id),
        Err(PinkhaError::InvalidOperation(_))
    ));
    lib.books().delete(db.id).expect("delete");
    lib.books().restore(db.id).expect("restore");
    assert!(lib.books().load(db.id).is_ok());
    assert!(not_found(lib.books().restore(db.id)));
    lib.books().delete(db.id).expect("delete");
    lib.books().purge(db.id).expect("purge");
    assert!(lib.books().list_deleted().expect("deleted").is_empty());
    assert!(lib.in_trash(db.id));
    assert!(not_found(lib.books().load(db.id)));
}

fn book_found_by_notion_id_unless_composted(lib: &dyn Library) {
    let mut db = book("De Notion");
    db.notion_id = Some("n1".into());
    lib.books().save(&db).expect("save");
    assert_eq!(
        lib.books().find_by_notion_id("n1").expect("find"),
        Some(db.id)
    );
    lib.books().delete(db.id).expect("delete");
    assert_eq!(lib.books().find_by_notion_id("n1").expect("find"), None);
}

fn sample_values(book: &Book) -> HashMap<Uuid, PropertyValue> {
    let by_name = |name: &str| {
        book.properties
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.id)
            .expect("column")
    };
    HashMap::from([
        (by_name("Name"), PropertyValue::Title(runs("Dune"))),
        (
            by_name("Statut"),
            PropertyValue::Selection(Some("Lu".into())),
        ),
        (by_name("Pages"), PropertyValue::Number(412.0)),
        (by_name("Prêté"), PropertyValue::Checkbox(true)),
        (by_name("Lu le"), PropertyValue::Date("2026-11-02".into())),
        (
            by_name("Résumé"),
            PropertyValue::Text("Un monde de sable".into()),
        ),
    ])
}

fn rich_book(lib: &dyn Library) -> Book {
    let uow = lib.uow();
    let db = book_use_cases::create_book(
        &uow,
        runs("Lectures"),
        vec![
            Property::new("Name", PropertyType::Title),
            Property::new("Statut", PropertyType::Selection(vec!["Lu".into()])),
        ],
    )
    .expect("book");
    for (name, type_) in [
        ("Pages", PropertyType::Number),
        ("Prêté", PropertyType::Checkbox),
        ("Lu le", PropertyType::Date),
        ("Résumé", PropertyType::Text),
    ] {
        book_use_cases::add_property(&uow, db.id, Property::new(name, type_)).expect("column");
    }
    lib.books().load(db.id).expect("load")
}

fn assert_same_values(got: &HashMap<Uuid, PropertyValue>, wanted: &HashMap<Uuid, PropertyValue>) {
    for (column, value) in wanted {
        let found = got.get(column).unwrap_or(&PropertyValue::Empty);
        assert!(
            pinkha::infrastructure::vault::book_format::values_equivalent(found, value),
            "{column}: {found:?} vs {value:?}"
        );
    }
}

fn book_entries_round_trip_through_use_cases(lib: &dyn Library) {
    let uow = lib.uow();
    let db = rich_book(lib);
    let values = sample_values(&db);
    let entry = book_use_cases::add_entry(&uow, db.id, values.clone()).expect("entry");
    let loaded = lib.books().load(db.id).expect("load");
    assert_eq!(loaded.entries.len(), 1);
    assert_eq!(loaded.entries[0].id, entry.id, "the id add_entry returned");
    assert_same_values(&loaded.entries[0].values, &values);
    // Deliberate (§ 9.1): in the vault every row is a leaf — the table row
    // keeps `leaf_id: None` while the index remembers it, and a rebuilt
    // index sees the leaf.
    assert_eq!(loaded.entries[0].leaf_id, None);

    let mut changed = values.clone();
    let pages = db
        .properties
        .iter()
        .find(|p| p.name == "Pages")
        .expect("pages")
        .id;
    changed.insert(pages, PropertyValue::Number(500.0));
    book_use_cases::update_entry(&uow, db.id, entry.id, changed.clone()).expect("update");
    let loaded = lib.books().load(db.id).expect("load");
    assert_same_values(&loaded.entries[0].values, &changed);

    let (leaf_id, row_id) =
        use_cases::create_leaf_in_book(&uow, db.id, "Les Dépossédés", HashMap::new())
            .expect("row with a leaf");
    let loaded = lib.books().load(db.id).expect("load");
    let row = loaded
        .entries
        .iter()
        .find(|e| e.id == row_id)
        .expect("the entry id create_leaf_in_book returned");
    assert_eq!(row.leaf_id, Some(leaf_id));
    assert_eq!(
        title_of(&lib.leaves().load(leaf_id).expect("the row's leaf")),
        "Les Dépossédés"
    );
}

fn book_entry_lifecycle(lib: &dyn Library) {
    let uow = lib.uow();
    let db = rich_book(lib);
    let keep = book_use_cases::add_entry(&uow, db.id, sample_values(&db)).expect("entry");
    let gone = book_use_cases::add_entry(&uow, db.id, HashMap::new()).expect("entry");
    book_use_cases::delete_entry(&uow, db.id, gone.id).expect("delete");
    let deleted = book_use_cases::list_deleted_entries(&uow, db.id).expect("deleted");
    assert_eq!(ids(deleted.iter().map(|e| e.id)), vec![gone.id]);
    book_use_cases::restore_entry(&uow, db.id, gone.id).expect("restore");
    assert!(
        book_use_cases::list_deleted_entries(&uow, db.id)
            .expect("deleted")
            .is_empty()
    );
    assert!(matches!(
        book_use_cases::purge_entry(&uow, db.id, gone.id),
        Err(PinkhaError::InvalidOperation(_))
    ));
    book_use_cases::delete_entry(&uow, db.id, gone.id).expect("delete");
    book_use_cases::purge_entry(&uow, db.id, gone.id).expect("purge");
    let loaded = lib.books().load(db.id).expect("load");
    assert_eq!(ids(loaded.entries.iter().map(|e| e.id)), vec![keep.id]);
    // The row's file was a table row of its own (§ 9.1): it went to the trash.
    assert!(lib.in_trash(gone.id));
}

/// Renaming a row renames its leaf: through `update_entry_propagating_title`
/// in SQLite, and because the Title **is** the file name in the vault.
fn book_row_leaf_follows_its_title(lib: &dyn Library) {
    let uow = lib.uow();
    let db = rich_book(lib);
    let title = db
        .properties
        .iter()
        .find(|p| p.type_ == PropertyType::Title)
        .expect("title")
        .id;
    let (leaf_id, row_id) =
        use_cases::create_leaf_in_book(&uow, db.id, "Brouillon", HashMap::new()).expect("row");
    use_cases::update_entry_propagating_title(
        &uow,
        db.id,
        row_id,
        HashMap::from([(title, PropertyValue::Title(runs("Définitif")))]),
    )
    .expect("rename the row");
    assert_eq!(
        title_of(&lib.leaves().load(leaf_id).expect("leaf")),
        "Définitif"
    );
    let loaded = lib.books().load(db.id).expect("load");
    assert_eq!(
        loaded.entries[0].values.get(&title),
        Some(&PropertyValue::Title(runs("Définitif")))
    );
}

fn book_column_rename_keeps_every_value(lib: &dyn Library) {
    let uow = lib.uow();
    let db = rich_book(lib);
    let values = sample_values(&db);
    book_use_cases::add_entry(&uow, db.id, values.clone()).expect("entry");
    book_use_cases::add_entry(&uow, db.id, values.clone()).expect("entry");
    for (name, new) in [("Statut", "État"), ("Lu le", "Fini le")] {
        let column = db
            .properties
            .iter()
            .find(|p| p.name == name)
            .expect("column")
            .id;
        book_use_cases::rename_property(&uow, db.id, column, new).expect("rename");
    }
    let loaded = lib.books().load(db.id).expect("load");
    assert!(loaded.properties.iter().any(|p| p.name == "État"));
    for entry in &loaded.entries {
        assert_same_values(&entry.values, &values);
    }
}

/// Deliberate difference (§ 9.1): a row and its leaf are one file, so the
/// leaves leave with the book's folder and `delete_book_cascade` finds
/// nothing left to discard one by one. Both backends hide and restore them.
fn book_cascade_delete_and_restore(lib: &dyn Library) {
    let uow = lib.uow();
    let db = rich_book(lib);
    let (leaf_id, _) =
        use_cases::create_leaf_in_book(&uow, db.id, "Ligne", HashMap::new()).expect("row");
    let discarded = use_cases::delete_book_cascade(&uow, db.id).expect("cascade");
    assert_eq!(discarded, if lib.is_vault() { 0 } else { 1 });
    assert!(not_found(lib.leaves().load(leaf_id)));
    use_cases::restore_book_cascade(&uow, db.id).expect("restore");
    assert!(lib.leaves().load(leaf_id).is_ok());
    assert_eq!(lib.books().load(db.id).expect("book").entries.len(), 1);
}

/// The Books tab's drag-and-drop order: kept by the listing, by `load`, and
/// through a later save of the book — on SQLite the column and the blob are
/// written together, in a vault it is `pinkha.order` of the `.base`.
fn book_manual_order_survives_a_save_after_rename(lib: &dyn Library) {
    let (a, b) = (book("Premier"), book("Second"));
    lib.books().save(&a).expect("save");
    lib.books().save(&b).expect("save");
    lib.books().set_manual_order(&[b.id, a.id]).expect("order");
    let mut loaded = lib.books().load(a.id).expect("load");
    assert_eq!(loaded.manual_order, Some(1));
    loaded.title = runs("Premier, renommé");
    lib.books().save(&loaded).expect("save after rename");
    let order = |id: Uuid| {
        lib.books()
            .list_meta()
            .expect("list")
            .into_iter()
            .find(|m| m.id == id)
            .and_then(|m| m.manual_order)
    };
    assert_eq!((order(b.id), order(a.id)), (Some(0), Some(1)));
    let sorted =
        book_use_cases::list_books_sorted(&lib.uow(), book_use_cases::BookSortKey::Manual, true)
            .expect("sorted");
    let in_order: Vec<Uuid> = sorted.iter().map(|m| m.id).collect();
    assert_eq!(in_order, vec![b.id, a.id]);
}

/// The link to the next book is an id: neither book's new title breaks it.
/// A composted book is still listed with its own link, and can be relinked
/// where it is.
fn book_link_survives_renames_and_the_compost(lib: &dyn Library) {
    let (a, b, c) = (book("Tome 1"), book("Tome 2"), book("Tome 3"));
    for db in [&a, &b, &c] {
        lib.books().save(db).expect("save");
    }
    lib.books().set_next_book(a.id, Some(b.id)).expect("a → b");
    lib.books().set_next_book(b.id, Some(c.id)).expect("b → c");
    for id in [a.id, b.id] {
        let mut db = lib.books().load(id).expect("load");
        db.title = runs(&format!("Renommé {id}"));
        lib.books().save(&db).expect("rename");
    }
    assert_eq!(
        lib.books().load(a.id).expect("load").next_book_id,
        Some(b.id)
    );

    lib.books().delete(b.id).expect("discard");
    let link = |id: Uuid| {
        let links = lib.books().book_links().expect("links");
        let found = links.iter().find(|l| l.book_id == id).expect("listed");
        (found.next, found.live)
    };
    assert_eq!(link(a.id), (Some(b.id), true));
    assert_eq!(link(b.id), (Some(c.id), false));
    assert_eq!(link(c.id), (None, true));

    lib.books().set_next_book(b.id, None).expect("unlink");
    assert_eq!(link(b.id), (None, false), "still in the compost");
    assert!(not_found(lib.books().set_next_book(Uuid::new_v4(), None)));
}

/// A book was published when its latest row was; before it has any row,
/// when it was created. Compared as instants: a vault writes dates back in
/// its own spelling (§ 16).
fn book_meta_carries_its_publication_date(lib: &dyn Library) {
    let uow = lib.uow();
    let db = rich_book(lib);
    let meta = || {
        lib.books()
            .list_meta()
            .expect("list")
            .into_iter()
            .find(|m| m.id == db.id)
            .expect("listed")
    };
    let empty = meta();
    assert_eq!(empty.published_at, empty.created_at);

    let early = book_use_cases::add_entry(&uow, db.id, HashMap::new()).expect("entry");
    let late = book_use_cases::add_entry(&uow, db.id, HashMap::new()).expect("entry");
    book_use_cases::update_entry_published_at(&uow, db.id, early.id, "2030-01-01T00:00:00Z".into())
        .expect("publish");
    book_use_cases::update_entry_published_at(
        &uow,
        db.id,
        late.id,
        "2031-05-01T10:00:00+02:00".into(),
    )
    .expect("publish");
    let instant = |text: &str| chrono::DateTime::parse_from_rfc3339(text).expect("RFC 3339");
    assert_eq!(
        instant(&meta().published_at),
        instant("2031-05-01T08:00:00Z")
    );
}
