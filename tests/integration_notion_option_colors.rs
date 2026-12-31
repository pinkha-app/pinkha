//! The colours of the options brought from Notion (#717): the options get
//! them, and nothing else of the library moves.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::FixedOffset;
use pinkha::application::book_repository::BookRepository;
use pinkha::application::unit_of_work::UnitOfWork;
use pinkha::application::{book_use_cases, use_cases};
use pinkha::domain::book::{Property, PropertyType, PropertyValue};
use pinkha::domain::leaf::{BlockContent, InlineText};
use pinkha::extractors::notion::option_colors::color_options;
use pinkha::infrastructure::no_op_unit_of_work::NoOpUnitOfWork;
use pinkha::infrastructure::sqlite_book_store::SqliteBookStore;
use pinkha::infrastructure::sqlite_leaf_store::SqliteLeafStore;
use pinkha::infrastructure::vault::store::{MarkdownVaultStore, StdFileSystem};
use uuid::Uuid;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Journal {
    book: Uuid,
    topics: Uuid,
    leaf: Uuid,
}

fn plain(text: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: text.to_string(),
        styles: vec![],
    }]
}

fn journal(uow: &dyn UnitOfWork) -> Result<Journal, Box<dyn std::error::Error>> {
    let book = book_use_cases::create_book(uow, plain("Journal"), vec![])?.id;
    let topics = Property::new(
        "Topics",
        PropertyType::SelectionMultiple(vec!["Trust".into(), "Time".into(), "Mine".into()]),
    );
    let topics_id = topics.id;
    book_use_cases::add_property(uow, book, topics)?;
    let leaf = use_cases::create_leaf(uow, "One")?.id;
    use_cases::add_block(uow, leaf, BlockContent::Text(plain("My own words.")))?;
    let values = [(
        topics_id,
        PropertyValue::SelectionMultiple(vec!["Trust".into(), "Mine".into()]),
    )];
    book_use_cases::add_entry_with_leaf(uow, book, values.into_iter().collect(), leaf)?;
    book_use_cases::update_option(uow, book, topics_id, "Mine", "Mine", Some("red"))?;
    Ok(Journal {
        book,
        topics: topics_id,
        leaf,
    })
}

/// Notion's colours; « Gone » is not in the book, « Mine » is red already.
fn from_notion() -> BTreeMap<String, BTreeMap<String, String>> {
    let topics = [
        ("Trust", "purple"),
        ("Time", "blue"),
        ("Mine", "green"),
        ("Gone", "pink"),
    ];
    BTreeMap::from([(
        "Topics".to_string(),
        topics.map(|(o, c)| (o.to_string(), c.to_string())).into(),
    )])
}

fn check_colors(uow: &dyn UnitOfWork, journal: &Journal) -> TestResult {
    let book = uow.books().load(journal.book)?;
    let topics = book
        .properties
        .iter()
        .find(|p| p.id == journal.topics)
        .ok_or("no column")?;
    let expected = [("Mine", "red"), ("Time", "blue"), ("Trust", "purple")]
        .map(|(o, c)| (o.to_string(), c.to_string()));
    assert_eq!(topics.option_colors, expected.into());
    Ok(())
}

#[test]
fn the_options_get_their_colour_and_the_rest_stays() -> TestResult {
    let leaves = SqliteLeafStore::in_memory()?;
    let books = SqliteBookStore::in_memory()?;
    let uow = NoOpUnitOfWork::with_leaves_books(&leaves, &books);
    let journal = journal(&uow)?;
    let leaf_before = serde_json::to_value(uow.leaves().load(journal.leaf)?)?;
    let entries_before = serde_json::to_value(books.load(journal.book)?.entries)?;

    assert_eq!(color_options(&uow, journal.book, &from_notion())?, 2);

    check_colors(&uow, &journal)?;
    assert_eq!(
        serde_json::to_value(uow.leaves().load(journal.leaf)?)?,
        leaf_before
    );
    assert_eq!(
        serde_json::to_value(books.load(journal.book)?.entries)?,
        entries_before
    );
    assert_eq!(color_options(&uow, journal.book, &from_notion())?, 0);
    Ok(())
}

fn notes(root: &Path, into: &mut BTreeMap<PathBuf, Vec<u8>>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(root)? {
        let path = entry?.path();
        if path.is_dir() {
            notes(&path, into)?;
        } else if path.extension().is_some_and(|e| e == "md") {
            into.insert(path.clone(), std::fs::read(&path)?);
        }
    }
    Ok(())
}

#[test]
fn in_a_folder_of_files_no_note_is_rewritten() -> TestResult {
    let root = std::env::temp_dir().join(format!("pinkha-colors-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&root)?;
    let store = MarkdownVaultStore::open(
        Arc::new(StdFileSystem::with_trash_folder(
            &root,
            root.with_extension("trash"),
        )),
        ":memory:",
        Box::new(FixedOffset::east_opt(3600).ok_or("offset")?),
    )?;
    let uow = NoOpUnitOfWork::new(&store, &store, &store);
    let journal = journal(&uow)?;
    let mut before = BTreeMap::new();
    notes(&root, &mut before)?;
    assert!(!before.is_empty());

    assert_eq!(color_options(&uow, journal.book, &from_notion())?, 2);

    check_colors(&uow, &journal)?;
    let mut after = BTreeMap::new();
    notes(&root, &mut after)?;
    assert_eq!(after, before);
    std::fs::remove_dir_all(&root)?;
    Ok(())
}
