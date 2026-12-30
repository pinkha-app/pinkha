//! The migration's rules, one by one (plan), and whole runs into a vault in
//! memory: a clean run, a refused destination, a run again after a crash.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use uuid::Uuid;

use super::*;
use crate::domain::book::{Entry, Property, PropertyType, PropertyValue, View, ViewType};
use crate::domain::leaf::{Block, BlockContent, InlineText, Leaf};
use crate::infrastructure::migration::{MARKER_PATH, VaultTarget};
use crate::infrastructure::vault::dates::LocalZone;
use crate::infrastructure::vault::store::{MemoryFileSystem, StoreZone, VaultFileSystem};

fn runs(text: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: text.to_string(),
        styles: vec![],
    }]
}

fn leaf(title: &str) -> Leaf {
    let mut leaf = Leaf::new(runs(title));
    leaf.created_at = Some("2024-03-01T10:00:00Z".to_string());
    leaf
}

fn source_leaf(leaf: Leaf) -> SourceLeaf {
    SourceLeaf {
        listed_created_at: leaf.created_at.clone().unwrap_or_default(),
        leaf,
        deleted_at: None,
    }
}

fn shelf(name: &str, parent: Option<Uuid>) -> SourceShelf {
    let mut shelf = Shelf::new(name, parent);
    shelf.created_at = "2024-01-01T00:00:00Z".to_string();
    SourceShelf {
        shelf,
        deleted_at: None,
    }
}

fn book(title: &str, properties: Vec<Property>) -> Book {
    let mut book = Book::new(runs(title), properties);
    book.created_at = Some("2023-05-05T05:05:05Z".to_string());
    book
}

fn source_book(book: Book) -> SourceBook {
    SourceBook {
        listed_created_at: book.created_at.clone().unwrap_or_default(),
        book,
        deleted_at: None,
    }
}

fn no_assets(_: &str) -> bool {
    false
}

fn planned(plan: &Plan, id: Uuid) -> &PlannedLeaf {
    plan.leaves
        .iter()
        .find(|l| l.leaf.id == id)
        .unwrap_or_else(|| panic!("leaf {id} not planned"))
}

fn tally(plan: &Plan, n: Normalisation) -> u32 {
    plan.tally.get(&n).copied().unwrap_or(0)
}

// ------------------------------------------------------------------- plan

#[test]
fn parents_come_before_their_children() {
    let root = shelf("Root", None);
    let child = shelf("Child", Some(root.shelf.id));
    let grandchild = shelf("Grandchild", Some(child.shelf.id));
    let mut parent = leaf("Parent");
    parent.shelf_id = Some(child.shelf.id);
    let mut sub = leaf("Sub");
    sub.parent_leaf_id = Some(parent.id);
    sub.shelf_id = Some(child.shelf.id);
    let mut subsub = leaf("Subsub");
    subsub.parent_leaf_id = Some(sub.id);
    subsub.shelf_id = Some(child.shelf.id);
    let source = SourceLibrary {
        // Children listed first, on purpose.
        leaves: vec![
            source_leaf(subsub.clone()),
            source_leaf(sub.clone()),
            source_leaf(parent.clone()),
        ],
        books: vec![],
        shelves: vec![grandchild.clone(), child.clone(), root.clone()],
    };
    let plan = super::plan(&source, &no_assets);
    let shelf_order: Vec<Uuid> = plan.shelves.iter().map(|s| s.shelf.id).collect();
    assert_eq!(
        shelf_order,
        vec![root.shelf.id, child.shelf.id, grandchild.shelf.id]
    );
    let leaf_order: Vec<Uuid> = plan.leaves.iter().map(|l| l.leaf.id).collect();
    assert_eq!(leaf_order, vec![parent.id, sub.id, subsub.id]);
    assert!(plan.tally.is_empty(), "{:?}", plan.tally);
}

#[test]
fn a_live_leaf_under_a_discarded_parent_or_shelf_comes_to_the_root() {
    let mut gone_shelf = shelf("Gone", None);
    gone_shelf.deleted_at = Some("2025-01-01T00:00:00Z".into());
    let mut parent = leaf("Parent");
    let parent_id = parent.id;
    parent.shelf_id = None;
    let mut discarded_parent = source_leaf(parent);
    discarded_parent.deleted_at = Some("2025-02-02T00:00:00Z".into());
    let mut orphan = leaf("Orphan");
    orphan.parent_leaf_id = Some(parent_id);
    let mut shelved = leaf("Shelved");
    shelved.shelf_id = Some(gone_shelf.shelf.id);
    let mut dangling = leaf("Dangling");
    dangling.parent_leaf_id = Some(Uuid::new_v4());
    let source = SourceLibrary {
        leaves: vec![
            discarded_parent,
            source_leaf(orphan.clone()),
            source_leaf(shelved.clone()),
            source_leaf(dangling.clone()),
        ],
        books: vec![],
        shelves: vec![gone_shelf],
    };
    let plan = super::plan(&source, &no_assets);
    assert_eq!(planned(&plan, orphan.id).leaf.parent_leaf_id, None);
    assert_eq!(planned(&plan, shelved.id).leaf.shelf_id, None);
    assert_eq!(planned(&plan, dangling.id).leaf.parent_leaf_id, None);
    assert_eq!(tally(&plan, Normalisation::ParentCleared), 2);
    assert_eq!(tally(&plan, Normalisation::ShelfCleared), 1);
    assert_eq!(planned(&plan, parent_id).place, ItemPlace::Compost);
}

#[test]
fn a_cycle_of_parents_is_broken() {
    let mut a = leaf("A");
    let mut b = leaf("B");
    a.parent_leaf_id = Some(b.id);
    b.parent_leaf_id = Some(a.id);
    let source = SourceLibrary {
        leaves: vec![source_leaf(a.clone()), source_leaf(b.clone())],
        ..SourceLibrary::default()
    };
    let plan = super::plan(&source, &no_assets);
    assert_eq!(planned(&plan, a.id).leaf.parent_leaf_id, None);
    assert_eq!(planned(&plan, b.id).leaf.parent_leaf_id, None);

    let mut s1 = shelf("S1", None);
    let s2 = shelf("S2", Some(s1.shelf.id));
    s1.shelf.parent_id = Some(s2.shelf.id);
    let source = SourceLibrary {
        shelves: vec![s1, s2],
        ..SourceLibrary::default()
    };
    let plan = super::plan(&source, &no_assets);
    assert!(plan.shelves.iter().all(|s| s.shelf.parent_id.is_none()));
    assert_eq!(tally(&plan, Normalisation::ShelfParentCleared), 2);
}

#[test]
fn a_subpage_is_in_its_parents_shelf() {
    let s = shelf("Shelf", None);
    let mut parent = leaf("Parent");
    parent.shelf_id = Some(s.shelf.id);
    let mut sub = leaf("Sub");
    sub.parent_leaf_id = Some(parent.id);
    let source = SourceLibrary {
        leaves: vec![source_leaf(parent), source_leaf(sub.clone())],
        books: vec![],
        shelves: vec![s.clone()],
    };
    let plan = super::plan(&source, &no_assets);
    assert_eq!(planned(&plan, sub.id).leaf.shelf_id, Some(s.shelf.id));
    assert_eq!(tally(&plan, Normalisation::SubpageShelfFollowsParent), 1);
}

#[test]
fn rows_become_leaves_with_one_id_and_one_set_of_dates() {
    let title = Property::new("Name", PropertyType::Title);
    let page = Property::new(crate::domain::book::PAGE_LINK_PROPERTY, PropertyType::Text);
    let created = Property::new("created", PropertyType::Text);
    let dup_a = Property::new("Notes", PropertyType::Text);
    let dup_b = Property::new("notes", PropertyType::Number);
    let relation_book = Uuid::new_v4();
    let relation = Property::new(
        "Link",
        PropertyType::Relation {
            book_id: relation_book,
        },
    );
    let mut b = book(
        "Reading",
        vec![
            title.clone(),
            page.clone(),
            created.clone(),
            dup_a.clone(),
            dup_b.clone(),
            relation.clone(),
        ],
    );
    let mut bound = leaf("Old title");
    bound.shelf_id = Some(Uuid::new_v4());
    bound.published_at = "2020-01-01T00:00:00Z".into();
    let mut values = HashMap::new();
    values.insert(title.id, PropertyValue::Title(runs("Row title")));
    values.insert(page.id, PropertyValue::Text(bound.id.to_string()));
    let mut with_leaf = Entry::with_leaf(values, bound.id);
    with_leaf.created_at = "2019-01-01T00:00:00Z".into();
    with_leaf.published_at = "2021-06-01T00:00:00Z".into();
    let entry_id = with_leaf.id;
    let mut tabular_values = HashMap::new();
    tabular_values.insert(title.id, PropertyValue::Title(runs("Tabular")));
    tabular_values.insert(relation.id, PropertyValue::Relation(vec![entry_id]));
    let tabular = Entry::new(tabular_values);
    let tabular_id = tabular.id;
    let mut dangling = Entry::with_leaf(HashMap::new(), Uuid::new_v4());
    dangling.created_at = "2018-01-01T00:00:00Z".into();
    b.entries = vec![with_leaf, tabular, dangling];
    b.views = vec![View::new("All", ViewType::Kanban { group_by: page.id })];

    let source = SourceLibrary {
        leaves: vec![source_leaf(bound.clone())],
        books: vec![source_book(b.clone())],
        shelves: vec![],
    };
    let plan = super::plan(&source, &no_assets);
    let written = &plan.books[0].book;
    // § 12: the page-link column is gone, with what pointed at it.
    assert!(written.properties.iter().all(|p| p.id != page.id));
    assert_eq!(written.views[0].type_, ViewType::Table);
    // § 9.6: reserved and duplicate names.
    let name = |id: Uuid| {
        written
            .properties
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.clone())
    };
    assert_eq!(name(created.id).as_deref(), Some("created (colonne)"));
    assert_eq!(name(dup_a.id).as_deref(), Some("Notes"));
    assert_eq!(name(dup_b.id).as_deref(), Some("notes 2"));
    // One file per row: the bound row takes its leaf's id; the others
    // become leaves with their own id.
    let ids: Vec<Uuid> = written.entries.iter().map(|e| e.id).collect();
    assert_eq!(ids[0], bound.id);
    assert_eq!(ids[1], tabular_id);
    assert!(written.entries.iter().all(|e| e.leaf_id == Some(e.id)));
    // The relation follows the id the row took.
    assert_eq!(
        written.entries[1].values.get(&relation.id),
        Some(&PropertyValue::Relation(vec![bound.id]))
    );
    // The row's title and publication date win; its creation date follows
    // the leaf; the leaf leaves its shelf for the book's folder.
    let row_leaf = planned(&plan, bound.id);
    assert_eq!(row_leaf.leaf.title, runs("Row title"));
    assert_eq!(row_leaf.leaf.published_at, "2021-06-01T00:00:00Z");
    assert_eq!(row_leaf.leaf.shelf_id, None);
    assert_eq!(row_leaf.book, Some(written.id));
    assert_eq!(written.entries[0].created_at, "2024-03-01T10:00:00Z");
    assert_eq!(planned(&plan, tabular_id).leaf.title, runs("Tabular"));
    for n in [
        Normalisation::PageLinkColumnDropped,
        Normalisation::ReservedColumnRenamed,
        Normalisation::DuplicateColumnRenamed,
        Normalisation::EntryIdBecameLeafId,
        Normalisation::TabularRowBecameLeaf,
        Normalisation::DanglingRowLeaf,
        Normalisation::RowTitleWins,
        Normalisation::RowPublishDateWins,
        Normalisation::RowCreatedFollowsLeaf,
        Normalisation::BoundLeafLeftShelf,
    ] {
        assert_eq!(tally(&plan, n), 1, "{n:?}");
    }
}

#[test]
fn a_leaf_bound_to_two_books_stays_in_the_oldest_live_one() {
    let title = Property::new("Name", PropertyType::Title);
    let shared = leaf("Shared");
    let mut older = book("Older", vec![title.clone()]);
    older.created_at = Some("2020-01-01T00:00:00Z".into());
    older.entries = vec![Entry::with_leaf(HashMap::new(), shared.id)];
    let mut newer = book("Newer", vec![title.clone()]);
    newer.created_at = Some("2022-01-01T00:00:00Z".into());
    let second = Entry::with_leaf(HashMap::new(), shared.id);
    let second_id = second.id;
    newer.entries = vec![second];
    let source = SourceLibrary {
        leaves: vec![source_leaf(shared.clone())],
        // The newer listed first: order of creation decides, not listing.
        books: vec![source_book(newer.clone()), source_book(older.clone())],
        shelves: vec![],
    };
    let plan = super::plan(&source, &no_assets);
    assert_eq!(planned(&plan, shared.id).book, Some(older.id));
    let link = planned(&plan, second_id);
    assert_eq!(link.book, Some(newer.id));
    assert!(matches!(
        &link.leaf.blocks[0].content,
        BlockContent::Text(runs) if runs[0].styles.iter().any(|s| matches!(s,
            crate::domain::leaf::InlineStyle::Link(url) if url.ends_with(&shared.id.to_string())))
    ));
    assert_eq!(tally(&plan, Normalisation::LeafInSeveralBooks), 1);
}

#[test]
fn a_row_and_its_leaf_share_one_state() {
    let title = Property::new("Name", PropertyType::Title);
    let live_leaf = leaf("Live leaf, discarded row");
    let gone_leaf = leaf("Discarded leaf, live row");
    let mut b = book("Book", vec![title]);
    let mut discarded_row = Entry::with_leaf(HashMap::new(), live_leaf.id);
    discarded_row.deleted_at = Some("2025-05-05T00:00:00Z".into());
    b.entries = vec![
        discarded_row,
        Entry::with_leaf(HashMap::new(), gone_leaf.id),
    ];
    let mut gone = source_leaf(gone_leaf.clone());
    gone.deleted_at = Some("2025-05-06T00:00:00Z".into());
    let source = SourceLibrary {
        leaves: vec![source_leaf(live_leaf.clone()), gone],
        books: vec![source_book(b)],
        shelves: vec![],
    };
    let plan = super::plan(&source, &no_assets);
    assert_eq!(planned(&plan, live_leaf.id).place, ItemPlace::Live);
    assert_eq!(planned(&plan, gone_leaf.id).place, ItemPlace::Live);
    assert!(
        plan.books[0]
            .book
            .entries
            .iter()
            .all(|e| e.deleted_at.is_none())
    );
    assert_eq!(tally(&plan, Normalisation::RowAndLeafStateJoined), 2);
}

#[test]
fn the_rows_of_a_discarded_book_go_with_it_but_a_live_leaf_stays() {
    let title = Property::new("Name", PropertyType::Title);
    let gone_row = leaf("Discarded row");
    let live_row = leaf("Live row");
    let mut b = book("Book", vec![title]);
    let mut entry = Entry::with_leaf(HashMap::new(), gone_row.id);
    entry.deleted_at = Some("2025-01-01T00:00:00Z".into());
    let live_entry = Entry::with_leaf(HashMap::new(), live_row.id);
    let live_entry_id = live_entry.id;
    b.entries = vec![entry, live_entry];
    let mut discarded = source_book(b);
    discarded.deleted_at = Some("2025-02-01T00:00:00Z".into());
    let mut gone = source_leaf(gone_row.clone());
    gone.deleted_at = Some("2025-01-01T00:00:00Z".into());
    let source = SourceLibrary {
        leaves: vec![gone, source_leaf(live_row.clone())],
        books: vec![discarded],
        shelves: vec![],
    };
    let plan = super::plan(&source, &no_assets);
    assert_eq!(
        planned(&plan, gone_row.id).place,
        ItemPlace::InsideComposted
    );
    assert_eq!(plan.books[0].book.entries[0].deleted_at, None);
    // The live leaf stays in the Library; the discarded book keeps a row
    // that links to it.
    let kept = planned(&plan, live_row.id);
    assert_eq!(kept.place, ItemPlace::Live);
    assert_eq!(kept.book, None);
    let link = planned(&plan, live_entry_id);
    assert_eq!(link.place, ItemPlace::InsideComposted);
    assert_eq!(link.leaf.title, runs("Live row"));
    assert_eq!(tally(&plan, Normalisation::RowsOfCompostedBook), 2);
}

#[test]
fn missing_creation_dates_come_from_the_listing() {
    let mut l = leaf("No date");
    l.created_at = None;
    let source = SourceLibrary {
        leaves: vec![SourceLeaf {
            leaf: l.clone(),
            deleted_at: None,
            listed_created_at: "2022-02-02T02:02:02Z".into(),
        }],
        ..SourceLibrary::default()
    };
    let plan = super::plan(&source, &no_assets);
    assert_eq!(
        planned(&plan, l.id).leaf.created_at.as_deref(),
        Some("2022-02-02T02:02:02Z")
    );
    assert_eq!(tally(&plan, Normalisation::CreatedAtFromIndex), 1);
}

#[test]
fn pictures_are_collected_from_covers_icons_and_image_blocks() {
    let mut l = leaf("Pictures");
    l.cover = Some("c0ffee00-0000-0000-0000-000000000001.jpg".into());
    l.icon = Some("📕".into());
    let mut image = Block::new(BlockContent::Image {
        file: "c0ffee00-0000-0000-0000-000000000002.png".into(),
        caption: vec![],
        width: Default::default(),
    });
    image.children.push(Block::new(BlockContent::Image {
        file: "elsewhere/x.png".into(),
        caption: vec![],
        width: Default::default(),
    }));
    l.blocks.push(image);
    let source = SourceLibrary {
        leaves: vec![source_leaf(l)],
        ..SourceLibrary::default()
    };
    let is_file = |v: &str| v.ends_with(".jpg") || v.ends_with(".png");
    let plan = super::plan(&source, &is_file);
    let names: Vec<(AssetKind, &str)> = plan.assets.iter().map(|(k, n)| (*k, n.as_str())).collect();
    assert_eq!(
        names,
        vec![
            (AssetKind::Cover, "c0ffee00-0000-0000-0000-000000000001.jpg"),
            (AssetKind::Image, "c0ffee00-0000-0000-0000-000000000002.png"),
        ]
    );
    assert_eq!(tally(&plan, Normalisation::ImagePathKept), 1);
}

// -------------------------------------------------------------- whole runs

struct Fixed {
    library: SourceLibrary,
    snapshots: RefCell<u32>,
}

impl ClassicLibrary for Fixed {
    fn take_snapshot(&self) -> Result<String, PinkhaError> {
        *self.snapshots.borrow_mut() += 1;
        Ok("snapshots/pinkha-test-before-vault.db".to_string())
    }

    fn read_snapshot(&self, _path: &str) -> Result<SourceLibrary, PinkhaError> {
        Ok(self.library.clone())
    }
}

struct Pictures(HashMap<String, Vec<u8>>);

impl AssetSource for Pictures {
    fn read_asset(&self, _kind: AssetKind, name: &str) -> Result<Option<Vec<u8>>, PinkhaError> {
        Ok(self.0.get(name).cloned())
    }

    fn asset_file(&self, _kind: AssetKind, _name: &str) -> Option<std::path::PathBuf> {
        None
    }
}

fn target(fs: Arc<MemoryFileSystem>) -> VaultTarget {
    VaultTarget::new(
        fs,
        ":memory:",
        None,
        Box::new(|| Box::new(LocalZone) as Box<dyn StoreZone>),
    )
}

fn small_library() -> (SourceLibrary, HashMap<String, Vec<u8>>) {
    let s = shelf("Recipes", None);
    let mut parent = leaf("Bread");
    parent.shelf_id = Some(s.shelf.id);
    parent.cover = Some("c0ffee00-0000-0000-0000-000000000001.jpg".into());
    parent
        .blocks
        .push(Block::new(BlockContent::Text(runs("Flour, water."))));
    let mut sub = leaf("Starter");
    sub.parent_leaf_id = Some(parent.id);
    sub.shelf_id = Some(s.shelf.id);
    parent
        .blocks
        .push(Block::new(BlockContent::Leaf { id: sub.id }));
    let mut gone = source_leaf(leaf("Old recipe"));
    gone.leaf.shelf_id = Some(s.shelf.id);
    gone.deleted_at = Some("2025-03-03T03:03:03Z".into());
    let title = Property::new("Name", PropertyType::Title);
    let rating = Property::new("Rating", PropertyType::Number);
    let mut b = book("Reading", vec![title.clone(), rating.clone()]);
    let row = leaf("Dune");
    let mut values = HashMap::new();
    values.insert(title.id, PropertyValue::Title(runs("Dune")));
    values.insert(rating.id, PropertyValue::Number(5.0));
    let mut entry = Entry::with_leaf(values, row.id);
    entry.created_at = row.created_at.clone().unwrap_or_default();
    entry.published_at = entry.created_at.clone();
    b.entries = vec![entry];
    let library = SourceLibrary {
        leaves: vec![
            source_leaf(parent),
            source_leaf(sub),
            gone,
            source_leaf(row),
        ],
        books: vec![source_book(b)],
        shelves: vec![s],
    };
    let mut pictures = HashMap::new();
    pictures.insert(
        "c0ffee00-0000-0000-0000-000000000001.jpg".to_string(),
        vec![0xFF, 0xD8, 0xFF],
    );
    (library, pictures)
}

#[test]
fn a_run_writes_everything_and_reads_back_clean() {
    let (library, pictures) = small_library();
    let classic = Fixed {
        library,
        snapshots: RefCell::new(0),
    };
    let fs = Arc::new(MemoryFileSystem::new());
    let steps = RefCell::new(Vec::new());
    let report =
        migrate_library_to_vault(&classic, &Pictures(pictures), &target(fs.clone()), &|p| {
            steps.borrow_mut().push(p.step)
        })
        .expect("migration");
    assert!(report.is_clean(), "{}", report.render_text(true));
    assert_eq!(*classic.snapshots.borrow(), 1);
    assert_eq!(report.vault, report.source);
    assert_eq!(report.assets.copied, 1);
    assert_eq!(steps.borrow().first(), Some(&MigrationStep::Snapshot));
    assert_eq!(steps.borrow().last(), Some(&MigrationStep::Verify));
    let files = fs.files();
    assert!(files.contains_key("_assets/c0ffee00-0000-0000-0000-000000000001.jpg"));
    assert!(files.keys().any(|p| p.starts_with(".trash/")));
    assert!(
        files
            .get(MARKER_PATH)
            .is_some_and(|m| m.contains("verified"))
    );
    // Pinkha writes no `.obsidian/`, and the vault holds no block id.
    assert!(!files.keys().any(|p| p.starts_with(".obsidian")));

    // Done once: a second run refuses.
    let again = migrate_library_to_vault(
        &classic,
        &Pictures(HashMap::new()),
        &target(fs.clone()),
        &|_| {},
    );
    assert!(matches!(again, Err(PinkhaError::InvalidOperation(_))));
    assert_eq!(
        *classic.snapshots.borrow(),
        1,
        "refused before any snapshot"
    );
}

#[test]
fn a_folder_with_anything_but_obsidian_is_refused() {
    let (library, _) = small_library();
    let classic = Fixed {
        library,
        snapshots: RefCell::new(0),
    };
    let fs = Arc::new(MemoryFileSystem::new());
    fs.write_atomic("Notes/Mine.md", "# mine").expect("write");
    let refused = migrate_library_to_vault(
        &classic,
        &Pictures(HashMap::new()),
        &target(fs.clone()),
        &|_| {},
    );
    assert!(refused.is_err());
    assert_eq!(*classic.snapshots.borrow(), 0);
    assert_eq!(fs.files().len(), 1, "nothing written");

    // Obsidian's settings are allowed, and left byte for byte.
    let fs = Arc::new(MemoryFileSystem::new());
    fs.write_atomic(".obsidian/app.json", "{\"x\":1}")
        .expect("write");
    let report = migrate_library_to_vault(
        &classic,
        &Pictures(HashMap::new()),
        &target(fs.clone()),
        &|_| {},
    )
    .expect("migration into an Obsidian vault");
    assert!(report.mismatches.is_empty(), "{}", report.render_text(true));
    assert_eq!(
        fs.files().get(".obsidian/app.json").map(String::as_str),
        Some("{\"x\":1}")
    );
}

#[test]
fn a_run_again_after_a_crash_converges() {
    let (library, pictures) = small_library();
    let classic = Fixed {
        library,
        snapshots: RefCell::new(0),
    };
    let fs = Arc::new(MemoryFileSystem::new());
    migrate_library_to_vault(
        &classic,
        &Pictures(pictures.clone()),
        &target(fs.clone()),
        &|_| {},
    )
    .expect("first run");
    let before: HashSet<String> = fs.files().keys().cloned().collect();
    // As if the run had stopped before its end.
    let marker = fs
        .files()
        .get(MARKER_PATH)
        .cloned()
        .unwrap_or_default()
        .replace("verified", "writing");
    fs.write_atomic(MARKER_PATH, &marker).expect("marker");
    assert_eq!(
        crate::infrastructure::migration::destination_state(fs.as_ref()).ok(),
        Some(DestinationState::Interrupted)
    );
    let report =
        migrate_library_to_vault(&classic, &Pictures(pictures), &target(fs.clone()), &|_| {})
            .expect("second run");
    assert!(report.is_clean(), "{}", report.render_text(true));
    assert!(report.resumed);
    assert_eq!(report.assets.already_there, 1);
    let after: HashSet<String> = fs.files().keys().cloned().collect();
    assert_eq!(before, after, "the same files, no duplicates");
}

#[test]
fn heic_pictures_are_copied_and_named_in_a_warning() {
    let (mut library, mut pictures) = small_library();
    let photo = "0a0a0a0a-0000-0000-0000-000000000002.HEIC";
    let scan = "0b0b0b0b-0000-0000-0000-000000000003.heif";
    let absent = "0c0c0c0c-0000-0000-0000-000000000004.heic";
    for name in [photo, scan, absent] {
        library.leaves[0]
            .leaf
            .blocks
            .push(Block::new(BlockContent::Image {
                file: name.into(),
                caption: Vec::new(),
                width: Default::default(),
            }));
    }
    pictures.insert(photo.to_string(), vec![1, 2, 3]);
    pictures.insert(scan.to_string(), vec![4, 5, 6]);
    let classic = Fixed {
        library,
        snapshots: RefCell::new(0),
    };
    let fs = Arc::new(MemoryFileSystem::new());
    let report =
        migrate_library_to_vault(&classic, &Pictures(pictures), &target(fs.clone()), &|_| {})
            .expect("migration");

    // Copied as they are: a warning, not a reason to refuse the vault.
    assert!(fs.files().contains_key(&format!("_assets/{photo}")));
    assert_eq!(
        report.assets.heic, 2,
        "the missing one is counted as missing"
    );
    assert_eq!(report.assets.heic_files, vec![photo, scan]);
    assert_eq!(report.assets.missing, 1);
    let text = report.render_text(false);
    assert!(text.contains("warning   2 HEIC picture(s)"), "{text}");
    assert!(text.contains(photo) && text.contains(scan));
}

#[test]
fn a_heic_warning_names_only_the_file() {
    assert!(report::is_heic("a.HeIc") && report::is_heic("b.heif"));
    assert!(!report::is_heic("c.jpg") && !report::is_heic("heic"));
    assert_eq!(report::bare_name("Photos/Trip to Rome/x.heic"), "x.heic");
    assert_eq!(report::bare_name("x.heic"), "x.heic");
}

#[test]
fn the_report_holds_no_content() {
    let mismatch = Mismatch {
        kind: ItemKind::Leaf,
        id: Uuid::nil(),
        field: "blocks[3].children[0]: content (Text read back as Raw)".into(),
    };
    assert_eq!(
        mismatch.category(),
        "blocks: content (Text read back as Raw)"
    );
    let report = MigrationReport {
        mismatches: vec![mismatch],
        ..MigrationReport::default()
    };
    let text = report.render_text(true);
    assert!(text.contains("NOT CLEAN"));
    assert!(text.contains("blocks: content (Text read back as Raw)"));
}
