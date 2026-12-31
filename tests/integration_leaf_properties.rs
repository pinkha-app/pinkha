//! #673: what a leaf shows of its row under its title, and how the book
//! chooses it, on the SQLite library and on a vault.

use std::sync::Arc;

use pinkha::ffi::{LocalVaultFiles, PinkhaApi, ShownInLeafFfi};
use pinkha::infrastructure::vault::store::MemoryFileSystem;
use pinkha::{LeafPropertiesFfi, LeafRowFfi};
use serde_json::{Value, json};
use uuid::Uuid;

/// A date that has a time. Notion adds « .000 », which a vault drops.
const MOMENT: &str = "2019-09-30T12:09:00+02:00";

struct Library {
    files: Option<Arc<LocalVaultFiles<MemoryFileSystem>>>,
    path: std::path::PathBuf,
}

impl Library {
    fn new(is_vault: bool) -> Self {
        Self {
            files: is_vault.then(|| Arc::new(LocalVaultFiles::new(MemoryFileSystem::new()))),
            path: std::env::temp_dir().join(format!("pinkha-properties-{}", Uuid::new_v4())),
        }
    }

    /// Each opening reads the disk again.
    fn open(&self) -> PinkhaApi {
        let path = self.path.to_string_lossy().into_owned();
        match &self.files {
            Some(files) => PinkhaApi::open_vault(files.clone(), ":memory:".into(), path),
            None => PinkhaApi::new(path),
        }
        .expect("open")
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
        let _ = std::fs::remove_file(&self.path);
    }
}

fn on_both_backends(check: impl Fn(&Library)) {
    check(&Library::new(false));
    check(&Library::new(true));
}

struct Journal {
    book: String,
    publication: String,
    topics: String,
    hidden_link: String,
}

fn journal(api: &PinkhaApi) -> Journal {
    let book = api.create_book("Journal".into()).expect("book");
    let add = |name: &str, kind: Value| {
        let id = Uuid::new_v4().to_string();
        let property = json!({ "id": id, "name": name, "type_": kind });
        api.add_property(book.clone(), property.to_string())
            .expect("column");
        id
    };
    add("Name", json!("Title"));
    Journal {
        publication: add("Publication", json!("Date")),
        topics: add("Topics", json!({ "SelectionMultiple": ["Time", "Trust"] })),
        hidden_link: if api.is_vault() {
            String::new()
        } else {
            add("__pinkha_page__", json!("Text"))
        },
        book,
    }
}

fn page(api: &PinkhaApi, journal: &Journal) -> String {
    let cells = json!({ &journal.publication: { "Date": MOMENT } });
    api.create_leaf_in_book(journal.book.clone(), "Tempo".into(), cells.to_string())
        .expect("leaf")
}

fn read(api: &PinkhaApi, leaf: &str) -> LeafPropertiesFfi {
    api.leaf_properties(leaf.into()).expect("properties")
}

fn row(api: &PinkhaApi, leaf: &str) -> LeafRowFfi {
    read(api, leaf).row.expect("a row")
}

fn names(row: &LeafRowFfi, shown_only: bool) -> Vec<String> {
    row.properties
        .iter()
        .filter(|p| p.is_shown || !shown_only)
        .map(|p| {
            let property: Value = serde_json::from_str(&p.property_json).expect("property");
            property["name"].as_str().expect("name").to_string()
        })
        .collect()
}

fn value(row: &LeafRowFfi, column: &str) -> Value {
    let found = row
        .properties
        .iter()
        .find(|p| p.property_json.contains(column))
        .expect("column");
    serde_json::from_str(&found.value_json).expect("value")
}

#[test]
fn a_leaf_shows_what_its_row_fills_and_keeps_the_rest_behind() {
    on_both_backends(|library| {
        let api = library.open();
        let journal = journal(&api);
        let leaf = page(&api, &journal);
        let row = row(&api, &leaf);
        assert_eq!(row.book_id, journal.book);
        assert_eq!(names(&row, true), ["Publication"]);
        // Neither the title nor the page link is a property of the leaf.
        assert_eq!(names(&row, false), ["Publication", "Topics"]);
        assert_eq!(value(&row, &journal.publication), json!({ "Date": MOMENT }));
        assert!(journal.hidden_link.is_empty() || !api.is_vault());
    });
}

#[test]
fn the_book_chooses_what_shows_and_the_choice_is_on_disk() {
    on_both_backends(|library| {
        let api = library.open();
        let journal = journal(&api);
        let leaf = page(&api, &journal);
        let set = |column: &str, shown| {
            api.set_property_in_leaf(journal.book.clone(), column.into(), shown)
                .expect("set");
        };
        set(&journal.publication, ShownInLeafFfi::Never);
        set(&journal.topics, ShownInLeafFfi::Always);
        drop(api);

        let api = library.open();
        assert_eq!(names(&row(&api, &leaf), true), ["Topics"]);
        assert_eq!(names(&row(&api, &leaf), false).len(), 2);

        api.set_properties_hidden_in_leaves(journal.book.clone(), true)
            .expect("hide");
        drop(api);
        let api = library.open();
        let row = row(&api, &leaf);
        assert!(row.is_hidden);
        assert!(names(&row, true).is_empty());
        assert_eq!(names(&row, false), ["Publication", "Topics"]);
    });
}

#[test]
fn one_cell_is_written_and_the_others_keep_theirs() {
    on_both_backends(|library| {
        let api = library.open();
        let journal = journal(&api);
        let leaf = page(&api, &journal);
        let before = row(&api, &leaf);
        api.update_entry_value(
            journal.book.clone(),
            before.entry_id,
            journal.topics.clone(),
            json!({ "SelectionMultiple": ["Trust"] }).to_string(),
        )
        .expect("write");
        drop(api);

        let api = library.open();
        let after = row(&api, &leaf);
        assert_eq!(names(&after, true), ["Publication", "Topics"]);
        assert_eq!(
            value(&after, &journal.topics),
            json!({ "SelectionMultiple": ["Trust"] })
        );
        assert_eq!(
            value(&after, &journal.publication),
            json!({ "Date": MOMENT })
        );
        assert_eq!(api.get_leaf_meta(leaf).expect("meta").title_plain, "Tempo");
    });
}

#[test]
fn the_publish_date_is_told_once() {
    on_both_backends(|library| {
        let api = library.open();
        let journal = journal(&api);
        let leaf = page(&api, &journal);
        // No column says it: the leaf does, from its creation until it is set.
        let created = api.get_leaf_meta(leaf.clone()).expect("meta").created_at;
        assert_eq!(read(&api, &leaf).published_at, Some(created));

        api.set_published_at_source(journal.book.clone(), Some(journal.publication.clone()))
            .expect("source");
        assert_eq!(read(&api, &leaf).published_at, None);

        // Editing the cell dates the leaf.
        let entry = row(&api, &leaf).entry_id;
        api.update_entry_value(
            journal.book,
            entry,
            journal.publication,
            json!({ "Date": "2020-01-02" }).to_string(),
        )
        .expect("write");
        let meta = api.get_leaf_meta(leaf).expect("meta");
        assert!(meta.published_at.starts_with("2020-01-02"));
    });
}

#[test]
fn a_loose_leaf_says_its_publish_date_only_when_it_was_set() {
    on_both_backends(|library| {
        let api = library.open();
        let leaf = api.create_leaf("Loose".into()).expect("leaf");
        let found = read(&api, &leaf);
        assert!(found.row.is_none() && found.published_at.is_none());
        api.update_leaf_published_at(leaf.clone(), MOMENT.into())
            .expect("date");
        assert!(read(&api, &leaf).published_at.is_some());
    });
}

#[test]
fn a_relation_names_its_rows() {
    let api = PinkhaApi::new(":memory:".into()).expect("open");
    let people = journal(&api);
    let friend = page(&api, &people);
    let friend_row = row(&api, &friend).entry_id;
    let journal = journal(&api);
    let relation = Uuid::new_v4().to_string();
    let property = json!({
        "id": relation, "name": "Friend",
        "type_": { "Relation": { "book_id": people.book } }
    });
    api.add_property(journal.book.clone(), property.to_string())
        .expect("column");
    let leaf = page(&api, &journal);
    let entry = row(&api, &leaf).entry_id;
    api.update_entry_value(
        journal.book,
        entry,
        relation.clone(),
        json!({ "Relation": [friend_row] }).to_string(),
    )
    .expect("write");
    let row = row(&api, &leaf);
    let shown = row
        .properties
        .iter()
        .find(|p| p.property_json.contains(&relation))
        .expect("relation");
    assert_eq!(shown.related, ["Tempo"]);
}
