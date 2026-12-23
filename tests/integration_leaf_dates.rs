//! #528: a row bound to a leaf has the leaf's dates — creation and
//! publication — wherever the row is read, on both backends; the book's
//! publish-date column still drives publication; tabular rows keep theirs.

use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use pinkha::PinkhaApi;
use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::MemoryFileSystem;
use serde_json::{Value, json};
use uuid::Uuid;

fn sqlite() -> PinkhaApi {
    PinkhaApi::new(":memory:".to_string()).expect("in-memory api")
}

struct Vault {
    api: PinkhaApi,
    cache: std::path::PathBuf,
}

impl Vault {
    fn open() -> Self {
        let host = Arc::new(LocalVaultFiles::new(MemoryFileSystem::new()));
        let cache = std::env::temp_dir().join(format!("pinkha-leaf-dates-{}", Uuid::new_v4()));
        let api = PinkhaApi::open_vault(
            host,
            ":memory:".to_string(),
            cache.to_string_lossy().into_owned(),
        )
        .expect("open_vault");
        Self { api, cache }
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.cache);
    }
}

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).expect("json")
}

fn default_view(api: &PinkhaApi, book: &str) -> String {
    json_of(&api.get_book_json(book.into()).expect("book"))["views"][0]["id"]
        .as_str()
        .expect("a view")
        .to_string()
}

fn leaf_created(api: &PinkhaApi, leaf: &str) -> String {
    api.get_leaf_meta(leaf.into()).expect("meta").created_at
}

/// Three leaves written one after the other, then filed in the reverse
/// order through the page-link cell alone — the way rows were bound before
/// #388, each row stamped with the moment it was filed.
fn filed_after_writing(api: &PinkhaApi) -> (String, [String; 3]) {
    let book = api.create_book("7 Sha'el".into()).expect("book");
    let page = Uuid::new_v4().to_string();
    let column = json!({ "id": page, "name": "__pinkha_page__", "type_": "Text" });
    api.add_property(book.clone(), column.to_string())
        .expect("page column");
    let mut leaves: Vec<String> = vec![];
    for title in ["Robot", "De Dieu", "J'avais"] {
        leaves.push(api.create_leaf(title.into()).expect("leaf"));
        sleep(Duration::from_millis(5));
    }
    for leaf in leaves.iter().rev() {
        sleep(Duration::from_millis(5));
        api.add_entry(book.clone(), json!({ &page: { "Text": leaf } }).to_string())
            .expect("filed later");
    }
    let leaves: [String; 3] = [leaves[0].clone(), leaves[1].clone(), leaves[2].clone()];
    (book, leaves)
}

fn published_oldest_first(api: &PinkhaApi, book: &str) -> Vec<Value> {
    let view = default_view(api, book);
    api.set_view_date_sort(book.into(), view.clone(), "published".into(), true)
        .expect("sort");
    json_of(&api.query_book_json(book.into(), view).expect("query"))
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn rows_filed_later_read_and_sort_with_their_leafs_dates() {
    let api = sqlite();
    let (book, leaves) = filed_after_writing(&api);
    let rows = published_oldest_first(&api, &book);
    let order: Vec<&str> = rows.iter().filter_map(|r| r["leaf_id"].as_str()).collect();
    assert_eq!(
        order,
        leaves.iter().map(String::as_str).collect::<Vec<_>>(),
        "writing order"
    );
    // The date the row shows is the leaf's.
    for row in &rows {
        let leaf = row["leaf_id"].as_str().expect("bound");
        assert_eq!(
            row["created_at"].as_str(),
            Some(leaf_created(&api, leaf).as_str())
        );
    }
    // The page turn reads the same.
    let context = api
        .leaf_book_context(leaves[1].clone())
        .expect("context")
        .expect("bound");
    let pages: Vec<&str> = context.stops.iter().map(|s| s.leaf_id.as_str()).collect();
    assert_eq!(pages, leaves.iter().map(String::as_str).collect::<Vec<_>>());
}

#[test]
fn a_publish_date_set_on_a_bound_row_becomes_the_leafs() {
    let api = sqlite();
    let (book, leaves) = filed_after_writing(&api);
    let rows = json_of(&api.get_book_json(book.clone()).expect("book"))["entries"].clone();
    let robot_row = rows
        .as_array()
        .and_then(|r| r.iter().find(|e| e["leaf_id"] == leaves[0].as_str()))
        .and_then(|e| e["id"].as_str())
        .expect("robot row")
        .to_string();
    api.update_entry_published_at(book.clone(), robot_row, "2027-01-01".into())
        .expect("publish");
    assert_eq!(
        api.get_leaf_meta(leaves[0].clone())
            .expect("meta")
            .published_at,
        "2027-01-01"
    );
    let order: Vec<String> = published_oldest_first(&api, &book)
        .iter()
        .filter_map(|r| r["leaf_id"].as_str().map(String::from))
        .collect();
    assert_eq!(
        order,
        [leaves[1].clone(), leaves[2].clone(), leaves[0].clone()]
    );

    // And the other way round: the leaf's date reaches the row.
    api.update_leaf_published_at(leaves[0].clone(), "2026-01-01".into())
        .expect("leaf publish");
    let first = published_oldest_first(&api, &book)[0]["leaf_id"].clone();
    assert_eq!(first, leaves[0].as_str());
}

#[test]
fn the_publish_date_column_still_drives_publication() {
    let api = sqlite();
    let (book, leaves) = filed_after_writing(&api);
    let day = Uuid::new_v4().to_string();
    let column = json!({ "id": day, "name": "Day", "type_": "Date" });
    api.add_property(book.clone(), column.to_string())
        .expect("date column");
    let entries = json_of(&api.get_book_json(book.clone()).expect("book"))["entries"].clone();
    // The column puts J'avais first and Robot last.
    for (leaf, date) in leaves
        .iter()
        .zip(["2026-12-20", "2026-12-19", "2026-12-18"])
    {
        let entry = entries
            .as_array()
            .and_then(|r| r.iter().find(|e| e["leaf_id"] == leaf.as_str()))
            .expect("row");
        let mut values = entry["values"].clone();
        values[&day] = json!({ "Date": date });
        api.update_entry(
            book.clone(),
            entry["id"].as_str().expect("id").into(),
            values.to_string(),
        )
        .expect("date");
    }
    api.set_published_at_source(book.clone(), Some(day))
        .expect("adopt the column");
    let order: Vec<String> = published_oldest_first(&api, &book)
        .iter()
        .filter_map(|r| r["leaf_id"].as_str().map(String::from))
        .collect();
    assert_eq!(
        order,
        [leaves[2].clone(), leaves[1].clone(), leaves[0].clone()]
    );
}

#[test]
fn a_tabular_row_keeps_its_own_dates() {
    let api = sqlite();
    let book = api.create_book("Table".into()).expect("book");
    api.add_entry(book.clone(), "{}".into())
        .expect("tabular row");
    let rows = json_of(&api.get_book_json(book).expect("book"))["entries"].clone();
    let row = &rows[0];
    assert!(row["leaf_id"].is_null());
    assert!(!row["created_at"].as_str().unwrap_or("").is_empty());
}

#[test]
fn rows_filed_later_sort_by_writing_in_a_vault() {
    let vault = Vault::open();
    let api = &vault.api;
    let book = api.create_book("7 Sha'el".into()).expect("book");
    let mut leaves = vec![];
    for title in ["Robot", "De Dieu", "J'avais"] {
        leaves.push(api.create_leaf(title.into()).expect("leaf"));
        sleep(Duration::from_millis(5));
    }
    for leaf in leaves.iter().rev() {
        api.attach_leaf_to_book(book.clone(), leaf.clone(), "{}".into())
            .expect("bind");
    }
    let order: Vec<String> = published_oldest_first(api, &book)
        .iter()
        .filter_map(|r| r["leaf_id"].as_str().map(String::from))
        .collect();
    assert_eq!(order, leaves);
}
