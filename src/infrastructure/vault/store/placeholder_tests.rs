//! iCloud placeholders in the store (PHASE-2-VAULT-APP § 3.2): a file whose
//! bytes are not on the device is **not** a deletion, and is never written.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::FixedOffset;

use super::*;
use crate::application::book_repository::BookRepository;
use crate::application::repository::LeafRepository;
use crate::application::shelf_repository::ShelfRepository;
use crate::domain::book::{Book, Entry, Property, PropertyType, PropertyValue};
use crate::infrastructure::vault::leaf_format::provisional_leaf_id;

fn runs(text: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: text.into(),
        styles: vec![],
    }]
}

fn open(fs: &Arc<MemoryFileSystem>) -> MarkdownVaultStore {
    MarkdownVaultStore::open(
        fs.clone(),
        ":memory:",
        Box::new(FixedOffset::east_opt(3600).expect("offset")),
    )
    .expect("open")
}

fn titles(store: &MarkdownVaultStore) -> HashMap<Uuid, String> {
    LeafRepository::list(store)
        .expect("list")
        .into_iter()
        .map(|m| (m.id, plain(&m.title)))
        .collect()
}

/// A shelf with a leaf that links to another, both written by Pinkha.
fn library() -> (MarkdownVaultStore, Arc<MemoryFileSystem>, Uuid, Uuid) {
    let (store, fs) = MarkdownVaultStore::in_memory().expect("store");
    let shelf = ShelfRepository::create(&store, "Cuisine", None).expect("shelf");
    let mut pain = Leaf::new(runs("Pain"));
    pain.icon = Some("🍞".into());
    let levain = Leaf::new(runs("Levain"));
    pain.blocks
        .push(crate::domain::leaf::Block::new(BlockContent::Text(vec![
            InlineText {
                content: "voir".into(),
                styles: vec![InlineStyle::Link(format!("pinkha://leaf/{}", levain.id))],
            },
        ])));
    LeafRepository::save(&store, &levain).expect("levain");
    LeafRepository::save(&store, &pain).expect("pain");
    LeafRepository::move_to_shelf(&store, pain.id, Some(shelf.id)).expect("shelve");
    (store, fs, pain.id, levain.id)
}

use crate::domain::leaf::Leaf;

#[test]
fn a_placeholder_is_not_a_deletion() {
    let (store, fs, pain, levain) = library();
    let before = titles(&store);
    let pain_path = store.leaf_path(pain).expect("path").expect("indexed");
    let levain_path = store.leaf_path(levain).expect("path").expect("indexed");
    let meta_before = LeafRepository::load_meta(&store, pain).expect("meta");

    // iCloud evicts both files from the device.
    assert!(fs.set_download(&pain_path, Download::NotDownloaded));
    assert!(fs.set_download(&levain_path, Download::NotDownloaded));
    fs.clear_writes();
    store.rebuild_index().expect("a rebuild meets placeholders");

    // Both still listed, under the same id, with what the index knew.
    assert_eq!(titles(&store), before);
    let meta = LeafRepository::load_meta(&store, pain).expect("meta");
    assert_eq!(meta.icon.as_deref(), Some("🍞"));
    assert_eq!(meta.shelf_id, meta_before.shelf_id);
    let mut unavailable = store.unavailable_leaves().expect("unavailable");
    unavailable.sort();
    let mut expected = vec![pain, levain];
    expected.sort();
    assert_eq!(unavailable, expected);
    // Its links are kept: the backlink of Levain still points from Pain.
    let backlinks = store
        .with(|v| v.index.sources_linking_to(&[levain]))
        .expect("links");
    assert_eq!(backlinks, vec![pain]);

    // Opening one asks for its download, and reads nothing.
    let refused = LeafRepository::load(&store, pain).unwrap_err();
    assert!(
        matches!(&refused, PinkhaError::NotDownloaded { path } if *path == pain_path),
        "{refused:?}"
    );
    // (The rebuild's first read of each placeholder asked already.)
    assert_eq!(fs.requested_downloads().last(), Some(&pain_path));
    assert!(fs.writes().is_empty(), "{:?}", fs.writes());

    // Downloaded again: readable, same ids, nothing written by the return.
    fs.set_download(&pain_path, Download::Local);
    fs.set_download(&levain_path, Download::Local);
    store.rebuild_index().expect("rebuild");
    assert_eq!(titles(&store), before);
    assert!(store.unavailable_leaves().expect("none").is_empty());
    let leaf = LeafRepository::load(&store, pain).expect("readable again");
    assert_eq!(plain(&leaf.title), "Pain");
    assert!(fs.writes().is_empty(), "{:?}", fs.writes());
}

#[test]
fn a_placeholder_never_seen_gets_a_provisional_record_named_after_its_file() {
    let fs = Arc::new(MemoryFileSystem::new());
    fs.write_atomic(
        "Notes/Fait sur le Mac.md",
        "---\nid: 6a1b8d52-6c3f-4b7e-9d65-0a4b1c2d3e4f\n---\n\nTexte.\n",
    )
    .expect("seed");
    fs.write_atomic("Notes/Lue.md", "Lue.\n").expect("seed");
    fs.set_download("Notes/Fait sur le Mac.md", Download::NotDownloaded);
    fs.clear_writes();
    let store = open(&fs);

    let id = provisional_leaf_id("Notes/Fait sur le Mac.md");
    let all = titles(&store);
    assert_eq!(all.get(&id).map(String::as_str), Some("Fait sur le Mac"));
    assert_eq!(all.len(), 2);
    assert_eq!(store.unavailable_leaves().expect("unavailable"), vec![id]);
    // It sits in its shelf like the other leaf.
    let shelves = ShelfRepository::list(&store).expect("shelves");
    assert_eq!(shelves.len(), 1);
    let in_shelf = LeafRepository::list_by_shelf(&store, Some(shelves[0].id)).expect("shelf");
    assert_eq!(in_shelf.len(), 2);
    assert!(fs.writes().is_empty());

    // Once downloaded, the id its file states takes over.
    fs.set_download("Notes/Fait sur le Mac.md", Download::Local);
    store.rebuild_index().expect("rebuild");
    let stated = Uuid::parse_str("6a1b8d52-6c3f-4b7e-9d65-0a4b1c2d3e4f").expect("uuid");
    assert!(titles(&store).contains_key(&stated));
    assert!(store.unavailable_leaves().expect("none").is_empty());
}

#[test]
fn a_write_on_a_placeholder_is_refused_and_touches_nothing() {
    let (store, fs, pain, levain) = library();
    let pain_path = store.leaf_path(pain).expect("path").expect("indexed");
    let mut edited = LeafRepository::load(&store, pain).expect("loaded before");
    fs.set_download(&pain_path, Download::NotDownloaded);
    store.rebuild_index().expect("rebuild");
    let files = fs.files();
    fs.clear_writes();

    edited.title = runs("Pain de campagne");
    let refusals = [
        LeafRepository::save(&store, &edited).unwrap_err(),
        LeafRepository::delete(&store, pain).unwrap_err(),
        LeafRepository::set_pinned(&store, pain, true).unwrap_err(),
        LeafRepository::move_to_shelf(&store, pain, None).unwrap_err(),
    ];
    for refused in &refusals {
        assert!(
            matches!(refused, PinkhaError::NotDownloaded { .. }),
            "{refused:?}"
        );
    }
    // Renaming the leaf it links to would rewrite it: refused as well.
    let mut renamed = LeafRepository::load(&store, levain).expect("levain");
    renamed.title = runs("Levain naturel");
    assert!(matches!(
        LeafRepository::save(&store, &renamed),
        Err(PinkhaError::NotDownloaded { .. })
    ));
    assert_eq!(fs.files(), files, "not one byte changed");
    assert!(fs.writes().is_empty(), "{:?}", fs.writes());
    assert_eq!(store.leaf_path(pain).expect("path"), Some(pain_path));
}

#[test]
fn a_shelf_and_a_book_whose_files_are_placeholders_keep_their_identity() {
    let (store, fs) = MarkdownVaultStore::in_memory().expect("store");
    let shelf = ShelfRepository::create(&store, "Cuisine", None).expect("shelf");
    let mut book = Book::new(
        runs("Lectures"),
        vec![
            Property::new("Titre", PropertyType::Title),
            Property::new("Pages", PropertyType::Number),
        ],
    );
    let pages = book.properties[1].id;
    book.entries.push(Entry::new(HashMap::from([
        (book.properties[0].id, PropertyValue::Title(runs("Dune"))),
        (pages, PropertyValue::Number(412.0)),
    ])));
    BookRepository::save(&store, &book).expect("book");
    let shelf_dir = store.shelf_path(shelf.id).expect("path").expect("shelf");
    let book_dir = store.book_path(book.id).expect("path").expect("book");
    let leaves_before = titles(&store);

    fs.set_download(
        &format!("{shelf_dir}/.pinkha.yaml"),
        Download::NotDownloaded,
    );
    fs.set_download(
        &format!("{book_dir}/Lectures.base"),
        Download::NotDownloaded,
    );
    fs.clear_writes();
    store.rebuild_index().expect("rebuild");

    let shelves = ShelfRepository::list(&store).expect("shelves");
    assert_eq!(shelves.len(), 1);
    assert_eq!(
        (shelves[0].id, shelves[0].name.as_str()),
        (shelf.id, "Cuisine")
    );
    let books = BookRepository::list_meta(&store).expect("books");
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].id, book.id, "still a book, not a shelf");
    assert_eq!(titles(&store), leaves_before, "its row is still listed");
    // Opening the book needs its `.base`.
    assert!(matches!(
        BookRepository::load(&store, book.id),
        Err(PinkhaError::NotDownloaded { .. })
    ));
    assert!(fs.writes().is_empty(), "{:?}", fs.writes());

    fs.set_download(&format!("{book_dir}/Lectures.base"), Download::Local);
    store.rebuild_index().expect("rebuild");
    let loaded = BookRepository::load(&store, book.id).expect("book");
    assert_eq!(
        loaded.entries[0].values.get(&pages),
        Some(&PropertyValue::Number(412.0))
    );
}

#[test]
fn a_column_rename_waits_for_a_placeholder_row() {
    let (store, fs) = MarkdownVaultStore::in_memory().expect("store");
    let mut book = Book::new(
        runs("Lectures"),
        vec![
            Property::new("Titre", PropertyType::Title),
            Property::new("Statut", PropertyType::Selection(vec!["Lu".into()])),
        ],
    );
    let statut = book.properties[1].id;
    for title in ["Dune", "Solaris"] {
        book.entries.push(Entry::new(HashMap::from([
            (book.properties[0].id, PropertyValue::Title(runs(title))),
            (statut, PropertyValue::Selection(Some("Lu".into()))),
        ])));
    }
    BookRepository::save(&store, &book).expect("save");
    let base = fs.read("Lectures/Lectures.base").expect("base");
    let marked = base.replacen("name: Statut", "name: État\n      renamed_from: Statut", 1);
    fs.write_atomic("Lectures/Lectures.base", &marked)
        .expect("interrupt");
    fs.set_download("Lectures/Solaris.md", Download::NotDownloaded);

    store.rebuild_index().expect("the available row is renamed");
    assert!(
        fs.read("Lectures/Dune.md")
            .expect("row")
            .contains("État: Lu")
    );
    assert!(
        fs.read("Lectures/Lectures.base")
            .expect("base")
            .contains("renamed_from"),
        "kept for the row still in iCloud"
    );

    fs.set_download("Lectures/Solaris.md", Download::Local);
    store.rebuild_index().expect("now the last one");
    assert!(
        fs.read("Lectures/Solaris.md")
            .expect("row")
            .contains("État: Lu")
    );
    assert!(
        !fs.read("Lectures/Lectures.base")
            .expect("base")
            .contains("renamed_from")
    );
}

#[test]
fn a_placeholder_in_the_compost_stays_in_the_compost() {
    let (store, fs, pain, _) = library();
    LeafRepository::delete(&store, pain).expect("discard");
    let path = store.leaf_path(pain).expect("path").expect("composted");
    fs.set_download(&path, Download::NotDownloaded);
    store.rebuild_index().expect("rebuild");
    let deleted = LeafRepository::list_deleted(&store).expect("compost");
    assert_eq!(deleted.iter().map(|m| m.id).collect::<Vec<_>>(), vec![pain]);
    // Restoring rewrites the file: it waits for the download.
    assert!(matches!(
        LeafRepository::restore(&store, pain),
        Err(PinkhaError::NotDownloaded { .. })
    ));
    assert_eq!(store.leaf_path(pain).expect("path"), Some(path));
}
